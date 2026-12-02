use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::GrantRepository;
use crate::domain::access::{Grant, GrantLevel};
use crate::domain::error::{DomainResult, Failure};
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

fn map_level(row: &PgRow) -> DomainResult<GrantLevel> {
    let value: String = row.try_get("level").map_err(failure)?;
    GrantLevel::parse(&value)
        .ok_or_else(|| Failure::internal(format!("unknown grant level {value}")))
}

fn map_grant(row: &PgRow) -> DomainResult<Grant> {
    Ok(Grant {
        reader: map_summary(row)?,
        level: map_level(row)?,
        created_at: row.try_get("created_at").map_err(failure)?,
    })
}

#[async_trait]
impl GrantRepository for PgGrantRepository {
    async fn readers_of(&self, owner_id: i64) -> DomainResult<Vec<Grant>> {
        let rows = sqlx::query(
            "SELECT u.id, u.username, u.display_name, g.level, g.created_at FROM account_grants g \
             JOIN users u ON u.id = g.reader_id WHERE g.owner_id = $1 ORDER BY u.username",
        )
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_grant).collect()
    }

    async fn owners_shared_with(
        &self,
        reader_id: i64,
    ) -> DomainResult<Vec<(UserSummary, GrantLevel)>> {
        let rows = sqlx::query(
            "SELECT u.id, u.username, u.display_name, g.level FROM account_grants g \
             JOIN users u ON u.id = g.owner_id WHERE g.reader_id = $1 ORDER BY u.username",
        )
        .bind(reader_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter()
            .map(|row| Ok((map_summary(row)?, map_level(row)?)))
            .collect()
    }

    async fn level_of(&self, owner_id: i64, reader_id: i64) -> DomainResult<Option<GrantLevel>> {
        let level = sqlx::query_scalar::<_, String>(
            "SELECT level FROM account_grants WHERE owner_id = $1 AND reader_id = $2",
        )
        .bind(owner_id)
        .bind(reader_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        level
            .map(|value| {
                GrantLevel::parse(&value)
                    .ok_or_else(|| Failure::internal(format!("unknown grant level {value}")))
            })
            .transpose()
    }

    async fn create(
        &self,
        owner_id: i64,
        reader: &UserSummary,
        level: GrantLevel,
    ) -> DomainResult<Grant> {
        let created_at = sqlx::query_scalar(
            "INSERT INTO account_grants (owner_id, reader_id, level) VALUES ($1, $2, $3) \
             RETURNING created_at",
        )
        .bind(owner_id)
        .bind(reader.id)
        .bind(level.as_str())
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        Ok(Grant {
            reader: reader.clone(),
            level,
            created_at,
        })
    }

    async fn set_level(
        &self,
        owner_id: i64,
        reader_id: i64,
        level: GrantLevel,
    ) -> DomainResult<Option<Grant>> {
        let row = sqlx::query(
            "WITH updated AS (UPDATE account_grants SET level = $3 \
             WHERE owner_id = $1 AND reader_id = $2 RETURNING reader_id, level, created_at) \
             SELECT u.id, u.username, u.display_name, g.level, g.created_at \
             FROM updated g JOIN users u ON u.id = g.reader_id",
        )
        .bind(owner_id)
        .bind(reader_id)
        .bind(level.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_grant).transpose()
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
