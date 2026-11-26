use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, Row, Transaction};

use crate::application::ports::{
    MicrosoftConnection, OAuthSession, OAuthTokenLock, SmtpOAuthRepository, StoredOAuth,
};
use crate::domain::error::{DomainResult, Failure};
use crate::domain::smtp::{AccountSmtp, MICROSOFT_HOST, MICROSOFT_PORT, OauthStatus, SmtpTls};

use super::account_smtp::map_row;
use super::errors::failure;

pub struct PgSmtpOAuthRepository {
    pool: PgPool,
}

impl PgSmtpOAuthRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_session(row: &PgRow) -> DomainResult<OAuthSession> {
    Ok(OAuthSession {
        id: row.try_get("id").map_err(failure)?,
        account_id: row.try_get("account_id").map_err(failure)?,
        user_id: row.try_get("user_id").map_err(failure)?,
        device_code_sealed: row.try_get("device_code_sealed").map_err(failure)?,
        expires_at: row.try_get("expires_at").map_err(failure)?,
        interval_seconds: i64::from(row.try_get::<i32, _>("interval_seconds").map_err(failure)?),
        next_poll_at: row.try_get("next_poll_at").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
    })
}

struct PgTokenLock {
    tx: Transaction<'static, Postgres>,
    account_id: i64,
    tokens: StoredOAuth,
}

#[async_trait]
impl OAuthTokenLock for PgTokenLock {
    fn tokens(&self) -> &StoredOAuth {
        &self.tokens
    }

    async fn store(
        mut self: Box<Self>,
        refresh_sealed: Vec<u8>,
        access_sealed: Vec<u8>,
        access_expires_at: DateTime<Utc>,
    ) -> DomainResult<()> {
        sqlx::query(
            "UPDATE account_smtp SET oauth_refresh_sealed = $2, oauth_access_sealed = $3, \
             oauth_access_expires_at = $4, oauth_status = 'connected' WHERE account_id = $1",
        )
        .bind(self.account_id)
        .bind(refresh_sealed)
        .bind(access_sealed)
        .bind(access_expires_at)
        .execute(&mut *self.tx)
        .await
        .map_err(failure)?;
        self.tx.commit().await.map_err(failure)
    }

    async fn require_reconnect(mut self: Box<Self>) -> DomainResult<()> {
        sqlx::query(
            "UPDATE account_smtp SET oauth_status = 'reconnect_required', \
             oauth_access_sealed = NULL, oauth_access_expires_at = NULL WHERE account_id = $1",
        )
        .bind(self.account_id)
        .execute(&mut *self.tx)
        .await
        .map_err(failure)?;
        self.tx.commit().await.map_err(failure)
    }
}

#[async_trait]
impl SmtpOAuthRepository for PgSmtpOAuthRepository {
    async fn create_session(&self, session: &OAuthSession, now: DateTime<Utc>) -> DomainResult<()> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        sqlx::query("DELETE FROM smtp_oauth_sessions WHERE account_id = $1 OR expires_at <= $2")
            .bind(session.account_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        sqlx::query(
            "INSERT INTO smtp_oauth_sessions (id, account_id, user_id, device_code_sealed, \
             expires_at, interval_seconds, next_poll_at, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(&session.id)
        .bind(session.account_id)
        .bind(session.user_id)
        .bind(&session.device_code_sealed)
        .bind(session.expires_at)
        .bind(i32::try_from(session.interval_seconds).map_err(Failure::internal)?)
        .bind(session.next_poll_at)
        .bind(session.created_at)
        .execute(&mut *tx)
        .await
        .map_err(failure)?;
        tx.commit().await.map_err(failure)
    }

    async fn find_session(&self, id: &str) -> DomainResult<Option<OAuthSession>> {
        let row = sqlx::query(
            "SELECT id, account_id, user_id, device_code_sealed, expires_at, interval_seconds, \
             next_poll_at, created_at FROM smtp_oauth_sessions WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_session).transpose()
    }

    async fn claim_poll(
        &self,
        id: &str,
        now: DateTime<Utc>,
        next_poll_at: DateTime<Utc>,
    ) -> DomainResult<bool> {
        let result = sqlx::query(
            "UPDATE smtp_oauth_sessions SET next_poll_at = $3 \
             WHERE id = $1 AND next_poll_at <= $2",
        )
        .bind(id)
        .bind(now)
        .bind(next_poll_at)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(result.rows_affected() == 1)
    }

    async fn reschedule_session(
        &self,
        id: &str,
        interval_seconds: i64,
        next_poll_at: DateTime<Utc>,
    ) -> DomainResult<()> {
        sqlx::query(
            "UPDATE smtp_oauth_sessions SET interval_seconds = $2, next_poll_at = $3 \
             WHERE id = $1",
        )
        .bind(id)
        .bind(i32::try_from(interval_seconds).map_err(Failure::internal)?)
        .bind(next_poll_at)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(())
    }

    async fn delete_session(&self, id: &str) -> DomainResult<()> {
        sqlx::query("DELETE FROM smtp_oauth_sessions WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(failure)?;
        Ok(())
    }

    async fn connect(
        &self,
        account_id: i64,
        session_id: &str,
        connection: &MicrosoftConnection,
    ) -> DomainResult<AccountSmtp> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        // An existing configuration keeps its sender name.
        let row = sqlx::query(
            "INSERT INTO account_smtp (account_id, host, port, tls, username, password_sealed, \
             from_email, from_name, enabled, auth_method, oauth_refresh_sealed, \
             oauth_access_sealed, oauth_access_expires_at, oauth_email, oauth_status) \
             VALUES ($1, $2, $3, $4, $5, NULL, $5, $6, TRUE, 'microsoft', $7, $8, $9, $5, \
             'connected') \
             ON CONFLICT (account_id) DO UPDATE SET host = EXCLUDED.host, port = EXCLUDED.port, \
             tls = EXCLUDED.tls, username = EXCLUDED.username, password_sealed = NULL, \
             from_email = EXCLUDED.from_email, enabled = TRUE, auth_method = 'microsoft', \
             oauth_refresh_sealed = EXCLUDED.oauth_refresh_sealed, \
             oauth_access_sealed = EXCLUDED.oauth_access_sealed, \
             oauth_access_expires_at = EXCLUDED.oauth_access_expires_at, \
             oauth_email = EXCLUDED.oauth_email, oauth_status = 'connected' \
             RETURNING host, port, tls, username, password_sealed, from_email, from_name, \
             enabled, auth_method, oauth_email, oauth_status",
        )
        .bind(account_id)
        .bind(MICROSOFT_HOST)
        .bind(i32::from(MICROSOFT_PORT))
        .bind(SmtpTls::StartTls.as_str())
        .bind(&connection.email)
        .bind(&connection.from_name)
        .bind(&connection.refresh_sealed)
        .bind(&connection.access_sealed)
        .bind(connection.access_expires_at)
        .fetch_one(&mut *tx)
        .await
        .map_err(failure)?;
        let stored = map_row(&row)?;
        sqlx::query("DELETE FROM smtp_oauth_sessions WHERE id = $1")
            .bind(session_id)
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        tx.commit().await.map_err(failure)?;
        Ok(stored.smtp)
    }

    async fn disconnect(&self, account_id: i64) -> DomainResult<()> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        sqlx::query(
            "UPDATE account_smtp SET auth_method = 'password', oauth_refresh_sealed = NULL, \
             oauth_access_sealed = NULL, oauth_access_expires_at = NULL, oauth_email = NULL, \
             oauth_status = NULL, enabled = FALSE \
             WHERE account_id = $1 AND auth_method = 'microsoft'",
        )
        .bind(account_id)
        .execute(&mut *tx)
        .await
        .map_err(failure)?;
        sqlx::query("DELETE FROM smtp_oauth_sessions WHERE account_id = $1")
            .bind(account_id)
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        tx.commit().await.map_err(failure)
    }

    async fn lock_tokens(&self, account_id: i64) -> DomainResult<Option<Box<dyn OAuthTokenLock>>> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        let row = sqlx::query(
            "SELECT oauth_refresh_sealed, oauth_access_sealed, oauth_access_expires_at, \
             oauth_email, oauth_status FROM account_smtp \
             WHERE account_id = $1 AND auth_method = 'microsoft' FOR UPDATE",
        )
        .bind(account_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failure)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let refresh_sealed: Option<Vec<u8>> =
            row.try_get("oauth_refresh_sealed").map_err(failure)?;
        let email: Option<String> = row.try_get("oauth_email").map_err(failure)?;
        let status: Option<String> = row.try_get("oauth_status").map_err(failure)?;
        let (Some(refresh_sealed), Some(email)) = (refresh_sealed, email) else {
            return Ok(None);
        };
        let tokens = StoredOAuth {
            refresh_sealed,
            access_sealed: row.try_get("oauth_access_sealed").map_err(failure)?,
            access_expires_at: row.try_get("oauth_access_expires_at").map_err(failure)?,
            email,
            status: status
                .as_deref()
                .and_then(OauthStatus::parse)
                .unwrap_or(OauthStatus::Connected),
        };
        Ok(Some(Box::new(PgTokenLock {
            tx,
            account_id,
            tokens,
        })))
    }
}
