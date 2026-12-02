use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::{NewUserRecord, UserCredentials, UserRepository};
use crate::domain::error::{DomainResult, Failure};
use crate::domain::user::{AdminChange, Role, User};

use super::errors::failure;

pub struct PgUserRepository {
    pool: PgPool,
}

impl PgUserRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Serializes the creation of the first admin across backend instances.
const FIRST_ADMIN_LOCK: i64 = 0x6661_6374_7572_6173;

/// Serializes administrator changes so the last-admin rule holds under races.
const ADMIN_CHANGE_LOCK: i64 = 0x6661_6374_6164_6d69;

/// An active user that is a pure admin or was granted administration rights.
const ADMIN_EXISTS: &str = "SELECT EXISTS (SELECT 1 FROM users \
    WHERE disabled_at IS NULL AND (role = 'admin' OR admin_granted))";

const INSERT_USER: &str = "INSERT INTO users (username, display_name, password_hash, role) \
    VALUES ($1, $2, $3, $4) \
    RETURNING id, username, display_name, role, admin_granted, disabled_at, \
    must_change_password, created_at, email, \
    false AS email_verified, false AS mfa_enabled, false AS has_passkeys";

macro_rules! user_columns {
    () => {
        "id, username, display_name, role, admin_granted, disabled_at, \
         must_change_password, created_at, email, \
         (email_verified_at IS NOT NULL) AS email_verified, \
         (mfa_enabled_at IS NOT NULL) AS mfa_enabled, \
         EXISTS (SELECT 1 FROM user_passkeys WHERE user_id = users.id) AS has_passkeys"
    };
}

pub(super) fn map_user(row: &PgRow) -> DomainResult<User> {
    let role: String = row.try_get("role").map_err(failure)?;
    Ok(User {
        id: row.try_get("id").map_err(failure)?,
        username: row.try_get("username").map_err(failure)?,
        display_name: row.try_get("display_name").map_err(failure)?,
        role: Role::parse(&role)
            .ok_or_else(|| Failure::internal(format!("unknown role {role}")))?,
        admin_granted: row.try_get("admin_granted").map_err(failure)?,
        disabled_at: row.try_get("disabled_at").map_err(failure)?,
        must_change_password: row.try_get("must_change_password").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
        email: row.try_get("email").map_err(failure)?,
        email_verified: row.try_get("email_verified").map_err(failure)?,
        mfa_enabled: row.try_get("mfa_enabled").map_err(failure)?,
        has_passkeys: row.try_get("has_passkeys").map_err(failure)?,
    })
}

#[async_trait]
impl UserRepository for PgUserRepository {
    async fn find_by_id(&self, id: i64) -> DomainResult<Option<User>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            user_columns!(),
            " FROM users WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_user).transpose()
    }

    async fn find_by_username(&self, username: &str) -> DomainResult<Option<User>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            user_columns!(),
            ", password_hash FROM users WHERE username = $1"
        ))
        .bind(username)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_user).transpose()
    }

    async fn find_credentials(&self, username: &str) -> DomainResult<Option<UserCredentials>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            user_columns!(),
            ", password_hash FROM users WHERE username = $1"
        ))
        .bind(username)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref()
            .map(|row| {
                Ok(UserCredentials {
                    user: map_user(row)?,
                    password_hash: row.try_get("password_hash").map_err(failure)?,
                })
            })
            .transpose()
    }

    async fn list(&self) -> DomainResult<Vec<User>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            user_columns!(),
            " FROM users ORDER BY username"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_user).collect()
    }

    async fn create(&self, record: NewUserRecord) -> DomainResult<User> {
        let row = sqlx::query(INSERT_USER)
            .bind(&record.username)
            .bind(&record.display_name)
            .bind(&record.password_hash)
            .bind(record.role.as_str())
            .fetch_one(&self.pool)
            .await
            .map_err(failure)?;
        map_user(&row)
    }

    async fn admin_exists(&self) -> DomainResult<bool> {
        sqlx::query_scalar::<_, bool>(ADMIN_EXISTS)
            .fetch_one(&self.pool)
            .await
            .map_err(failure)
    }

    async fn create_first_admin(&self, record: NewUserRecord) -> DomainResult<Option<User>> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(FIRST_ADMIN_LOCK)
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        let exists = sqlx::query_scalar::<_, bool>(ADMIN_EXISTS)
            .fetch_one(&mut *tx)
            .await
            .map_err(failure)?;
        if exists {
            return Ok(None);
        }
        let row = sqlx::query(INSERT_USER)
            .bind(&record.username)
            .bind(&record.display_name)
            .bind(&record.password_hash)
            .bind(record.role.as_str())
            .fetch_one(&mut *tx)
            .await
            .map_err(failure)?;
        tx.commit().await.map_err(failure)?;
        map_user(&row).map(Some)
    }

    async fn apply_admin_change(
        &self,
        actor_id: i64,
        target_id: i64,
        change: &AdminChange,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<User>> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(ADMIN_CHANGE_LOCK)
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        let row = sqlx::query(concat!(
            "SELECT ",
            user_columns!(),
            " FROM users WHERE id = $1 FOR UPDATE"
        ))
        .bind(target_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failure)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let target = map_user(&row)?;
        let others: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM users \
             WHERE id <> $1 AND disabled_at IS NULL AND (role = 'admin' OR admin_granted)",
        )
        .bind(target_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(failure)?;
        change.check(actor_id, &target, others)?;
        match change {
            AdminChange::SetDisabled(true) => {
                sqlx::query("UPDATE users SET disabled_at = $2 WHERE id = $1")
                    .bind(target_id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
            }
            AdminChange::SetDisabled(false) => {
                sqlx::query("UPDATE users SET disabled_at = NULL WHERE id = $1")
                    .bind(target_id)
                    .execute(&mut *tx)
                    .await
            }
            AdminChange::SetAdminGranted(granted) => {
                sqlx::query("UPDATE users SET admin_granted = $2 WHERE id = $1")
                    .bind(target_id)
                    .bind(granted)
                    .execute(&mut *tx)
                    .await
            }
            AdminChange::ResetPassword { password_hash } => {
                sqlx::query(
                    "UPDATE users SET password_hash = $2, must_change_password = true \
                     WHERE id = $1",
                )
                .bind(target_id)
                .bind(password_hash)
                .execute(&mut *tx)
                .await
            }
        }
        .map_err(failure)?;
        if change.revokes_sessions() {
            sqlx::query(
                "UPDATE auth_sessions SET revoked_at = $2 \
                 WHERE user_id = $1 AND revoked_at IS NULL",
            )
            .bind(target_id)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        }
        let updated = sqlx::query(concat!(
            "SELECT ",
            user_columns!(),
            " FROM users WHERE id = $1"
        ))
        .bind(target_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(failure)?;
        tx.commit().await.map_err(failure)?;
        map_user(&updated).map(Some)
    }

    async fn change_own_password(&self, user_id: i64, password_hash: &str) -> DomainResult<()> {
        sqlx::query(
            "UPDATE users SET password_hash = $2, must_change_password = false WHERE id = $1",
        )
        .bind(user_id)
        .bind(password_hash)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(())
    }
}
