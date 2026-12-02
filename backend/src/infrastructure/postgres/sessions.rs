use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::{NewSession, SessionRepository, StoredSession};
use crate::domain::error::DomainResult;
use crate::domain::user::User;

use super::errors::failure;
use super::users::map_user;

pub struct PgSessionRepository {
    pool: PgPool,
}

impl PgSessionRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_session(row: &PgRow) -> DomainResult<StoredSession> {
    Ok(StoredSession {
        id: row.try_get("id").map_err(failure)?,
        user_id: row.try_get("user_id").map_err(failure)?,
        refresh_token_hash: row.try_get("refresh_token_hash").map_err(failure)?,
        expires_at: row.try_get("expires_at").map_err(failure)?,
        revoked_at: row.try_get("revoked_at").map_err(failure)?,
    })
}

#[async_trait]
impl SessionRepository for PgSessionRepository {
    async fn create(&self, session: NewSession) -> DomainResult<StoredSession> {
        let row = sqlx::query(
            "INSERT INTO auth_sessions (user_id, refresh_token_hash, expires_at, client_label) \
             VALUES ($1, $2, $3, $4) \
             RETURNING id, user_id, refresh_token_hash, expires_at, revoked_at",
        )
        .bind(session.user_id)
        .bind(&session.refresh_token_hash)
        .bind(session.expires_at)
        .bind(&session.client_label)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_session(&row)
    }

    async fn find(&self, id: i64) -> DomainResult<Option<StoredSession>> {
        let row = sqlx::query(
            "SELECT id, user_id, refresh_token_hash, expires_at, revoked_at \
             FROM auth_sessions WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_session).transpose()
    }

    async fn find_active_user(
        &self,
        id: i64,
        user_id: i64,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<User>> {
        let row = sqlx::query(
            "SELECT u.id, u.username, u.display_name, u.role, u.admin_granted, u.disabled_at, \
             u.must_change_password, u.created_at, u.email, \
             (u.email_verified_at IS NOT NULL) AS email_verified, \
             (u.mfa_enabled_at IS NOT NULL) AS mfa_enabled, \
             EXISTS (SELECT 1 FROM user_passkeys p WHERE p.user_id = u.id) AS has_passkeys \
             FROM auth_sessions s JOIN users u ON u.id = s.user_id \
             WHERE s.id = $1 AND s.user_id = $2 AND s.revoked_at IS NULL AND s.expires_at > $3",
        )
        .bind(id)
        .bind(user_id)
        .bind(now)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_user).transpose()
    }

    async fn rotate(
        &self,
        id: i64,
        current_hash: &str,
        new_hash: &str,
        now: DateTime<Utc>,
    ) -> DomainResult<bool> {
        let result = sqlx::query(
            "UPDATE auth_sessions SET refresh_token_hash = $3, last_used_at = $4 \
             WHERE id = $1 AND refresh_token_hash = $2 AND revoked_at IS NULL AND expires_at > $4",
        )
        .bind(id)
        .bind(current_hash)
        .bind(new_hash)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(result.rows_affected() == 1)
    }

    async fn revoke(&self, id: i64, user_id: i64, now: DateTime<Utc>) -> DomainResult<()> {
        sqlx::query(
            "UPDATE auth_sessions SET revoked_at = $3 \
             WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
        )
        .bind(id)
        .bind(user_id)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(())
    }

    async fn revoke_all(
        &self,
        user_id: i64,
        keep: Option<i64>,
        now: DateTime<Utc>,
    ) -> DomainResult<()> {
        sqlx::query(
            "UPDATE auth_sessions SET revoked_at = $2 \
             WHERE user_id = $1 AND revoked_at IS NULL AND ($3::bigint IS NULL OR id <> $3)",
        )
        .bind(user_id)
        .bind(now)
        .bind(keep)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(())
    }
}
