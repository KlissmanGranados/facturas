use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::WithholdingRepository;
use crate::domain::error::{DomainResult, Failure};
use crate::domain::withholding::{SubtrahendKind, Withholding, WithholdingBase, WithholdingDraft};

use super::errors::{failure, with_conflict_detail};

pub struct PgWithholdingRepository {
    pool: PgPool,
}

impl PgWithholdingRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// How many invoices use the withholding (an invoice counts once, whatever
/// its status), the way a client's `invoice_count` does.
macro_rules! withholding_count {
    () => {
        "(SELECT count(DISTINCT u.invoice_id) FROM invoice_withholdings u \
         WHERE u.owner_id = withholdings.owner_id AND u.withholding_id = withholdings.id) AS invoice_count"
    };
}

fn map_withholding(row: &PgRow) -> DomainResult<Withholding> {
    Ok(Withholding {
        id: row.try_get("id").map_err(failure)?,
        name: row.try_get("name").map_err(failure)?,
        rate: row.try_get("rate").map_err(failure)?,
        base: WithholdingBase::parse(row.try_get("base").map_err(failure)?)
            .ok_or_else(|| Failure::internal("unknown withholding base in storage"))?,
        base_tax_id: row.try_get("base_tax_id").map_err(failure)?,
        subtrahend: row.try_get("subtrahend").map_err(failure)?,
        subtrahend_currency_code: row.try_get("subtrahend_currency_code").map_err(failure)?,
        subtrahend_currency_symbol: row.try_get("subtrahend_currency_symbol").map_err(failure)?,
        subtrahend_kind: SubtrahendKind::parse(row.try_get("subtrahend_kind").map_err(failure)?)
            .ok_or_else(|| Failure::internal("unknown subtrahend kind in storage"))?,
        subtrahend_factor: row.try_get("subtrahend_factor").map_err(failure)?,
        is_default: row.try_get("is_default").map_err(failure)?,
        active: row.try_get("active").map_err(failure)?,
        invoice_count: row.try_get("invoice_count").map_err(failure)?,
    })
}

#[async_trait]
impl WithholdingRepository for PgWithholdingRepository {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<Withholding>> {
        let rows = sqlx::query(concat!(
            "SELECT id, name, rate, base, base_tax_id, subtrahend, subtrahend_currency_code, subtrahend_currency_symbol, subtrahend_kind, subtrahend_factor, is_default, active, ",
            withholding_count!(),
            " FROM withholdings WHERE owner_id = $1 ORDER BY lower(name), id"
        ))
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_withholding).collect()
    }

    async fn exists(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM withholdings WHERE owner_id = $1 AND id = $2)",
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
            "SELECT EXISTS (SELECT 1 FROM withholdings WHERE owner_id = $1 AND lower(name) = lower($2) \
             AND ($3::BIGINT IS NULL OR id <> $3))",
        )
        .bind(owner_id)
        .bind(name)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)
    }

    async fn create(&self, owner_id: i64, draft: &WithholdingDraft) -> DomainResult<Withholding> {
        let row = sqlx::query(
            "INSERT INTO withholdings (owner_id, name, rate, base, base_tax_id, subtrahend, subtrahend_currency_code, subtrahend_currency_symbol, subtrahend_kind, subtrahend_factor, is_default, active) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
             RETURNING id, name, rate, base, base_tax_id, subtrahend, subtrahend_currency_code, subtrahend_currency_symbol, subtrahend_kind, subtrahend_factor, is_default, active, 0::BIGINT AS invoice_count",
        )
        .bind(owner_id)
        .bind(&draft.name)
        .bind(draft.rate)
        .bind(draft.base.as_str())
        .bind(draft.base_tax_id)
        .bind(draft.subtrahend)
        .bind(&draft.subtrahend_currency_code)
        .bind(&draft.subtrahend_currency_symbol)
        .bind(draft.subtrahend_kind.as_str())
        .bind(draft.subtrahend_factor)
        .bind(draft.is_default)
        .bind(draft.active)
        .fetch_one(&self.pool)
        .await
        .map_err(|error| with_conflict_detail(error, |_| draft.duplicated_failure()))?;
        map_withholding(&row)
    }

    async fn update(
        &self,
        owner_id: i64,
        id: i64,
        draft: &WithholdingDraft,
    ) -> DomainResult<Option<Withholding>> {
        let row = sqlx::query(concat!(
            "UPDATE withholdings SET name = $3, rate = $4, base = $5, base_tax_id = $6, subtrahend = $7, subtrahend_currency_code = $8, subtrahend_currency_symbol = $9, subtrahend_kind = $10, subtrahend_factor = $11, is_default = $12, active = $13 \
             WHERE owner_id = $1 AND id = $2 \
             RETURNING id, name, rate, base, base_tax_id, subtrahend, subtrahend_currency_code, subtrahend_currency_symbol, subtrahend_kind, subtrahend_factor, is_default, active, ",
            withholding_count!()
        ))
        .bind(owner_id)
        .bind(id)
        .bind(&draft.name)
        .bind(draft.rate)
        .bind(draft.base.as_str())
        .bind(draft.base_tax_id)
        .bind(draft.subtrahend)
        .bind(&draft.subtrahend_currency_code)
        .bind(&draft.subtrahend_currency_symbol)
        .bind(draft.subtrahend_kind.as_str())
        .bind(draft.subtrahend_factor)
        .bind(draft.is_default)
        .bind(draft.active)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| with_conflict_detail(error, |_| draft.duplicated_failure()))?;
        row.as_ref().map(map_withholding).transpose()
    }

    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        let result = sqlx::query("DELETE FROM withholdings WHERE owner_id = $1 AND id = $2")
            .bind(owner_id)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(failure)?;
        Ok(result.rows_affected() > 0)
    }
}
