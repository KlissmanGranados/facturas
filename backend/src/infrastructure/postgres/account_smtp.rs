use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::AccountSmtpRepository;
use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::smtp::{AccountSmtp, OauthStatus, SmtpAuthMethod, SmtpTls, StoredAccountSmtp};

use super::errors::failure;

pub struct PgAccountSmtpRepository {
    pool: PgPool,
}

impl PgAccountSmtpRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

pub(super) fn map_row(row: &PgRow) -> DomainResult<StoredAccountSmtp> {
    let tls: String = row.try_get("tls").map_err(failure)?;
    let port: i32 = row.try_get("port").map_err(failure)?;
    let sealed_password: Option<Vec<u8>> = row.try_get("password_sealed").map_err(failure)?;
    let auth_method: String = row.try_get("auth_method").map_err(failure)?;
    let oauth_status: Option<String> = row.try_get("oauth_status").map_err(failure)?;
    Ok(StoredAccountSmtp {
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
        sealed_password,
    })
}

#[async_trait]
impl AccountSmtpRepository for PgAccountSmtpRepository {
    async fn find(&self, account_id: i64) -> DomainResult<Option<StoredAccountSmtp>> {
        let row = sqlx::query(
            "SELECT host, port, tls, username, password_sealed, from_email, from_name, enabled, \
             auth_method, oauth_email, oauth_status FROM account_smtp WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_row).transpose()
    }

    async fn save(
        &self,
        account_id: i64,
        stored: &StoredAccountSmtp,
    ) -> DomainResult<StoredAccountSmtp> {
        let smtp = &stored.smtp;
        let row = sqlx::query(
            "INSERT INTO account_smtp (account_id, host, port, tls, username, password_sealed, \
             from_email, from_name, enabled, auth_method) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
             ON CONFLICT (account_id) DO UPDATE SET host = EXCLUDED.host, port = EXCLUDED.port, \
             tls = EXCLUDED.tls, username = EXCLUDED.username, \
             password_sealed = EXCLUDED.password_sealed, from_email = EXCLUDED.from_email, \
             from_name = EXCLUDED.from_name, enabled = EXCLUDED.enabled \
             WHERE account_smtp.auth_method = EXCLUDED.auth_method \
             RETURNING host, port, tls, username, password_sealed, from_email, from_name, enabled, \
             auth_method, oauth_email, oauth_status",
        )
        .bind(account_id)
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
        // No row back: the existing one belongs to the other auth method
        // (a Microsoft connect won the race), so this save must not win.
        let row = row.ok_or_else(|| Failure::new(ErrorCode::SmtpMicrosoftFixed))?;
        map_row(&row)
    }

    async fn delete(&self, account_id: i64) -> DomainResult<()> {
        sqlx::query("DELETE FROM account_smtp WHERE account_id = $1")
            .bind(account_id)
            .execute(&self.pool)
            .await
            .map_err(failure)?;
        Ok(())
    }
}
