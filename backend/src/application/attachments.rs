use std::sync::Arc;

use crate::domain::attachment::{Attachment, NewAttachment, UploadedFile};
use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::user::User;

use super::access::AccessService;
use super::ports::{AttachmentRepository, FileStorage, InvoiceRepository, UploadSource};

#[derive(Debug, Clone, PartialEq)]
pub struct Download {
    pub attachment: Attachment,
    pub bytes: Vec<u8>,
}

pub struct AttachmentService {
    access: Arc<AccessService>,
    invoices: Arc<dyn InvoiceRepository>,
    attachments: Arc<dyn AttachmentRepository>,
    storage: Arc<dyn FileStorage>,
}

impl AttachmentService {
    pub fn new(
        access: Arc<AccessService>,
        invoices: Arc<dyn InvoiceRepository>,
        attachments: Arc<dyn AttachmentRepository>,
        storage: Arc<dyn FileStorage>,
    ) -> Self {
        Self {
            access,
            invoices,
            attachments,
            storage,
        }
    }

    pub async fn list(
        &self,
        actor: &User,
        account_id: i64,
        invoice_id: i64,
    ) -> DomainResult<Vec<Attachment>> {
        self.access.require_read(actor, account_id).await?;
        self.require_invoice(account_id, invoice_id).await?;
        self.attachments.list(account_id, invoice_id).await
    }

    pub async fn upload(
        &self,
        actor: &User,
        account_id: i64,
        invoice_id: i64,
        source: &mut dyn UploadSource,
    ) -> DomainResult<Vec<Attachment>> {
        self.access.require_write(actor, account_id).await?;
        self.require_invoice(account_id, invoice_id).await?;
        let mut stored: Vec<Attachment> = Vec::new();
        loop {
            let next = match source.next_file().await {
                Ok(next) => next,
                Err(failure) => {
                    return Err(self
                        .rollback(account_id, invoice_id, &stored, failure)
                        .await);
                }
            };
            let Some(file) = next else { break };
            match self.store(account_id, invoice_id, file).await {
                Ok(attachment) => stored.push(attachment),
                Err(failure) => {
                    return Err(self
                        .rollback(account_id, invoice_id, &stored, failure)
                        .await);
                }
            }
        }
        if stored.is_empty() {
            return Err(ErrorCode::AttachmentFileMissing.into());
        }
        Ok(stored)
    }

    pub async fn download(
        &self,
        actor: &User,
        account_id: i64,
        invoice_id: i64,
        id: i64,
    ) -> DomainResult<Download> {
        self.access.require_read(actor, account_id).await?;
        self.require_invoice(account_id, invoice_id).await?;
        let stored = self
            .attachments
            .find(account_id, invoice_id, id)
            .await?
            .ok_or(Failure::new(ErrorCode::AttachmentNotFound))?;
        let bytes = self.storage.read(&stored.stored_name).await?;
        Ok(Download {
            attachment: stored.attachment,
            bytes,
        })
    }

    pub async fn delete(
        &self,
        actor: &User,
        account_id: i64,
        invoice_id: i64,
        id: i64,
    ) -> DomainResult<()> {
        self.access.require_write(actor, account_id).await?;
        self.require_invoice(account_id, invoice_id).await?;
        let stored_name = self
            .attachments
            .delete(account_id, invoice_id, id)
            .await?
            .ok_or(Failure::new(ErrorCode::AttachmentNotFound))?;
        self.discard_file(&stored_name).await;
        Ok(())
    }

    /// Opts one attachment in or out of the invoice email. Owner only.
    pub async fn set_send_by_email(
        &self,
        actor: &User,
        account_id: i64,
        invoice_id: i64,
        id: i64,
        send_by_email: bool,
    ) -> DomainResult<Attachment> {
        self.access.require_write(actor, account_id).await?;
        self.require_invoice(account_id, invoice_id).await?;
        self.attachments
            .set_send_by_email(account_id, invoice_id, id, send_by_email)
            .await?
            .ok_or(Failure::new(ErrorCode::AttachmentNotFound))
    }

    async fn require_invoice(&self, account_id: i64, invoice_id: i64) -> DomainResult<()> {
        if self.invoices.exists(account_id, invoice_id).await? {
            Ok(())
        } else {
            Err(ErrorCode::InvoiceNotFound.into())
        }
    }

    async fn store(
        &self,
        account_id: i64,
        invoice_id: i64,
        file: UploadedFile,
    ) -> DomainResult<Attachment> {
        let stored_name = self.storage.save(&file.bytes).await?;
        let record = NewAttachment {
            file_name: file.file_name,
            content_type: file.content_type,
            size_bytes: i64::try_from(file.bytes.len()).map_err(Failure::internal)?,
            stored_name: stored_name.clone(),
        };
        match self
            .attachments
            .create(account_id, invoice_id, &record)
            .await
        {
            Ok(attachment) => Ok(attachment),
            Err(failure) => {
                self.discard_file(&stored_name).await;
                Err(failure)
            }
        }
    }

    async fn rollback(
        &self,
        account_id: i64,
        invoice_id: i64,
        stored: &[Attachment],
        failure: Failure,
    ) -> Failure {
        for attachment in stored {
            if let Ok(Some(name)) = self
                .attachments
                .delete(account_id, invoice_id, attachment.id)
                .await
            {
                self.discard_file(&name).await;
            }
        }
        failure
    }

    async fn discard_file(&self, stored_name: &str) {
        if let Err(failure) = self.storage.delete(stored_name).await {
            tracing::warn!(code = %failure.code, detail = ?failure.detail, "attachment file left behind");
        }
    }
}
