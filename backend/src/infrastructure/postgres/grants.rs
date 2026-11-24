use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::GrantRepository;
use crate::domain::access::Grant;
use crate::domain::error::DomainResult;
use crate::domain::user::UserSummary;

use super::errors::failure;

pub struct PgGrantRepository {
    pool: PgPool,
}

impl PgGrantRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_summary(row: &PgRow) -> DomainResult<UserSummary> {
    Ok(UserSummary {
        id: row.try_get("id").map_err(failure)?,
        username: row.try_get("username").map_err(failure)?,
        display_name: row.try_get("display_name").map_err(failure)?,
    })
}

fn map_grant(row: &PgRow) -> DomainResult<Grant> {
    Ok(Grant {
        reader: map_summary(row)?,
        created_at: row.try_get("created_at").map_err(failure)?,
    })
}

#[async_trait]
impl GrantRepository for PgGrantRepository {
    async fn readers_of(&self, owner_id: i64) -> DomainResult<Vec<Grant>> {
        let rows = sqlx::query(
            "SELECT u.id, u.username, u.display_name, g.created_at FROM account_grants g \
             JOIN users u ON u.id = g.reader_id WHERE g.owner_id = $1 ORDER BY u.username",
        )
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_grant).collect()
    }

    async fn owners_shared_with(&self, reader_id: i64) -> DomainResult<Vec<UserSummary>> {
        let rows = sqlx::query(
            "SELECT u.id, u.username, u.display_name FROM account_grants g \
             JOIN users u ON u.id = g.owner_id WHERE g.reader_id = $1 ORDER BY u.username",
        )
        .bind(reader_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_summary).collect()
    }

    async fn exists(&self, owner_id: i64, reader_id: i64) -> DomainResult<bool> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM account_grants WHERE owner_id = $1 AND reader_id = $2)",
        )
        .bind(owner_id)
        .bind(reader_id)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)
    }

    async fn create(&self, owner_id: i64, reader: &UserSummary) -> DomainResult<Grant> {
        let created_at = sqlx::query_scalar(
            "INSERT INTO account_grants (owner_id, reader_id) VALUES ($1, $2) RETURNING created_at",
        )
        .bind(owner_id)
        .bind(reader.id)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        Ok(Grant {
            reader: reader.clone(),
            created_at,
        })
    }

    async fn delete(&self, owner_id: i64, reader_id: i64) -> DomainResult<bool> {
        let result =
            sqlx::query("DELETE FROM account_grants WHERE owner_id = $1 AND reader_id = $2")
                .bind(owner_id)
                .bind(reader_id)
                .execute(&self.pool)
                .await
                .map_err(failure)?;
        Ok(result.rows_affected() > 0)
    }
}
