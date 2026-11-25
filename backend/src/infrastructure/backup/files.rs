//! Backup files under `BACKUPS_DIR`: a running backup is written to
//! `.backup-<id>.tmp` and renamed to its final name once complete, so a
//! file with a final name is always a whole archive.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use async_trait::async_trait;

use crate::application::ports::BackupFiles;
use crate::domain::error::{DomainResult, ErrorCode, Failure};

const TEMP_PREFIX: &str = ".backup-";
const TEMP_SUFFIX: &str = ".tmp";
const DUMP_SUFFIX: &str = ".dump";

pub struct LocalBackupFiles {
    dir: PathBuf,
}

impl LocalBackupFiles {
    /// Creates the directory when it does not exist, private to the owner
    /// on Unix; an existing directory keeps its permissions.
    pub async fn new(dir: PathBuf) -> std::io::Result<Self> {
        if !tokio::fs::try_exists(&dir).await? {
            let mut builder = tokio::fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            builder.mode(0o700);
            builder.create(&dir).await?;
        }
        Ok(Self { dir })
    }

    /// The path of a finished file; `None` for anything that is not a plain
    /// file name (separators, `..`, empty), so a name can never leave the
    /// directory.
    fn final_path(&self, file_name: &str) -> Option<PathBuf> {
        let plain = !file_name.is_empty()
            && file_name != "."
            && file_name != ".."
            && !file_name.contains(['/', '\\', '\0'])
            && Path::new(file_name)
                .file_name()
                .and_then(|name| name.to_str())
                == Some(file_name);
        plain.then(|| self.dir.join(file_name))
    }
}

/// Creates (or truncates) a file only its owner can read: backups hold
/// password hashes and encrypted second-factor secrets.
pub fn create_private_file(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Where the archiver puts the raw `pg_dump` output while it builds the
/// archive at `temp`; removed together with it.
pub fn dump_path_of(temp: &Path) -> PathBuf {
    let mut name = temp.as_os_str().to_owned();
    name.push(DUMP_SUFFIX);
    PathBuf::from(name)
}

async fn remove_if_present(path: &Path) -> DomainResult<()> {
    match tokio::fs::remove_file(path).await {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Failure::internal(error)),
    }
}

#[async_trait]
impl BackupFiles for LocalBackupFiles {
    fn temp_path(&self, id: i64) -> PathBuf {
        self.dir.join(format!("{TEMP_PREFIX}{id}{TEMP_SUFFIX}"))
    }

    async fn promote(&self, id: i64, file_name: &str) -> DomainResult<()> {
        let target = self
            .final_path(file_name)
            .ok_or_else(|| Failure::internal("invalid backup file name"))?;
        tokio::fs::rename(self.temp_path(id), target)
            .await
            .map_err(Failure::internal)
    }

    async fn remove_temp(&self, id: i64) -> DomainResult<()> {
        let temp = self.temp_path(id);
        remove_if_present(&dump_path_of(&temp)).await?;
        remove_if_present(&temp).await
    }

    async fn remove(&self, file_name: &str) -> DomainResult<()> {
        match self.final_path(file_name) {
            Some(path) => remove_if_present(&path).await,
            None => Err(Failure::internal("invalid backup file name")),
        }
    }

    async fn open(&self, file_name: &str) -> DomainResult<tokio::fs::File> {
        let path = self
            .final_path(file_name)
            .ok_or(Failure::new(ErrorCode::BackupNotFound))?;
        match tokio::fs::File::open(path).await {
            Ok(file) => Ok(file),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                Err(ErrorCode::BackupNotFound.into())
            }
            Err(error) => Err(Failure::internal(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[tokio::test]
    async fn a_new_directory_is_private_but_an_existing_one_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt;
        let (_files, dir) = files().await;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);

        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        LocalBackupFiles::new(dir.clone()).await.unwrap();
        assert_eq!(mode(&dir), 0o755);
    }

    #[cfg(unix)]
    #[test]
    fn private_files_are_owner_only_even_when_they_already_existed() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("facturas-private-{}", uuid::Uuid::new_v4()));
        create_private_file(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        std::fs::remove_file(&path).unwrap();
    }

    async fn files() -> (LocalBackupFiles, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("facturas-backup-files-{}", uuid::Uuid::new_v4()));
        (LocalBackupFiles::new(dir.clone()).await.unwrap(), dir)
    }

    #[tokio::test]
    async fn temp_files_are_promoted_by_rename_and_opened_by_name() {
        let (files, dir) = files().await;
        assert_eq!(files.temp_path(7), dir.join(".backup-7.tmp"));
        tokio::fs::write(files.temp_path(7), b"archive")
            .await
            .unwrap();
        files.promote(7, "facturas-backup-x.tar.gz").await.unwrap();
        assert!(!files.temp_path(7).exists());
        let mut opened = files.open("facturas-backup-x.tar.gz").await.unwrap();
        let mut content = String::new();
        tokio::io::AsyncReadExt::read_to_string(&mut opened, &mut content)
            .await
            .unwrap();
        assert_eq!(content, "archive");
        files.remove("facturas-backup-x.tar.gz").await.unwrap();
        files.remove("facturas-backup-x.tar.gz").await.unwrap();
        assert_eq!(
            files
                .open("facturas-backup-x.tar.gz")
                .await
                .unwrap_err()
                .code,
            ErrorCode::BackupNotFound
        );
        let _ = tokio::fs::remove_dir_all(dir).await;
    }

    #[tokio::test]
    async fn remove_temp_takes_the_dump_next_to_it_and_tolerates_missing_files() {
        let (files, dir) = files().await;
        files.remove_temp(1).await.unwrap();
        let temp = files.temp_path(1);
        tokio::fs::write(&temp, b"a").await.unwrap();
        tokio::fs::write(dump_path_of(&temp), b"b").await.unwrap();
        files.remove_temp(1).await.unwrap();
        let left = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(left, 0);
        let _ = tokio::fs::remove_dir_all(dir).await;
    }

    #[tokio::test]
    async fn names_that_could_leave_the_directory_are_rejected() {
        let (files, dir) = files().await;
        let outside = dir.with_extension("outside");
        tokio::fs::write(&outside, b"secret").await.unwrap();
        for name in ["../x", "..", ".", "", "a/b", "a\\b", "/etc/passwd", "x\0y"] {
            assert_eq!(
                files.open(name).await.unwrap_err().code,
                ErrorCode::BackupNotFound,
                "{name:?}"
            );
            assert!(files.remove(name).await.is_err(), "{name:?}");
        }
        let escape = format!("../{}", outside.file_name().unwrap().to_string_lossy());
        assert!(files.open(&escape).await.is_err());
        assert!(files.remove(&escape).await.is_err());
        assert!(outside.exists());
        tokio::fs::write(files.temp_path(2), b"a").await.unwrap();
        assert!(files.promote(2, "../escaped.tar.gz").await.is_err());
        let _ = tokio::fs::remove_dir_all(dir).await;
        let _ = tokio::fs::remove_file(outside).await;
    }
}
