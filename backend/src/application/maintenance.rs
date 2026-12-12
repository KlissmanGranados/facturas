//! Periodic removal of dead rows: sessions that can never be refreshed again
//! and expired WebAuthn challenges. Deleting is irreversible, so each rule
//! keeps a retention period on top of "can never be used again".

use std::sync::Arc;

use chrono::Duration;

use crate::domain::error::DomainResult;

use super::ports::{Clock, MaintenanceStore};

/// How long a revoked session, or one whose absolute lifetime (`expires_at`)
/// ended, is kept before it is deleted.
pub const SESSION_RETENTION: Duration = Duration::days(30);
/// How long an expired WebAuthn challenge is kept before it is deleted.
pub const CHALLENGE_RETENTION: Duration = Duration::days(1);
/// Rows removed per statement.
pub const PURGE_BATCH: i64 = 1000;
/// Batches per table in one run; what is left waits for the next run.
pub const MAX_BATCHES: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PurgeSummary {
    pub sessions: u64,
    pub challenges: u64,
}

pub struct MaintenanceService {
    store: Arc<dyn MaintenanceStore>,
    clock: Arc<dyn Clock>,
}

impl MaintenanceService {
    pub fn new(store: Arc<dyn MaintenanceStore>, clock: Arc<dyn Clock>) -> Self {
        Self { store, clock }
    }

    /// A batch shorter than the limit ends the run for that table: with
    /// `SKIP LOCKED` it may mean another replica holds the rest, and that
    /// replica deletes them (and the next run catches anything left).
    ///
    /// One purge run: sessions, then challenges, in bounded batches.
    pub async fn purge_once(&self) -> DomainResult<PurgeSummary> {
        let now = self.clock.now();
        let session_cutoff = now - SESSION_RETENTION;
        let challenge_cutoff = now - CHALLENGE_RETENTION;
        let mut summary = PurgeSummary::default();
        for _ in 0..MAX_BATCHES {
            let removed = self
                .store
                .purge_sessions(session_cutoff, PURGE_BATCH)
                .await?;
            summary.sessions += removed;
            if removed < PURGE_BATCH.unsigned_abs() {
                break;
            }
        }
        for _ in 0..MAX_BATCHES {
            let removed = self
                .store
                .purge_challenges(challenge_cutoff, PURGE_BATCH)
                .await?;
            summary.challenges += removed;
            if removed < PURGE_BATCH.unsigned_abs() {
                break;
            }
        }
        Ok(summary)
    }
}
