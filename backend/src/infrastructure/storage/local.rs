use std::io::ErrorKind;
use std::path::PathBuf;

use async_trait::async_trait;
use uuid::Uuid;

use crate::application::ports::FileStorage;
use crate::domain::error::{DomainResult, ErrorCode, Failure};

const STORED_FILE_EXTENSION: &str = "bin";
const EXTENSION_SEPARATOR: char = '.';

pub struct LocalFileStorage {
    root: PathBuf,
}

impl LocalFileStorage {
    pub async fn new(root: PathBuf) -> std::io::Result<Self> {
        tokio::fs::create_dir_all(&root).await?;
        Ok(Self { root })
    }

    fn path_of(&self, stored_name: &str) -> DomainResult<PathBuf> {
        let valid = stored_name
            .split_once(EXTENSION_SEPARATOR)
            .is_some_and(|(stem, extension)| {
                Uuid::parse_str(stem).is_ok() && extension == STORED_FILE_EXTENSION
            });
        if valid {
            Ok(self.root.join(stored_name))
        } else {
            Err(Failure::internal(format!(
                "unexpected stored file name {stored_name}"
            )))
        }
    }
}

impl LocalFileStorage {
    /// Blocking open for streaming a stored file; `Ok(None)` when it is gone.
    pub fn open_blocking(&self, stored_name: &str) -> std::io::Result<Option<std::fs::File>> {
        let path = self
            .path_of(stored_name)
            .map_err(|failure| std::io::Error::other(failure.to_string()))?;
        match std::fs::File::open(path) {
            Ok(file) => Ok(Some(file)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[async_trait]
impl FileStorage for LocalFileStorage {
    async fn save(&self, bytes: &[u8]) -> DomainResult<String> {
        let stored_name = format!(
            "{}{EXTENSION_SEPARATOR}{STORED_FILE_EXTENSION}",
            Uuid::new_v4()
        );
        tokio::fs::write(self.path_of(&stored_name)?, bytes)
            .await
            .map_err(Failure::internal)?;
        Ok(stored_name)
    }

    async fn read(&self, stored_name: &str) -> DomainResult<Vec<u8>> {
        match tokio::fs::read(self.path_of(stored_name)?).await {
            Ok(bytes) => Ok(bytes),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                Err(ErrorCode::AttachmentNotFound.into())
            }
            Err(error) => Err(Failure::internal(error)),
        }
    }

    async fn delete(&self, stored_name: &str) -> DomainResult<()> {
        match tokio::fs::remove_file(self.path_of(stored_name)?).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(Failure::internal(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn saves_reads_and_deletes_with_generated_names() {
        let root = std::env::temp_dir().join(format!("facturas-storage-{}", Uuid::new_v4()));
        let storage = LocalFileStorage::new(root.clone()).await.unwrap();
        let name = storage.save(b"hello").await.unwrap();
        assert!(name.ends_with(".bin"));
        assert_eq!(storage.read(&name).await.unwrap(), b"hello");
        storage.delete(&name).await.unwrap();
        assert_eq!(
            storage.read(&name).await.unwrap_err().code,
            ErrorCode::AttachmentNotFound
        );
        assert_eq!(
            storage.read("../../etc/passwd").await.unwrap_err().code,
            ErrorCode::InternalUnexpected
        );
        tokio::fs::remove_dir_all(root).await.unwrap();
    }
}
