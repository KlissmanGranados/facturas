//! In-process side of the backup queue: the backups live in PostgreSQL,
//! this wakes the worker loop when a manual one is queued and polls as a
//! fallback, which is also what notices a scheduled run that became due.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::application::backups::BackupWorker;
use crate::application::ports::BackupQueue;
use crate::infrastructure::supervise::spawn_loop;

/// Scheduled runs are noticed at least this often.
pub const POLL_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct BackupNotifyQueue {
    notify: Notify,
}

impl BackupQueue for BackupNotifyQueue {
    fn wake(&self) {
        // Stores a permit when the worker is busy, so no wake-up is lost.
        self.notify.notify_one();
    }
}

/// Runs backups until nothing is left to run, then sleeps until woken or
/// until `poll` elapses.
pub fn spawn_backup_worker(
    worker: Arc<BackupWorker>,
    queue: Arc<BackupNotifyQueue>,
    poll: Duration,
) -> JoinHandle<()> {
    spawn_loop(
        "backup queue",
        move || {
            let worker = worker.clone();
            async move {
                loop {
                    match worker.run_once(Utc::now()).await {
                        Ok(true) => continue,
                        Ok(false) => break,
                        Err(failure) => {
                            tracing::warn!(code = %failure.code, detail = ?failure.detail, "backup queue unavailable");
                            break;
                        }
                    }
                }
            }
        },
        move || {
            let queue = queue.clone();
            async move {
                tokio::select! {
                    () = queue.notify.notified() => {}
                    () = tokio::time::sleep(poll) => {}
                }
            }
        },
    )
}
