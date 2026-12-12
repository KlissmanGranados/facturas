//! PostgreSQL side of the dead-row purge, and the loop that runs it.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use tokio::task::JoinHandle;

use crate::application::maintenance::MaintenanceService;
use crate::application::ports::MaintenanceStore;
use crate::domain::error::DomainResult;

use super::postgres::errors::failure;
use super::supervise::spawn_loop_pause_first;

/// How often the purge runs. Two replicas may run it at the same moment.
pub const PURGE_INTERVAL: Duration = Duration::from_secs(60 * 60);

pub struct PgMaintenanceStore {
    pool: PgPool,
}

impl PgMaintenanceStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Both statements delete one bounded batch. The selection is a materialised
/// CTE, so it runs exactly once per statement. `FOR UPDATE SKIP LOCKED` makes
/// two replicas purging at the same moment take different rows instead of
/// waiting on each other, so every row is deleted exactly once.
///
/// Sessions: a row is dead when it was revoked, or when `expires_at` (the
/// absolute lifetime, fixed at login and never extended by a refresh) passed,
/// and that was before `cutoff`. A refresh needs `revoked_at IS NULL AND
/// expires_at > now`, so such a row can never be refreshed again. Migration
/// 0049 added `auth_sessions_expires_idx` and the partial
/// `auth_sessions_revoked_idx`, so a batch reads the dead rows through a
/// bitmap OR of the two instead of scanning the table.
///
/// Challenges: `expires_at < cutoff`, served by
/// `webauthn_challenges_expires_idx`.
#[async_trait]
impl MaintenanceStore for PgMaintenanceStore {
    async fn purge_sessions(&self, cutoff: DateTime<Utc>, limit: i64) -> DomainResult<u64> {
        let result = sqlx::query(
            "WITH doomed AS MATERIALIZED ( \
                 SELECT id FROM auth_sessions \
                 WHERE revoked_at < $1 OR expires_at < $1 \
                 ORDER BY id LIMIT $2 FOR UPDATE SKIP LOCKED) \
             DELETE FROM auth_sessions s USING doomed WHERE s.id = doomed.id",
        )
        .bind(cutoff)
        .bind(limit)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(result.rows_affected())
    }

    async fn purge_challenges(&self, cutoff: DateTime<Utc>, limit: i64) -> DomainResult<u64> {
        let result = sqlx::query(
            "WITH doomed AS MATERIALIZED ( \
                 SELECT id FROM webauthn_challenges \
                 WHERE expires_at < $1 \
                 ORDER BY expires_at LIMIT $2 FOR UPDATE SKIP LOCKED) \
             DELETE FROM webauthn_challenges c USING doomed WHERE c.id = doomed.id",
        )
        .bind(cutoff)
        .bind(limit)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(result.rows_affected())
    }
}

/// Runs the purge every `PURGE_INTERVAL`, logging only how many rows went.
pub fn spawn_purge_worker(service: Arc<MaintenanceService>) -> JoinHandle<()> {
    spawn_purge_worker_every(service, PURGE_INTERVAL)
}

/// The purge loop with an explicit interval. The first run comes one
/// interval after the start.
pub fn spawn_purge_worker_every(
    service: Arc<MaintenanceService>,
    interval: Duration,
) -> JoinHandle<()> {
    // Pause first: a deploy must not purge a large backlog the moment it starts.
    spawn_loop_pause_first(
        "dead row purge",
        move || {
            let service = service.clone();
            async move {
                match service.purge_once().await {
                    Ok(summary) => tracing::info!(
                        sessions = summary.sessions,
                        challenges = summary.challenges,
                        "dead rows purged"
                    ),
                    Err(failure) => {
                        tracing::warn!(code = %failure.code, "dead row purge failed");
                    }
                }
            }
        },
        move || tokio::time::sleep(interval),
    )
}
