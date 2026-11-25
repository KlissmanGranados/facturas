use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::ExchangeRateRepository;
use crate::domain::error::{DomainResult, Failure};
use crate::domain::exchange_rate::{CurrencyPair, RateQuote, RateSource};

use super::errors::failure;

macro_rules! columns {
    () => {
        "source, from_currency, to_currency, rate, source_url, fetched_at"
    };
}

pub struct PgExchangeRateRepository {
    pool: PgPool,
}

impl PgExchangeRateRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_quote(row: &PgRow) -> DomainResult<RateQuote> {
    let code: String = row.try_get("source").map_err(failure)?;
    let source = RateSource::from_code(&code)
        .ok_or_else(|| Failure::internal(format!("unknown rate source {code}")))?;
    Ok(RateQuote {
        from: row.try_get("from_currency").map_err(failure)?,
        to: row.try_get("to_currency").map_err(failure)?,
        rate: row.try_get("rate").map_err(failure)?,
        source: source.display_name().to_string(),
        source_url: row.try_get("source_url").map_err(failure)?,
        fetched_at: row.try_get("fetched_at").map_err(failure)?,
    })
}

#[async_trait]
impl ExchangeRateRepository for PgExchangeRateRepository {
    async fn insert(&self, source: RateSource, quote: &RateQuote) -> DomainResult<()> {
        sqlx::query(
            "INSERT INTO exchange_rates (source, from_currency, to_currency, rate, source_url, fetched_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(source.as_str())
        .bind(&quote.from)
        .bind(&quote.to)
        .bind(quote.rate)
        .bind(&quote.source_url)
        .bind(quote.fetched_at)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(())
    }

    async fn latest(&self, pair: &CurrencyPair) -> DomainResult<Option<RateQuote>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM exchange_rates WHERE from_currency = $1 AND to_currency = $2 \
             ORDER BY fetched_at DESC, id DESC LIMIT 1"
        ))
        .bind(pair.from())
        .bind(pair.to())
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_quote).transpose()
    }

    async fn is_empty(&self) -> DomainResult<bool> {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM exchange_rates)")
            .fetch_one(&self.pool)
            .await
            .map_err(failure)?;
        Ok(!exists)
    }

    async fn history(
        &self,
        pair: &CurrencyPair,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> DomainResult<Vec<RateQuote>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM exchange_rates WHERE from_currency = $1 AND to_currency = $2 \
             AND fetched_at >= $3 AND fetched_at <= $4 ORDER BY fetched_at ASC, id ASC"
        ))
        .bind(pair.from())
        .bind(pair.to())
        .bind(from)
        .bind(to)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_quote).collect()
    }
}
