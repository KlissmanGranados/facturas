//! The background job that appends fresh rates to the history.

use std::sync::Arc;
use std::time::Duration;

use sqlx::{Connection, PgConnection, PgPool};
use tokio::task::JoinHandle;
use tokio::time::{MissedTickBehavior, interval_at};

use crate::application::Services;
use crate::application::exchange_rates::RefreshSummary;
use crate::domain::exchange_rate::CurrencyPair;
use crate::infrastructure::supervise::run_isolated;

/// Key of the Postgres advisory lock that lets one replica run a cycle.
pub const REFRESH_LOCK_KEY: i64 = 0x7261_7465_7273;

/// How long opening the cycle's own database session may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Runs one cycle under the advisory lock. `None` means another replica holds
/// the lock (or the database could not be reached) and nothing was fetched.
///
/// The lock is a session lock, so its lifetime is made the lifetime of a
/// connection that belongs to this cycle alone: it is opened here, outside
/// the pool, and dropped on every exit path. Dropping it closes the socket
/// and the server releases the lock when it sees the session end, so a
/// panic, a drop of the task or a failed unlock cannot leave the lock held,
/// and a pooled connection is never parked (or handed back still locked)
/// across the network calls.
pub async fn run_cycle(
    pool: &PgPool,
    services: &Services,
    pairs: &[CurrencyPair],
) -> Option<RefreshSummary> {
    let options = pool.connect_options();
    let connect = PgConnection::connect_with(&options);
    let mut connection = match tokio::time::timeout(CONNECT_TIMEOUT, connect).await {
        Ok(Ok(connection)) => connection,
        Ok(Err(error)) => {
            tracing::warn!(%error, "rate refresh skipped: no database connection");
            return None;
        }
        Err(_) => {
            tracing::warn!("rate refresh skipped: database connection timed out");
            return None;
        }
    };
    let locked: bool = match sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(REFRESH_LOCK_KEY)
        .fetch_one(&mut connection)
        .await
    {
        Ok(locked) => locked,
        Err(error) => {
            tracing::warn!(%error, "rate refresh skipped: lock query failed");
            return None;
        }
    };
    if !locked {
        let _ = connection.close().await;
        return None;
    }
    let summary = services.exchange_rates.refresh_all(pairs).await;
    // Unlocking first makes the release immediate; closing is the backstop
    // that frees the lock even when the unlock fails.
    let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(REFRESH_LOCK_KEY)
        .execute(&mut connection)
        .await;
    let _ = connection.close().await;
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
            let (pool, services, pairs) = (pool.clone(), services.clone(), pairs.clone());
            match run_isolated("exchange rate refresh", async move {
                run_cycle(&pool, &services, &pairs).await
            })
            .await
            {
                Some(Some(summary)) => tracing::info!(
                    ok = summary.ok,
                    failed = summary.failed,
                    "exchange rates refreshed"
                ),
                Some(None) => tracing::debug!("exchange rate refresh left to another replica"),
                None => {}
            }
        }
    })
}
