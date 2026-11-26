//! The account's mail senders (`mail_senders`).

use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, Row, Transaction};

use crate::application::ports::{MailSenderRepository, SenderDeletion};
use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::smtp::{
    AccountSmtp, MailSender, OauthStatus, SmtpAuthMethod, SmtpTls, StoredAccountSmtp,
    StoredMailSender,
};

use super::errors::failure;

/// Columns of `mail_senders` in the order `map_row` reads them (no secrets
/// other than the sealed password).
macro_rules! columns {
    () => {
        "id, name, is_default, host, port, tls, username, password_sealed, from_email, \
         from_name, enabled, auth_method, oauth_email, oauth_status"
    };
}
pub(super) use columns;

pub struct PgMailSenderRepository {
    pool: PgPool,
}

impl PgMailSenderRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

pub(super) fn map_row(row: &PgRow) -> DomainResult<StoredMailSender> {
    let tls: String = row.try_get("tls").map_err(failure)?;
    let port: i32 = row.try_get("port").map_err(failure)?;
    let sealed_password: Option<Vec<u8>> = row.try_get("password_sealed").map_err(failure)?;
    let auth_method: String = row.try_get("auth_method").map_err(failure)?;
    let oauth_status: Option<String> = row.try_get("oauth_status").map_err(failure)?;
    Ok(StoredMailSender {
        sender: MailSender {
            id: row.try_get("id").map_err(failure)?,
            name: row.try_get("name").map_err(failure)?,
            is_default: row.try_get("is_default").map_err(failure)?,
            smtp: AccountSmtp {
                host: row.try_get("host").map_err(failure)?,
                port: u16::try_from(port).map_err(Failure::internal)?,
                tls: SmtpTls::parse(&tls)
                    .ok_or_else(|| Failure::internal(format!("unknown smtp tls {tls}")))?,
                username: row.try_get("username").map_err(failure)?,
                from_email: row.try_get("from_email").map_err(failure)?,
                from_name: row.try_get("from_name").map_err(failure)?,
                enabled: row.try_get("enabled").map_err(failure)?,
                password_set: sealed_password.is_some(),
                auth_method: SmtpAuthMethod::parse(&auth_method)
                    .ok_or_else(|| Failure::internal(format!("unknown smtp auth {auth_method}")))?,
                oauth_email: row.try_get("oauth_email").map_err(failure)?,
                oauth_status: oauth_status.as_deref().and_then(OauthStatus::parse),
            },
        },
        sealed_password,
    })
}

/// Serializes the writes that depend on the account's set of senders (the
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
impl MailSenderRepository for PgMailSenderRepository {
    async fn list(&self, account_id: i64) -> DomainResult<Vec<StoredMailSender>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM mail_senders WHERE account_id = $1 ORDER BY is_default DESC, name, id"
        ))
        .bind(account_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_row).collect()
    }

    async fn find(&self, account_id: i64, id: i64) -> DomainResult<Option<StoredMailSender>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM mail_senders WHERE account_id = $1 AND id = $2"
        ))
        .bind(account_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_row).transpose()
    }

    async fn find_default(&self, account_id: i64) -> DomainResult<Option<StoredMailSender>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM mail_senders WHERE account_id = $1 AND is_default"
        ))
        .bind(account_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_row).transpose()
    }

    async fn create(
        &self,
        account_id: i64,
        name: &str,
        stored: &StoredAccountSmtp,
    ) -> DomainResult<StoredMailSender> {
        let smtp = &stored.smtp;
        let mut tx = self.pool.begin().await.map_err(failure)?;
        lock_account(&mut tx, account_id).await?;
        let row = sqlx::query(concat!(
            "INSERT INTO mail_senders (account_id, name, is_default, host, port, tls, username, \
             password_sealed, from_email, from_name, enabled, auth_method) \
             VALUES ($1, $2, NOT EXISTS (SELECT 1 FROM mail_senders WHERE account_id = $1), \
             $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING ",
            columns!()
        ))
        .bind(account_id)
        .bind(name)
        .bind(&smtp.host)
        .bind(i32::from(smtp.port))
        .bind(smtp.tls.as_str())
        .bind(&smtp.username)
        .bind(&stored.sealed_password)
        .bind(&smtp.from_email)
        .bind(&smtp.from_name)
        .bind(smtp.enabled)
        .bind(smtp.auth_method.as_str())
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
        name: &str,
        stored: &StoredAccountSmtp,
    ) -> DomainResult<Option<StoredMailSender>> {
        let smtp = &stored.smtp;
        let row = sqlx::query(concat!(
            "UPDATE mail_senders SET name = $3, host = $4, port = $5, tls = $6, username = $7, \
             password_sealed = $8, from_email = $9, from_name = $10, enabled = $11, \
             updated_at = now() \
             WHERE account_id = $1 AND id = $2 AND auth_method = $12 RETURNING ",
            columns!()
        ))
        .bind(account_id)
        .bind(id)
        .bind(name)
        .bind(&smtp.host)
        .bind(i32::from(smtp.port))
        .bind(smtp.tls.as_str())
        .bind(&smtp.username)
        .bind(&stored.sealed_password)
        .bind(&smtp.from_email)
        .bind(&smtp.from_name)
        .bind(smtp.enabled)
        .bind(smtp.auth_method.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        if let Some(row) = row {
            return map_row(&row).map(Some);
        }
        // No row back: either the sender does not exist or its auth method
        // changed under this save (a Microsoft connect won the race), which
        // must not be overwritten.
        let exists = sqlx::query("SELECT 1 FROM mail_senders WHERE account_id = $1 AND id = $2")
            .bind(account_id)
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(failure)?;
        match exists {
            Some(_) => Err(Failure::new(ErrorCode::SmtpMicrosoftFixed)),
            None => Ok(None),
        }
    }

    async fn delete(&self, account_id: i64, id: i64) -> DomainResult<SenderDeletion> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        lock_account(&mut tx, account_id).await?;
        let row = sqlx::query(
            "SELECT is_default FROM mail_senders WHERE account_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(account_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failure)?;
        let Some(row) = row else {
            return Ok(SenderDeletion::NotFound);
        };
        let was_default: bool = row.try_get("is_default").map_err(failure)?;
        let names: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM recurring_invoices WHERE owner_id = $1 AND sender_id = $2 \
             ORDER BY name, id",
        )
        .bind(account_id)
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(failure)?;
        if !names.is_empty() {
            return Ok(SenderDeletion::InUse(names));
        }
        sqlx::query("DELETE FROM mail_senders WHERE account_id = $1 AND id = $2")
            .bind(account_id)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        if was_default {
            sqlx::query(
                "UPDATE mail_senders SET is_default = TRUE WHERE id = (SELECT id FROM \
                 mail_senders WHERE account_id = $1 ORDER BY created_at, id LIMIT 1)",
            )
            .bind(account_id)
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        }
        tx.commit().await.map_err(failure)?;
        Ok(SenderDeletion::Deleted)
    }

    async fn set_default(
        &self,
        account_id: i64,
        id: i64,
    ) -> DomainResult<Option<StoredMailSender>> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        lock_account(&mut tx, account_id).await?;
        let exists = sqlx::query("SELECT 1 FROM mail_senders WHERE account_id = $1 AND id = $2")
            .bind(account_id)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(failure)?;
        if exists.is_none() {
            return Ok(None);
        }
        sqlx::query(
            "UPDATE mail_senders SET is_default = FALSE WHERE account_id = $1 AND is_default \
             AND id <> $2",
        )
        .bind(account_id)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(failure)?;
        let row = sqlx::query(concat!(
            "UPDATE mail_senders SET is_default = TRUE WHERE account_id = $1 AND id = $2 \
             RETURNING ",
            columns!()
        ))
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
