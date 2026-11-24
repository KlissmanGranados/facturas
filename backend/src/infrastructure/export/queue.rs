//! In-process side of the export queue: the jobs live in PostgreSQL, this
//! wakes the worker loop when one is queued and polls as a fallback (jobs
//! queued by another instance, jobs left behind by a restart, expired
//! leases).

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::application::exports::ExportWorker;
use crate::application::ports::ExportQueue;

pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(5);
/// How often finished exports past their retention are expired and their
/// files deleted.
pub const CLEANUP_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct NotifyQueue {
    notify: Notify,
}

impl ExportQueue for NotifyQueue {
    fn wake(&self) {
        // Stores a permit when the worker is busy, so no wake-up is lost.
        self.notify.notify_one();
    }
}

/// Runs jobs until the queue is empty, then sleeps until woken or until
/// `poll` elapses. Expired exports are cleaned up at start and then every
/// `CLEANUP_INTERVAL`.
pub fn spawn_worker(
    worker: Arc<ExportWorker>,
    queue: Arc<NotifyQueue>,
    poll: Duration,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut last_cleanup: Option<tokio::time::Instant> = None;
        loop {
            if last_cleanup.is_none_or(|at| at.elapsed() >= CLEANUP_INTERVAL) {
                if let Err(failure) = worker.expire_due().await {
                    tracing::warn!(code = %failure.code, detail = ?failure.detail, "export cleanup failed");
                }
                last_cleanup = Some(tokio::time::Instant::now());
            }
            loop {
                match worker.run_once().await {
                    Ok(true) => continue,
                    Ok(false) => break,
                    Err(failure) => {
                        tracing::warn!(code = %failure.code, detail = ?failure.detail, "export queue unavailable");
                        break;
                    }
                }
            }
            tokio::select! {
                () = queue.notify.notified() => {}
                () = tokio::time::sleep(poll) => {}
            }
        }
    })
}
