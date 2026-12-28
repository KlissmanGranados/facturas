use std::sync::Arc;

use crate::domain::attachment::{NewAttachment, UploadedFile};
use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::pocket::PocketAttachment;
use crate::domain::user::User;

use super::access::AccessService;
use super::ports::{FileStorage, PocketAttachmentRepository, UploadSource};

/// Receipts of the pocket movements. `movement` is the pocket and the
/// movement ids.
pub struct PocketAttachmentService {
    access: Arc<AccessService>,
    attachments: Arc<dyn PocketAttachmentRepository>,
    storage: Arc<dyn FileStorage>,
}

impl PocketAttachmentService {
    pub fn new(
        access: Arc<AccessService>,
        attachments: Arc<dyn PocketAttachmentRepository>,
        storage: Arc<dyn FileStorage>,
    ) -> Self {
        Self {
            access,
            attachments,
            storage,
        }
    }

    pub async fn list(
        &self,
        actor: &User,
        account_id: i64,
        movement: (i64, i64),
    ) -> DomainResult<Vec<PocketAttachment>> {
        self.access.require_read(actor, account_id).await?;
        self.require_movement(account_id, movement).await?;
        self.attachments.list(account_id, movement).await
    }

    /// Stores every file of the request, or none of them.
    pub async fn upload(
        &self,
        actor: &User,
        account_id: i64,
        movement: (i64, i64),
        source: &mut dyn UploadSource,
    ) -> DomainResult<Vec<PocketAttachment>> {
        self.access.require_write(actor, account_id).await?;
        self.require_movement(account_id, movement).await?;
        let mut stored = Vec::new();
        match self
            .store_all(account_id, movement, source, &mut stored)
            .await
        {
            Ok(()) if stored.is_empty() => Err(ErrorCode::AttachmentFileMissing.into()),
            Ok(()) => Ok(stored),
            Err(failure) => {
                for attachment in &stored {
                    if let Ok(Some(name)) = self
                        .attachments
                        .delete(account_id, movement, attachment.id)
                        .await
                    {
                        self.discard_file(&name).await;
                    }
                }
                Err(failure)
            }
        }
    }

    pub async fn download(
        &self,
        actor: &User,
        account_id: i64,
        movement: (i64, i64),
        id: i64,
    ) -> DomainResult<(PocketAttachment, Vec<u8>)> {
        self.access.require_read(actor, account_id).await?;
        let stored = self
            .attachments
            .find(account_id, movement, id)
            .await?
            .ok_or(Failure::new(ErrorCode::AttachmentNotFound))?;
        let bytes = self.storage.read(&stored.stored_name).await?;
        Ok((stored.attachment, bytes))
    }

    pub async fn delete(
        &self,
        actor: &User,
        account_id: i64,
        movement: (i64, i64),
        id: i64,
    ) -> DomainResult<()> {
        self.access.require_write(actor, account_id).await?;
        let stored_name = self
            .attachments
            .delete(account_id, movement, id)
            .await?
            .ok_or(Failure::new(ErrorCode::AttachmentNotFound))?;
        self.discard_file(&stored_name).await;
        Ok(())
    }

    async fn require_movement(&self, account_id: i64, movement: (i64, i64)) -> DomainResult<()> {
        if self
            .attachments
            .movement_exists(account_id, movement)
            .await?
        {
            Ok(())
        } else {
            Err(ErrorCode::PocketMovementNotFound.into())
        }
    }

    async fn store_all(
        &self,
        account_id: i64,
        movement: (i64, i64),
        source: &mut dyn UploadSource,
        stored: &mut Vec<PocketAttachment>,
    ) -> DomainResult<()> {
        while let Some(file) = source.next_file().await? {
            stored.push(self.store(account_id, movement, file).await?);
        }
        Ok(())
    }

    async fn store(
        &self,
        account_id: i64,
        movement: (i64, i64),
        file: UploadedFile,
    ) -> DomainResult<PocketAttachment> {
        let size_bytes = i64::try_from(file.bytes.len()).map_err(Failure::internal)?;
        let stored_name = self.storage.save(&file.bytes).await?;
        let record = NewAttachment {
            file_name: file.file_name,
            content_type: file.content_type,
            size_bytes,
            stored_name: stored_name.clone(),
        };
        let created = self.attachments.create(account_id, movement, &record).await;
        if created.is_err() {
            self.discard_file(&stored_name).await;
        }
        created
    }

    async fn discard_file(&self, stored_name: &str) {
        if let Err(failure) = self.storage.delete(stored_name).await {
            tracing::warn!(code = %failure.code, detail = ?failure.detail, "pocket file left behind");
        }
    }
}
