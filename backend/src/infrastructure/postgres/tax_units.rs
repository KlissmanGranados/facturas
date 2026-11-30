use async_trait::async_trait;
use chrono::NaiveDate;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::TaxUnitRepository;
use crate::domain::error::DomainResult;
use crate::domain::tax_unit::{TaxUnit, TaxUnitDraft};

use super::errors::failure;

macro_rules! columns {
    () => {
        "id, valid_from, value, gazette_ref, source, created_at"
    };
}

pub struct PgTaxUnitRepository {
    pool: PgPool,
}

impl PgTaxUnitRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_unit(row: &PgRow) -> DomainResult<TaxUnit> {
    Ok(TaxUnit {
        id: row.try_get("id").map_err(failure)?,
        valid_from: row.try_get("valid_from").map_err(failure)?,
        value: row.try_get("value").map_err(failure)?,
        gazette_ref: row.try_get("gazette_ref").map_err(failure)?,
        source: row.try_get("source").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
    })
}

#[async_trait]
impl TaxUnitRepository for PgTaxUnitRepository {
    async fn list(&self) -> DomainResult<Vec<TaxUnit>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM tax_units ORDER BY valid_from DESC"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_unit).collect()
    }

    async fn insert(&self, draft: &TaxUnitDraft) -> DomainResult<TaxUnit> {
        let row = sqlx::query(concat!(
            "INSERT INTO tax_units (valid_from, value, gazette_ref, source) \
             VALUES ($1, $2, $3, $4) RETURNING ",
            columns!()
        ))
        .bind(draft.valid_from)
        .bind(draft.value)
        .bind(&draft.gazette_ref)
        .bind(&draft.source)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_unit(&row)
    }

    async fn value_on(&self, date: NaiveDate) -> DomainResult<Option<TaxUnit>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM tax_units WHERE valid_from <= $1 ORDER BY valid_from DESC LIMIT 1"
        ))
        .bind(date)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_unit).transpose()
    }

    async fn delete(&self, id: i64) -> DomainResult<bool> {
        let result = sqlx::query("DELETE FROM tax_units WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(failure)?;
        Ok(result.rows_affected() > 0)
    }
}
