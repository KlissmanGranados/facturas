//! The background job that appends fresh rates to the history.

use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use tokio::task::JoinHandle;
use tokio::time::{MissedTickBehavior, interval_at};

use crate::application::Services;
use crate::application::exchange_rates::RefreshSummary;
use crate::domain::exchange_rate::CurrencyPair;

/// Key of the Postgres advisory lock that lets one replica run a cycle.
pub const REFRESH_LOCK_KEY: i64 = 0x7261_7465_7273;

/// Runs one cycle under the advisory lock. `None` means another replica holds
/// the lock (or the database could not be reached) and nothing was fetched.
pub async fn run_cycle(
    pool: &PgPool,
    services: &Services,
    pairs: &[CurrencyPair],
) -> Option<RefreshSummary> {
    let mut connection = match pool.acquire().await {
        Ok(connection) => connection,
        Err(error) => {
            tracing::warn!(%error, "rate refresh skipped: no database connection");
            return None;
        }
    };
    let locked: bool = match sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(REFRESH_LOCK_KEY)
        .fetch_one(&mut *connection)
        .await
    {
        Ok(locked) => locked,
        Err(error) => {
            tracing::warn!(%error, "rate refresh skipped: lock query failed");
            return None;
        }
    };
    if !locked {
        return None;
    }
    let summary = services.exchange_rates.refresh_all(pairs).await;
    let unlocked = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(REFRESH_LOCK_KEY)
        .execute(&mut *connection)
        .await;
    if unlocked.is_err() {
        // Closing the session releases the lock, so it never stays held.
        let _ = connection.close().await;
    }
    Some(summary)
}

/// Refreshes `pairs` every `period`, skipping ticks missed while a cycle ran.
/// A failing or panicking cycle is logged and the loop carries on.
pub fn spawn_rate_refresh_worker(
    pool: PgPool,
    services: Arc<Services>,
    pairs: Vec<CurrencyPair>,
    period: Duration,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        // The startup bootstrap covers the first moment, so wait a full period.
        let mut ticker = interval_at(tokio::time::Instant::now() + period, period);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            let cycle = {
                let (pool, services, pairs) = (pool.clone(), services.clone(), pairs.clone());
                tokio::spawn(async move { run_cycle(&pool, &services, &pairs).await })
            };
            match cycle.await {
                Ok(Some(summary)) => tracing::info!(
                    ok = summary.ok,
                    failed = summary.failed,
                    "exchange rates refreshed"
                ),
                Ok(None) => tracing::debug!("exchange rate refresh left to another replica"),
                Err(error) => tracing::error!(%error, "exchange rate refresh cycle crashed"),
            }
        }
    })
}
