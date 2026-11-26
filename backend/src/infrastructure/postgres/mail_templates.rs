//! The account's email templates (`mail_templates`).

use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, Row, Transaction};

use crate::application::ports::{MailTemplateRepository, TemplateDeletion};
use crate::domain::error::DomainResult;
use crate::domain::mail_template::{MailTemplate, MailTemplateDraft};

use super::errors::failure;

pub struct PgMailTemplateRepository {
    pool: PgPool,
}

impl PgMailTemplateRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_row(row: &PgRow) -> DomainResult<MailTemplate> {
    Ok(MailTemplate {
        id: row.try_get("id").map_err(failure)?,
        name: row.try_get("name").map_err(failure)?,
        subject: row.try_get("subject").map_err(failure)?,
        body: row.try_get("body").map_err(failure)?,
        is_default: row.try_get("is_default").map_err(failure)?,
    })
}

/// Serializes the writes that depend on the account's set of templates (the
/// first one is the default, one default only, promotion on delete). It locks
/// the account's user row without blocking foreign-key checks of other tables.
async fn lock_account(tx: &mut Transaction<'_, Postgres>, account_id: i64) -> DomainResult<()> {
    sqlx::query("SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE")
        .bind(account_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(failure)?;
    Ok(())
}

#[async_trait]
impl MailTemplateRepository for PgMailTemplateRepository {
    async fn list(&self, account_id: i64) -> DomainResult<Vec<MailTemplate>> {
        let rows = sqlx::query(
            "SELECT id, name, subject, body, is_default FROM mail_templates \
             WHERE account_id = $1 ORDER BY is_default DESC, name, id",
        )
        .bind(account_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_row).collect()
    }

    async fn find(&self, account_id: i64, id: i64) -> DomainResult<Option<MailTemplate>> {
        let row = sqlx::query(
            "SELECT id, name, subject, body, is_default FROM mail_templates \
             WHERE account_id = $1 AND id = $2",
        )
        .bind(account_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_row).transpose()
    }

    async fn find_default(&self, account_id: i64) -> DomainResult<Option<MailTemplate>> {
        let row = sqlx::query(
            "SELECT id, name, subject, body, is_default FROM mail_templates \
             WHERE account_id = $1 AND is_default",
        )
        .bind(account_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_row).transpose()
    }

    async fn create(
        &self,
        account_id: i64,
        draft: &MailTemplateDraft,
    ) -> DomainResult<MailTemplate> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        lock_account(&mut tx, account_id).await?;
        let row = sqlx::query(
            "INSERT INTO mail_templates (account_id, name, subject, body, is_default) \
             VALUES ($1, $2, $3, $4, NOT EXISTS (SELECT 1 FROM mail_templates \
             WHERE account_id = $1)) RETURNING id, name, subject, body, is_default",
        )
        .bind(account_id)
        .bind(&draft.name)
        .bind(&draft.subject)
        .bind(&draft.body)
        .fetch_one(&mut *tx)
        .await
        .map_err(failure)?;
        let created = map_row(&row)?;
        tx.commit().await.map_err(failure)?;
        Ok(created)
    }

    async fn update(
        &self,
        account_id: i64,
        id: i64,
        draft: &MailTemplateDraft,
    ) -> DomainResult<Option<MailTemplate>> {
        let row = sqlx::query(
            "UPDATE mail_templates SET name = $3, subject = $4, body = $5, updated_at = now() \
             WHERE account_id = $1 AND id = $2 RETURNING id, name, subject, body, is_default",
        )
        .bind(account_id)
        .bind(id)
        .bind(&draft.name)
        .bind(&draft.subject)
        .bind(&draft.body)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_row).transpose()
    }

    async fn delete(&self, account_id: i64, id: i64) -> DomainResult<TemplateDeletion> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        lock_account(&mut tx, account_id).await?;
        let row = sqlx::query(
            "SELECT is_default FROM mail_templates WHERE account_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(account_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failure)?;
        let Some(row) = row else {
            return Ok(TemplateDeletion::NotFound);
        };
        let was_default: bool = row.try_get("is_default").map_err(failure)?;
        let names: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM recurring_invoices WHERE owner_id = $1 AND mail_template_id = $2 \
             ORDER BY name, id",
        )
        .bind(account_id)
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(failure)?;
        if !names.is_empty() {
            return Ok(TemplateDeletion::InUse(names));
        }
        sqlx::query("DELETE FROM mail_templates WHERE account_id = $1 AND id = $2")
            .bind(account_id)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        if was_default {
            sqlx::query(
                "UPDATE mail_templates SET is_default = TRUE WHERE id = (SELECT id FROM \
                 mail_templates WHERE account_id = $1 ORDER BY created_at, id LIMIT 1)",
            )
            .bind(account_id)
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        }
        tx.commit().await.map_err(failure)?;
        Ok(TemplateDeletion::Deleted)
    }

    async fn set_default(&self, account_id: i64, id: i64) -> DomainResult<Option<MailTemplate>> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        lock_account(&mut tx, account_id).await?;
        let exists = sqlx::query("SELECT 1 FROM mail_templates WHERE account_id = $1 AND id = $2")
            .bind(account_id)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(failure)?;
        if exists.is_none() {
            return Ok(None);
        }
        sqlx::query(
            "UPDATE mail_templates SET is_default = FALSE WHERE account_id = $1 AND is_default \
             AND id <> $2",
        )
        .bind(account_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(failure)?;
        let row = sqlx::query(
            "UPDATE mail_templates SET is_default = TRUE WHERE account_id = $1 AND id = $2 \
             RETURNING id, name, subject, body, is_default",
        )
        .bind(account_id)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(failure)?;
        let updated = map_row(&row)?;
        tx.commit().await.map_err(failure)?;
        Ok(Some(updated))
    }
}
