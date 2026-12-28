//! Generated exports are written through a uniquely named `.part` file and
//! renamed into place once complete. One file per attempt, so a late attempt
//! never replaces the file of the attempt that completed the job.

use std::io::{BufWriter, ErrorKind, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use uuid::Uuid;

use crate::application::ports::{ExportArchiver, ExportBundle, MovementExportWriter};
use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::export::ExportKind;
use crate::domain::settings::Language;
use crate::infrastructure::storage::local::LocalFileStorage;
use tokio::io::AsyncWriteExt;

use super::archive;
use super::csv;
use super::zip::ZipError;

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

struct LocalMovementCsvWriter {
    file: tokio::fs::File,
    part: PathBuf,
    target: PathBuf,
    language: Language,
    include_header: bool,
}

impl LocalExportArchiver {
    pub async fn new(dir: PathBuf, storage: Arc<LocalFileStorage>) -> std::io::Result<Self> {
        tokio::fs::create_dir_all(&dir).await?;
        Ok(Self { dir, storage })
    }

    pub fn path_of(&self, export_id: i64, attempt: i32) -> PathBuf {
        self.path_of_kind(export_id, attempt, ExportKind::InvoiceZip)
    }

    fn path_of_kind(&self, export_id: i64, attempt: i32, kind: ExportKind) -> PathBuf {
        self.dir
            .join(format!("{export_id}.{attempt}.{}", kind.extension()))
    }

    /// The archive of the attempt that completed the export, with its size,
    /// for streaming it to a client.
    pub async fn open(&self, export_id: i64, attempt: i32) -> DomainResult<(tokio::fs::File, u64)> {
        self.open_kind(export_id, attempt, ExportKind::InvoiceZip)
            .await
    }

    pub async fn open_kind(
        &self,
        export_id: i64,
        attempt: i32,
        kind: ExportKind,
    ) -> DomainResult<(tokio::fs::File, u64)> {
        let file = match tokio::fs::File::open(self.path_of_kind(export_id, attempt, kind)).await {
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
        let target = self.path_of_kind(bundle.export_id, bundle.attempt, bundle.kind);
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
                let mut sink = BufWriter::with_capacity(WRITE_BUFFER_BYTES, file);
                let mut open = |stored: &crate::domain::attachment::StoredAttachment| {
                    storage
                        .open_blocking(&stored.stored_name)
                        .map(|file| file.map(|file| Box::new(file) as Box<dyn Read>))
                };
                let (sink, zip_size) = match bundle.kind {
                    ExportKind::InvoiceZip => {
                        let (sink, size) =
                            archive::write(sink, &bundle, &mut open).map_err(zip_failure)?;
                        (sink, Some(size))
                    }
                    ExportKind::InvoiceCsv => {
                        let invoices = bundle
                            .invoices
                            .iter()
                            .map(|entry| entry.document.view.invoice.clone())
                            .collect::<Vec<_>>();
                        let clients = bundle
                            .invoices
                            .iter()
                            .filter_map(|entry| entry.document.client.clone())
                            .collect::<Vec<_>>();
                        csv::write_invoices_csv(
                            &mut sink,
                            &invoices,
                            &clients,
                            &bundle.settings.currency_code,
                            bundle.direction,
                            bundle.settings.locale,
                        )
                        .map_err(Failure::internal)?;
                        (sink, None)
                    }
                    ExportKind::InvoicePdf => {
                        let invoice = bundle
                            .invoices
                            .first()
                            .ok_or_else(|| Failure::new(ErrorCode::ExportInvoicesMissing))?;
                        let bytes = crate::infrastructure::pdf::invoice::render(&invoice.document);
                        sink.write_all(&bytes).map_err(Failure::internal)?;
                        (sink, None)
                    }
                    ExportKind::MovementCsv => {
                        csv::write_movements_csv(
                            &mut sink,
                            &bundle.movements,
                            &bundle.bank_accounts,
                            bundle.settings.locale,
                        )
                        .map_err(Failure::internal)?;
                        (sink, None)
                    }
                };
                let file = sink
                    .into_inner()
                    .map_err(|error| Failure::internal(error.error()))?;
                file.sync_all().map_err(Failure::internal)?;
                let size = zip_size.unwrap_or(file.metadata().map_err(Failure::internal)?.len());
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

    async fn begin_movement_csv(
        &self,
        bundle: ExportBundle,
    ) -> DomainResult<Box<dyn MovementExportWriter>> {
        if bundle.kind != ExportKind::MovementCsv {
            return Err(Failure::internal(
                "movement writer requires a movement CSV export",
            ));
        }
        let part = self.dir.join(format!(
            "{}.{}.{}.{PART_EXTENSION}",
            bundle.export_id,
            bundle.attempt,
            Uuid::new_v4()
        ));
        let file = tokio::fs::File::create(&part)
            .await
            .map_err(Failure::internal)?;
        Ok(Box::new(LocalMovementCsvWriter {
            file,
            part,
            target: self.path_of_kind(bundle.export_id, bundle.attempt, bundle.kind),
            language: bundle.settings.locale,
            include_header: true,
        }))
    }

    async fn remove_attempt(&self, export_id: i64, attempt: i32) -> DomainResult<()> {
        for extension in ["zip", "csv", "pdf"] {
            remove_if_present(self.dir.join(format!("{export_id}.{attempt}.{extension}"))).await?;
        }
        Ok(())
    }

    async fn remove(&self, export_id: i64) -> DomainResult<()> {
        let prefix = format!("{export_id}.");
        let mut entries = tokio::fs::read_dir(&self.dir)
            .await
            .map_err(Failure::internal)?;
        while let Some(entry) = entries.next_entry().await.map_err(Failure::internal)? {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ours = name.starts_with(&prefix)
                && ["zip", "csv", "pdf", PART_EXTENSION]
                    .iter()
                    .any(|extension| name.ends_with(&format!(".{extension}")));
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

#[async_trait]
impl MovementExportWriter for LocalMovementCsvWriter {
    async fn write_page(
        &mut self,
        movements: &[crate::domain::statement::BankMovement],
        bank_accounts: &[crate::domain::bank::BankAccount],
    ) -> DomainResult<()> {
        let mut page = Vec::new();
        csv::write_movement_csv_page(
            &mut page,
            movements,
            bank_accounts,
            self.language,
            self.include_header,
        )
        .map_err(Failure::internal)?;
        self.file
            .write_all(&page)
            .await
            .map_err(Failure::internal)?;
        self.include_header = false;
        Ok(())
    }

    async fn finish(self: Box<Self>) -> DomainResult<i64> {
        let Self {
            file, part, target, ..
        } = *self;
        let result = async {
            file.sync_all().await.map_err(Failure::internal)?;
            let size = file.metadata().await.map_err(Failure::internal)?.len();
            drop(file);
            tokio::fs::rename(&part, &target)
                .await
                .map_err(Failure::internal)?;
            i64::try_from(size).map_err(Failure::internal)
        }
        .await;
        if result.is_err() {
            let _ = remove_if_present(part).await;
        }
        result
    }

    async fn abort(self: Box<Self>) -> DomainResult<()> {
        let Self { file, part, .. } = *self;
        drop(file);
        remove_if_present(part).await
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use tokio::io::AsyncReadExt;

    use super::*;
    use crate::domain::bank::BankAccount;
    use crate::domain::invoice::InvoiceDirection;
    use crate::domain::settings::Settings;
    use crate::domain::statement::{BankMovement, ReconciliationStatus};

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
            kind: crate::domain::export::ExportKind::InvoiceZip,
            direction: InvoiceDirection::Issued,
            settings: Settings::default(),
            stamp: NaiveDate::from_ymd_opt(2026, 11, 20)
                .unwrap()
                .and_hms_opt(15, 30, 0)
                .unwrap(),
            invoices: Vec::new(),
            movements: Vec::new(),
            bank_accounts: Vec::new(),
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

    #[tokio::test]
    async fn movement_csv_is_written_to_disk_and_opened_by_format() {
        let root =
            std::env::temp_dir().join(format!("facturas-movement-export-{}", Uuid::new_v4()));
        let storage = Arc::new(
            LocalFileStorage::new(root.join("attachments"))
                .await
                .unwrap(),
        );
        let archiver = LocalExportArchiver::new(root.join("exports"), storage)
            .await
            .unwrap();
        let account = BankAccount {
            id: 501,
            bank_code: "0134".into(),
            alias: "Main".into(),
            account_mask: "0001".into(),
            currency_code: "VES".into(),
            movement_count: 1,
            created_at: chrono::Utc::now(),
        };
        let reference = "00001234567890123456";
        let movement = BankMovement {
            id: 601,
            bank_account_id: account.id,
            import_id: 1,
            booked_on: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
            reference: reference.into(),
            description: "Invoice payment".into(),
            amount_cents: 1250,
            balance_cents: None,
            bank_tx_code: None,
            line_no: 1,
            reconciliation_status: ReconciliationStatus::Unmatched,
            linked_invoice_id: None,
            linked_pocket_id: None,
        };
        let bundle = ExportBundle {
            export_id: 42,
            attempt: 1,
            kind: ExportKind::MovementCsv,
            direction: InvoiceDirection::Issued,
            settings: Settings::default(),
            stamp: NaiveDate::from_ymd_opt(2026, 11, 20)
                .unwrap()
                .and_hms_opt(15, 30, 0)
                .unwrap(),
            invoices: Vec::new(),
            movements: vec![movement.clone()],
            bank_accounts: vec![account.clone()],
        };

        let size = archiver.write(bundle).await.unwrap();
        let path = root.join("exports/42.1.csv");
        assert!(path.exists());
        assert_eq!(
            std::fs::read_dir(root.join("exports")).unwrap().count(),
            1,
            "the completed output leaves no .part file"
        );
        let (mut file, streamed_size) = archiver
            .open_kind(42, 1, ExportKind::MovementCsv)
            .await
            .unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).await.unwrap();
        assert_eq!(streamed_size, u64::try_from(size).unwrap());
        let output = String::from_utf8(bytes).unwrap();
        assert!(output.contains("Main ("));
        assert!(output.contains(&format!("\"=\"\"{reference}\"\"\"")));

        let filtered_bundle = ExportBundle {
            export_id: 43,
            attempt: 1,
            kind: ExportKind::MovementCsv,
            direction: InvoiceDirection::Issued,
            settings: Settings::default(),
            stamp: NaiveDate::from_ymd_opt(2026, 11, 20)
                .unwrap()
                .and_hms_opt(15, 30, 0)
                .unwrap(),
            invoices: Vec::new(),
            movements: Vec::new(),
            bank_accounts: Vec::new(),
        };
        let mut writer = archiver.begin_movement_csv(filtered_bundle).await.unwrap();
        writer
            .write_page(
                std::slice::from_ref(&movement),
                std::slice::from_ref(&account),
            )
            .await
            .unwrap();
        writer
            .write_page(
                std::slice::from_ref(&movement),
                std::slice::from_ref(&account),
            )
            .await
            .unwrap();
        let paged_size = writer.finish().await.unwrap();
        let (mut paged_file, paged_streamed_size) = archiver
            .open_kind(43, 1, ExportKind::MovementCsv)
            .await
            .unwrap();
        let mut paged_bytes = Vec::new();
        paged_file.read_to_end(&mut paged_bytes).await.unwrap();
        assert_eq!(paged_streamed_size, u64::try_from(paged_size).unwrap());
        let paged_output = String::from_utf8(paged_bytes).unwrap();
        assert_eq!(paged_output.matches('\u{feff}').count(), 1);
        assert_eq!(paged_output.matches("\r\n").count(), 3);
        assert_eq!(
            paged_output
                .matches(&format!("\"=\"\"{reference}\"\"\""))
                .count(),
            2
        );

        archiver.remove_attempt(42, 1).await.unwrap();
        archiver.remove_attempt(43, 1).await.unwrap();
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(root);
    }
}
