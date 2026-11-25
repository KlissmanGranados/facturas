use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};

use crate::application::ports::{SecurityRecord, SecurityRepository};
use crate::domain::error::DomainResult;

use super::errors::failure;

pub struct PgSecurityRepository {
    pool: PgPool,
}

impl PgSecurityRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl SecurityRepository for PgSecurityRepository {
    async fn find(&self, user_id: i64) -> DomainResult<SecurityRecord> {
        let row = sqlx::query(
            "SELECT email, (email_verified_at IS NOT NULL) AS email_verified, \
             mfa_secret_enc, mfa_pending_secret_enc, \
             (mfa_enabled_at IS NOT NULL) AS mfa_enabled, mfa_last_step \
             FROM users WHERE id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        let Some(row) = row else {
            return Ok(SecurityRecord::default());
        };
        Ok(SecurityRecord {
            email: row.try_get("email").map_err(failure)?,
            email_verified: row.try_get("email_verified").map_err(failure)?,
            mfa_secret: row.try_get("mfa_secret_enc").map_err(failure)?,
            mfa_pending_secret: row.try_get("mfa_pending_secret_enc").map_err(failure)?,
            mfa_enabled: row.try_get("mfa_enabled").map_err(failure)?,
            mfa_last_step: row.try_get("mfa_last_step").map_err(failure)?,
        })
    }

    async fn set_email(&self, user_id: i64, email: &str) -> DomainResult<()> {
        sqlx::query(
            "UPDATE users SET email = $2, email_verified_at = NULL, mfa_pending_secret_enc = NULL \
             WHERE id = $1",
        )
        .bind(user_id)
        .bind(email)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(())
    }

    async fn mark_email_verified(
        &self,
        user_id: i64,
        email: &str,
        now: DateTime<Utc>,
    ) -> DomainResult<bool> {
        let result =
            sqlx::query("UPDATE users SET email_verified_at = $3 WHERE id = $1 AND email = $2")
                .bind(user_id)
                .bind(email)
                .bind(now)
                .execute(&self.pool)
                .await
                .map_err(failure)?;
        Ok(result.rows_affected() == 1)
    }

    async fn set_pending_secret(&self, user_id: i64, sealed: &[u8]) -> DomainResult<()> {
        sqlx::query("UPDATE users SET mfa_pending_secret_enc = $2 WHERE id = $1")
            .bind(user_id)
            .bind(sealed)
            .execute(&self.pool)
            .await
            .map_err(failure)?;
        Ok(())
    }

    async fn enable_mfa(&self, user_id: i64, step: i64, now: DateTime<Utc>) -> DomainResult<bool> {
        let result = sqlx::query(
            "UPDATE users SET mfa_secret_enc = mfa_pending_secret_enc, \
             mfa_pending_secret_enc = NULL, mfa_enabled_at = $3, mfa_last_step = $2 \
             WHERE id = $1 AND mfa_enabled_at IS NULL AND mfa_pending_secret_enc IS NOT NULL",
        )
        .bind(user_id)
        .bind(step)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(result.rows_affected() == 1)
    }

    async fn disable_mfa(&self, user_id: i64) -> DomainResult<()> {
        sqlx::query(
            "UPDATE users SET mfa_secret_enc = NULL, mfa_pending_secret_enc = NULL, \
             mfa_enabled_at = NULL, mfa_last_step = NULL WHERE id = $1",
        )
        .bind(user_id)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(())
    }

    async fn claim_step(&self, user_id: i64, step: i64) -> DomainResult<bool> {
        let result = sqlx::query(
            "UPDATE users SET mfa_last_step = $2 \
             WHERE id = $1 AND (mfa_last_step IS NULL OR mfa_last_step < $2)",
        )
        .bind(user_id)
        .bind(step)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(result.rows_affected() == 1)
    }
}
