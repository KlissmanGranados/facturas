//! The bank-sync background loops: dispatcher, result consumer, watchdog.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::application::bank_sync_engine::BankSyncEngine;
use crate::application::ports::BankSyncWake;

use crate::infrastructure::supervise::{run_isolated, spawn_loop};

use super::redis_queue::ResultConsumer;

pub const DISPATCH_INTERVAL: Duration = Duration::from_secs(30);
pub const WATCHDOG_INTERVAL: Duration = Duration::from_secs(60);
const CONSUMER_ERROR_PAUSE: Duration = Duration::from_secs(5);

/// Wakes the dispatcher when an admin triggers a cycle.
#[derive(Default)]
pub struct BankSyncNotify {
    notify: Notify,
}

impl BankSyncWake for BankSyncNotify {
    fn wake(&self) {
        // Stores a permit when the dispatcher is busy: no wake-up is lost.
        self.notify.notify_one();
    }
}

pub fn spawn_dispatcher(
    engine: Arc<BankSyncEngine>,
    wake: Arc<BankSyncNotify>,
    poll: Duration,
) -> JoinHandle<()> {
    spawn_loop(
        "bank sync dispatcher",
        move || {
            let engine = engine.clone();
            async move {
                if let Err(failure) = engine.dispatch_once(Utc::now()).await {
                    tracing::warn!(code = %failure.code, detail = ?failure.detail, "bank sync dispatcher tick failed");
                }
            }
        },
        move || {
            let wake = wake.clone();
            async move {
                tokio::select! {
                    () = wake.notify.notified() => {}
                    () = tokio::time::sleep(poll) => {}
                }
            }
        },
    )
}

pub fn spawn_watchdog(engine: Arc<BankSyncEngine>, interval: Duration) -> JoinHandle<()> {
    spawn_loop(
        "bank sync watchdog",
        move || {
            let engine = engine.clone();
            async move {
                if let Err(failure) = engine.watchdog_once(Utc::now()).await {
                    tracing::warn!(code = %failure.code, detail = ?failure.detail, "bank sync watchdog tick failed");
                }
            }
        },
        move || tokio::time::sleep(interval),
    )
}

/// The consumer blocks inside `poll_once`, so there is no regular pause: a
/// failed or crashed poll waits `CONSUMER_ERROR_PAUSE`, a good one goes
/// straight on.
pub fn spawn_result_consumer(consumer: ResultConsumer) -> JoinHandle<()> {
    let consumer = Arc::new(consumer);
    tokio::spawn(async move {
        loop {
            let poll = consumer.clone();
            let failed = run_isolated("bank sync result consumer", async move {
                match poll.poll_once().await {
                    Ok(_) => false,
                    Err(failure) => {
                        tracing::warn!(code = %failure.code, detail = ?failure.detail, "bank sync result consumer failed");
                        true
                    }
                }
            })
            .await;
            if failed != Some(false) {
                tokio::time::sleep(CONSUMER_ERROR_PAUSE).await;
            }
        }
    })
}
