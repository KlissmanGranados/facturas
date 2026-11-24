use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::TaxRepository;
use crate::domain::error::DomainResult;
use crate::domain::tax::{Tax, TaxDraft};

use super::errors::{failure, with_conflict_detail};

pub struct PgTaxRepository {
    pool: PgPool,
}

impl PgTaxRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_tax(row: &PgRow) -> DomainResult<Tax> {
    Ok(Tax {
        id: row.try_get("id").map_err(failure)?,
        name: row.try_get("name").map_err(failure)?,
        rate: row.try_get("rate").map_err(failure)?,
        is_default: row.try_get("is_default").map_err(failure)?,
        active: row.try_get("active").map_err(failure)?,
    })
}

#[async_trait]
impl TaxRepository for PgTaxRepository {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<Tax>> {
        let rows = sqlx::query(
            "SELECT id, name, rate, is_default, active FROM taxes WHERE owner_id = $1 ORDER BY lower(name), id",
        )
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_tax).collect()
    }

    async fn exists(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM taxes WHERE owner_id = $1 AND id = $2)",
        )
        .bind(owner_id)
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)
    }

    async fn name_exists(
        &self,
        owner_id: i64,
        name: &str,
        exclude_id: Option<i64>,
    ) -> DomainResult<bool> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM taxes WHERE owner_id = $1 AND lower(name) = lower($2) \
             AND ($3::BIGINT IS NULL OR id <> $3))",
        )
        .bind(owner_id)
        .bind(name)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)
    }

    async fn create(&self, owner_id: i64, draft: &TaxDraft) -> DomainResult<Tax> {
        let row = sqlx::query(
            "INSERT INTO taxes (owner_id, name, rate, is_default, active) VALUES ($1, $2, $3, $4, $5) \
             RETURNING id, name, rate, is_default, active",
        )
        .bind(owner_id)
        .bind(&draft.name)
        .bind(draft.rate)
        .bind(draft.is_default)
        .bind(draft.active)
        .fetch_one(&self.pool)
        .await
        .map_err(|error| with_conflict_detail(error, |_| draft.duplicated_failure()))?;
        map_tax(&row)
    }

    async fn update(&self, owner_id: i64, id: i64, draft: &TaxDraft) -> DomainResult<Option<Tax>> {
        let row = sqlx::query(
            "UPDATE taxes SET name = $3, rate = $4, is_default = $5, active = $6 \
             WHERE owner_id = $1 AND id = $2 RETURNING id, name, rate, is_default, active",
        )
        .bind(owner_id)
        .bind(id)
        .bind(&draft.name)
        .bind(draft.rate)
        .bind(draft.is_default)
        .bind(draft.active)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| with_conflict_detail(error, |_| draft.duplicated_failure()))?;
        row.as_ref().map(map_tax).transpose()
    }

    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        let result = sqlx::query("DELETE FROM taxes WHERE owner_id = $1 AND id = $2")
            .bind(owner_id)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(failure)?;
        Ok(result.rows_affected() > 0)
    }
}
