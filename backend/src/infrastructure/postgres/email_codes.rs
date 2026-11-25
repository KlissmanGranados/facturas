use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};

use crate::application::ports::{EmailCodeRepository, NewEmailCode, StoredEmailCode};
use crate::domain::error::DomainResult;
use crate::domain::mfa::EmailPurpose;

use super::errors::failure;

pub struct PgEmailCodeRepository {
    pool: PgPool,
}

impl PgEmailCodeRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl EmailCodeRepository for PgEmailCodeRepository {
    async fn issue(&self, code: NewEmailCode) -> DomainResult<()> {
        let mut transaction = self.pool.begin().await.map_err(failure)?;
        sqlx::query(
            "UPDATE email_codes SET used_at = now() \
             WHERE user_id = $1 AND purpose = $2 AND used_at IS NULL",
        )
        .bind(code.user_id)
        .bind(code.purpose.as_str())
        .execute(&mut *transaction)
        .await
        .map_err(failure)?;
        sqlx::query(
            "INSERT INTO email_codes (user_id, purpose, code_hash, target_email, expires_at) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(code.user_id)
        .bind(code.purpose.as_str())
        .bind(&code.code_hash)
        .bind(&code.target_email)
        .bind(code.expires_at)
        .execute(&mut *transaction)
        .await
        .map_err(failure)?;
        transaction.commit().await.map_err(failure)
    }

    async fn take_attempt(
        &self,
        user_id: i64,
        purpose: EmailPurpose,
        now: DateTime<Utc>,
        max_attempts: i32,
    ) -> DomainResult<Option<StoredEmailCode>> {
        let row = sqlx::query(
            "UPDATE email_codes SET attempts = attempts + 1 WHERE id = ( \
                 SELECT id FROM email_codes \
                 WHERE user_id = $1 AND purpose = $2 AND used_at IS NULL \
                   AND expires_at > $3 AND attempts < $4 \
                 ORDER BY id DESC LIMIT 1 FOR UPDATE) \
             RETURNING id, code_hash, target_email",
        )
        .bind(user_id)
        .bind(purpose.as_str())
        .bind(now)
        .bind(max_attempts)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.map(|row| {
            Ok(StoredEmailCode {
                id: row.try_get("id").map_err(failure)?,
                code_hash: row.try_get("code_hash").map_err(failure)?,
                target_email: row.try_get("target_email").map_err(failure)?,
            })
        })
        .transpose()
    }

    async fn consume(&self, id: i64, now: DateTime<Utc>) -> DomainResult<bool> {
        let result =
            sqlx::query("UPDATE email_codes SET used_at = $2 WHERE id = $1 AND used_at IS NULL")
                .bind(id)
                .bind(now)
                .execute(&self.pool)
                .await
                .map_err(failure)?;
        Ok(result.rows_affected() == 1)
    }
}
