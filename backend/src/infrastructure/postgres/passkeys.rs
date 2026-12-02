use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::application::ports::{
    NewChallenge, NewPasskey, PasskeyRepository, StoredChallenge, StoredPasskey,
    WebauthnChallengeStore,
};
use crate::domain::error::DomainResult;
use crate::domain::passkey::ChallengeKind;

use super::errors::failure;

macro_rules! passkey_columns {
    () => {
        "id, user_id, credential_id, passkey, name, created_at, last_used_at"
    };
}

pub struct PgPasskeyRepository {
    pool: PgPool,
}

impl PgPasskeyRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_passkey(row: &PgRow) -> DomainResult<StoredPasskey> {
    Ok(StoredPasskey {
        id: row.try_get("id").map_err(failure)?,
        user_id: row.try_get("user_id").map_err(failure)?,
        credential_id: row.try_get("credential_id").map_err(failure)?,
        credential: row.try_get("passkey").map_err(failure)?,
        name: row.try_get("name").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
        last_used_at: row.try_get("last_used_at").map_err(failure)?,
    })
}

#[async_trait]
impl PasskeyRepository for PgPasskeyRepository {
    async fn insert(&self, passkey: NewPasskey) -> DomainResult<StoredPasskey> {
        let row = sqlx::query(concat!(
            "INSERT INTO user_passkeys (user_id, credential_id, passkey, name) \
             VALUES ($1, $2, $3, $4) RETURNING ",
            passkey_columns!()
        ))
        .bind(passkey.user_id)
        .bind(&passkey.credential_id)
        .bind(&passkey.credential)
        .bind(&passkey.name)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_passkey(&row)
    }

    async fn list(&self, user_id: i64) -> DomainResult<Vec<StoredPasskey>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            passkey_columns!(),
            " FROM user_passkeys WHERE user_id = $1 ORDER BY id"
        ))
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_passkey).collect()
    }

    async fn delete(&self, user_id: i64, id: i64) -> DomainResult<bool> {
        let result = sqlx::query("DELETE FROM user_passkeys WHERE id = $1 AND user_id = $2")
            .bind(id)
            .bind(user_id)
            .execute(&self.pool)
            .await
            .map_err(failure)?;
        Ok(result.rows_affected() > 0)
    }

    async fn find_by_credential_id(
        &self,
        credential_id: &[u8],
    ) -> DomainResult<Option<StoredPasskey>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            passkey_columns!(),
            " FROM user_passkeys WHERE credential_id = $1"
        ))
        .bind(credential_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_passkey).transpose()
    }

    async fn record_use(
        &self,
        id: i64,
        credential: &serde_json::Value,
        used_at: DateTime<Utc>,
    ) -> DomainResult<()> {
        sqlx::query("UPDATE user_passkeys SET passkey = $2, last_used_at = $3 WHERE id = $1")
            .bind(id)
            .bind(credential)
            .bind(used_at)
            .execute(&self.pool)
            .await
            .map_err(failure)?;
        Ok(())
    }
}

pub struct PgWebauthnChallengeStore {
    pool: PgPool,
}

impl PgWebauthnChallengeStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl WebauthnChallengeStore for PgWebauthnChallengeStore {
    async fn issue(&self, challenge: NewChallenge) -> DomainResult<()> {
        // Expired ceremonies are dead weight: sweep them whenever a new one starts.
        sqlx::query("DELETE FROM webauthn_challenges WHERE expires_at < now()")
            .execute(&self.pool)
            .await
            .map_err(failure)?;
        sqlx::query(
            "INSERT INTO webauthn_challenges (id, user_id, kind, state, expires_at) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(challenge.id)
        .bind(challenge.user_id)
        .bind(challenge.kind.as_str())
        .bind(&challenge.state)
        .bind(challenge.expires_at)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(())
    }

    async fn consume(
        &self,
        id: Uuid,
        kind: ChallengeKind,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<StoredChallenge>> {
        let row = sqlx::query(
            "DELETE FROM webauthn_challenges WHERE id = $1 AND kind = $2 AND expires_at > $3 \
             RETURNING user_id, state",
        )
        .bind(id)
        .bind(kind.as_str())
        .bind(now)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.map(|row| {
            Ok(StoredChallenge {
                user_id: row.try_get("user_id").map_err(failure)?,
                state: row.try_get("state").map_err(failure)?,
            })
        })
        .transpose()
    }
}
