use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::{NewUserRecord, UserCredentials, UserRepository};
use crate::domain::error::{DomainResult, Failure};
use crate::domain::user::{Role, User};

use super::errors::failure;

pub struct PgUserRepository {
    pool: PgPool,
}

impl PgUserRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

macro_rules! user_columns {
    () => {
        "id, username, display_name, role, created_at, email, \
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
        let row = sqlx::query(
            "INSERT INTO users (username, display_name, password_hash, role) VALUES ($1, $2, $3, $4) \
             RETURNING id, username, display_name, role, created_at, email, \
             false AS email_verified, false AS mfa_enabled, false AS has_passkeys",
        )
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
        sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM users WHERE role = $1)")
            .bind(Role::Admin.as_str())
            .fetch_one(&self.pool)
            .await
            .map_err(failure)
    }
}
