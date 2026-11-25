//! Export archives on local disk: `<dir>/<export id>.<attempt>.zip`,
//! written through a uniquely named `.part` file that is renamed into place
//! once complete. One file per attempt, so a late attempt never replaces the
//! file of the attempt that completed the job.

use std::io::{BufWriter, ErrorKind, Read};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use uuid::Uuid;

use crate::application::ports::{ExportArchiver, ExportBundle};
use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::infrastructure::storage::local::LocalFileStorage;

use super::archive;
use super::zip::ZipError;

const ARCHIVE_EXTENSION: &str = "zip";
const PART_EXTENSION: &str = "part";
const WRITE_BUFFER_BYTES: usize = 256 * 1024;
/// A `.part` file untouched for this long belongs to an attempt that died:
/// twice the lease, after which its job was already taken over or failed.
const PARTIAL_MAX_AGE: Duration =
    Duration::from_secs(2 * crate::application::exports::EXPORT_LEASE_SECONDS.unsigned_abs());

pub struct LocalExportArchiver {
    dir: PathBuf,
    storage: Arc<LocalFileStorage>,
}

impl LocalExportArchiver {
    pub async fn new(dir: PathBuf, storage: Arc<LocalFileStorage>) -> std::io::Result<Self> {
        tokio::fs::create_dir_all(&dir).await?;
        Ok(Self { dir, storage })
    }

    pub fn path_of(&self, export_id: i64, attempt: i32) -> PathBuf {
        self.dir
            .join(format!("{export_id}.{attempt}.{ARCHIVE_EXTENSION}"))
    }

    /// The archive of the attempt that completed the export, with its size,
    /// for streaming it to a client.
    pub async fn open(&self, export_id: i64, attempt: i32) -> DomainResult<(tokio::fs::File, u64)> {
        let file = match tokio::fs::File::open(self.path_of(export_id, attempt)).await {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(ErrorCode::ExportNotFound.into());
            }
            Err(error) => return Err(Failure::internal(error)),
        };
        let size = file.metadata().await.map_err(Failure::internal)?.len();
        Ok((file, size))
    }
}

fn zip_failure(error: ZipError) -> Failure {
    match error {
        ZipError::TooLarge => Failure::new(ErrorCode::ExportArchiveTooLarge),
        other => Failure::internal(other),
    }
}

async fn remove_if_present(path: PathBuf) -> DomainResult<()> {
    match tokio::fs::remove_file(path).await {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Failure::internal(error)),
    }
}

#[async_trait]
impl ExportArchiver for LocalExportArchiver {
    async fn write(&self, bundle: ExportBundle) -> DomainResult<i64> {
        let target = self.path_of(bundle.export_id, bundle.attempt);
        let part = self.dir.join(format!(
            "{}.{}.{}.{PART_EXTENSION}",
            bundle.export_id,
            bundle.attempt,
            Uuid::new_v4()
        ));
        let storage = self.storage.clone();
        tokio::task::spawn_blocking(move || {
            let written = (|| {
                let file = std::fs::File::create(&part).map_err(Failure::internal)?;
                let sink = BufWriter::with_capacity(WRITE_BUFFER_BYTES, file);
                let mut open = |stored: &crate::domain::attachment::StoredAttachment| {
                    storage
                        .open_blocking(&stored.stored_name)
                        .map(|file| file.map(|file| Box::new(file) as Box<dyn Read>))
                };
                let (sink, size) = archive::write(sink, &bundle, &mut open).map_err(zip_failure)?;
                let file = sink
                    .into_inner()
                    .map_err(|error| Failure::internal(error.error()))?;
                file.sync_all().map_err(Failure::internal)?;
                drop(file);
                std::fs::rename(&part, &target).map_err(Failure::internal)?;
                i64::try_from(size).map_err(Failure::internal)
            })();
            if written.is_err() {
                let _ = std::fs::remove_file(&part);
            }
            written
        })
        .await
        .map_err(Failure::internal)?
    }

    async fn remove_attempt(&self, export_id: i64, attempt: i32) -> DomainResult<()> {
        remove_if_present(self.path_of(export_id, attempt)).await
    }

    async fn remove(&self, export_id: i64) -> DomainResult<()> {
        let prefix = format!("{export_id}.");
        let mut entries = tokio::fs::read_dir(&self.dir)
            .await
            .map_err(Failure::internal)?;
        while let Some(entry) = entries.next_entry().await.map_err(Failure::internal)? {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ours = name.starts_with(&prefix)
                && (name.ends_with(&format!(".{ARCHIVE_EXTENSION}"))
                    || name.ends_with(&format!(".{PART_EXTENSION}")));
            if ours {
                remove_if_present(entry.path()).await?;
            }
        }
        Ok(())
    }

    async fn sweep_partials(&self) -> DomainResult<usize> {
        let mut removed = 0;
        let mut entries = tokio::fs::read_dir(&self.dir)
            .await
            .map_err(Failure::internal)?;
        while let Some(entry) = entries.next_entry().await.map_err(Failure::internal)? {
            if !entry
                .file_name()
                .to_string_lossy()
                .ends_with(&format!(".{PART_EXTENSION}"))
            {
                continue;
            }
            let stale = entry
                .metadata()
                .await
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|age| age > PARTIAL_MAX_AGE);
            if stale {
                remove_if_present(entry.path()).await?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::domain::invoice::InvoiceDirection;
    use crate::domain::settings::Settings;

    #[tokio::test]
    async fn writes_atomically_replaces_and_removes() {
        let root = std::env::temp_dir().join(format!("facturas-exports-{}", Uuid::new_v4()));
        let storage = Arc::new(
            LocalFileStorage::new(root.join("attachments"))
                .await
                .unwrap(),
        );
        let archiver = LocalExportArchiver::new(root.join("exports"), storage)
            .await
            .unwrap();
        let bundle = ExportBundle {
            export_id: 42,
            attempt: 1,
            direction: InvoiceDirection::Issued,
            settings: Settings::default(),
            stamp: NaiveDate::from_ymd_opt(2026, 11, 20)
                .unwrap()
                .and_hms_opt(15, 30, 0)
                .unwrap(),
            invoices: Vec::new(),
        };
        let names = || {
            let mut names: Vec<String> = std::fs::read_dir(root.join("exports"))
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        let size = archiver.write(bundle.clone()).await.unwrap();
        let again = archiver.write(bundle.clone()).await.unwrap();
        assert_eq!(
            size, again,
            "rewriting the same attempt gives the same archive"
        );
        let second = ExportBundle {
            attempt: 2,
            ..bundle
        };
        archiver.write(second).await.unwrap();
        std::fs::write(root.join("exports/420.1.zip"), b"other export").unwrap();
        assert_eq!(names(), ["42.1.zip", "42.2.zip", "420.1.zip"]);
        let (_, on_disk) = archiver.open(42, 2).await.unwrap();
        assert_eq!(on_disk, u64::try_from(size).unwrap());

        archiver.remove_attempt(42, 1).await.unwrap();
        assert_eq!(names(), ["42.2.zip", "420.1.zip"]);
        archiver.remove(42).await.unwrap();
        archiver.remove(42).await.unwrap();
        assert_eq!(names(), ["420.1.zip"], "other exports are untouched");
        assert_eq!(
            archiver.open(42, 2).await.unwrap_err().code,
            ErrorCode::ExportNotFound
        );

        let fresh = root.join("exports/7.1.fresh.part");
        let stale = root.join("exports/7.1.stale.part");
        std::fs::write(&fresh, b"x").unwrap();
        std::fs::write(&stale, b"x").unwrap();
        let old = std::time::SystemTime::now() - PARTIAL_MAX_AGE - Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&stale)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert_eq!(archiver.sweep_partials().await.unwrap(), 1);
        assert!(fresh.exists() && !stale.exists());
        let _ = std::fs::remove_dir_all(root);
    }
}
