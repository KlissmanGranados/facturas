//! The bank-sync background loops: dispatcher, result consumer, watchdog.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::application::bank_sync_engine::BankSyncEngine;
use crate::application::ports::BankSyncWake;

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
    tokio::spawn(async move {
        loop {
            if let Err(failure) = engine.dispatch_once(Utc::now()).await {
                tracing::warn!(code = %failure.code, detail = ?failure.detail, "bank sync dispatcher tick failed");
            }
            tokio::select! {
                () = wake.notify.notified() => {}
                () = tokio::time::sleep(poll) => {}
            }
        }
    })
}

pub fn spawn_watchdog(engine: Arc<BankSyncEngine>, interval: Duration) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            if let Err(failure) = engine.watchdog_once(Utc::now()).await {
                tracing::warn!(code = %failure.code, detail = ?failure.detail, "bank sync watchdog tick failed");
            }
            tokio::time::sleep(interval).await;
        }
    })
}

pub fn spawn_result_consumer(consumer: ResultConsumer) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            if let Err(failure) = consumer.poll_once().await {
                tracing::warn!(code = %failure.code, detail = ?failure.detail, "bank sync result consumer failed");
                tokio::time::sleep(CONSUMER_ERROR_PAUSE).await;
            }
        }
    })
}
