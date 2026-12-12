use std::collections::HashMap;

use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::AttachmentRepository;
use crate::domain::attachment::{Attachment, NewAttachment, StoredAttachment};
use crate::domain::error::DomainResult;

use super::errors::failure;

pub struct PgAttachmentRepository {
    pool: PgPool,
}

impl PgAttachmentRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_attachment(row: &PgRow) -> DomainResult<Attachment> {
    Ok(Attachment {
        id: row.try_get("id").map_err(failure)?,
        invoice_id: row.try_get("invoice_id").map_err(failure)?,
        file_name: row.try_get("file_name").map_err(failure)?,
        content_type: row.try_get("content_type").map_err(failure)?,
        size_bytes: row.try_get("size_bytes").map_err(failure)?,
        send_by_email: row.try_get("send_by_email").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
    })
}

#[async_trait]
impl AttachmentRepository for PgAttachmentRepository {
    async fn list(&self, owner_id: i64, invoice_id: i64) -> DomainResult<Vec<Attachment>> {
        let rows = sqlx::query(
            "SELECT id, invoice_id, file_name, content_type, size_bytes, send_by_email, created_at FROM invoice_attachments \
             WHERE owner_id = $1 AND invoice_id = $2 ORDER BY id",
        )
        .bind(owner_id)
        .bind(invoice_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_attachment).collect()
    }

    async fn list_stored(
        &self,
        owner_id: i64,
        invoice_id: i64,
    ) -> DomainResult<Vec<StoredAttachment>> {
        let rows = sqlx::query(
            "SELECT id, invoice_id, file_name, content_type, size_bytes, send_by_email, created_at, stored_name \
             FROM invoice_attachments WHERE owner_id = $1 AND invoice_id = $2 ORDER BY id",
        )
        .bind(owner_id)
        .bind(invoice_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter()
            .map(|row| {
                Ok(StoredAttachment {
                    attachment: map_attachment(row)?,
                    stored_name: row.try_get("stored_name").map_err(failure)?,
                })
            })
            .collect()
    }

    async fn list_stored_many(
        &self,
        owner_id: i64,
        invoice_ids: &[i64],
    ) -> DomainResult<HashMap<i64, Vec<StoredAttachment>>> {
        let mut grouped: HashMap<i64, Vec<StoredAttachment>> = HashMap::new();
        if invoice_ids.is_empty() {
            return Ok(grouped);
        }
        let rows = sqlx::query(
            "SELECT id, invoice_id, file_name, content_type, size_bytes, send_by_email, created_at, stored_name \
             FROM invoice_attachments WHERE owner_id = $1 AND invoice_id = ANY($2) ORDER BY invoice_id, id",
        )
        .bind(owner_id)
        .bind(invoice_ids)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        for row in &rows {
            let attachment = map_attachment(row)?;
            grouped
                .entry(attachment.invoice_id)
                .or_default()
                .push(StoredAttachment {
                    attachment,
                    stored_name: row.try_get("stored_name").map_err(failure)?,
                });
        }
        Ok(grouped)
    }

    async fn find(
        &self,
        owner_id: i64,
        invoice_id: i64,
        id: i64,
    ) -> DomainResult<Option<StoredAttachment>> {
        let row = sqlx::query(
            "SELECT id, invoice_id, file_name, content_type, size_bytes, send_by_email, created_at, stored_name \
             FROM invoice_attachments WHERE owner_id = $1 AND invoice_id = $2 AND id = $3",
        )
        .bind(owner_id)
        .bind(invoice_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref()
            .map(|row| {
                Ok(StoredAttachment {
                    attachment: map_attachment(row)?,
                    stored_name: row.try_get("stored_name").map_err(failure)?,
                })
            })
            .transpose()
    }

    async fn create(
        &self,
        owner_id: i64,
        invoice_id: i64,
        attachment: &NewAttachment,
    ) -> DomainResult<Attachment> {
        let row = sqlx::query(
            "INSERT INTO invoice_attachments (owner_id, invoice_id, file_name, content_type, size_bytes, stored_name) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             RETURNING id, invoice_id, file_name, content_type, size_bytes, send_by_email, created_at",
        )
        .bind(owner_id)
        .bind(invoice_id)
        .bind(&attachment.file_name)
        .bind(&attachment.content_type)
        .bind(attachment.size_bytes)
        .bind(&attachment.stored_name)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_attachment(&row)
    }

    async fn set_send_by_email(
        &self,
        owner_id: i64,
        invoice_id: i64,
        id: i64,
        send_by_email: bool,
    ) -> DomainResult<Option<Attachment>> {
        let row = sqlx::query(
            "UPDATE invoice_attachments SET send_by_email = $4 \
             WHERE owner_id = $1 AND invoice_id = $2 AND id = $3 \
             RETURNING id, invoice_id, file_name, content_type, size_bytes, send_by_email, created_at",
        )
        .bind(owner_id)
        .bind(invoice_id)
        .bind(id)
        .bind(send_by_email)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_attachment).transpose()
    }

    async fn delete(
        &self,
        owner_id: i64,
        invoice_id: i64,
        id: i64,
    ) -> DomainResult<Option<String>> {
        sqlx::query_scalar::<_, String>(
            "DELETE FROM invoice_attachments WHERE owner_id = $1 AND invoice_id = $2 AND id = $3 RETURNING stored_name",
        )
        .bind(owner_id)
        .bind(invoice_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)
    }
}
