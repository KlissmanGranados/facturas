//! Adapters of the bank-sync queue: payload crypto (contract C2), the Redis
//! Streams publisher and result consumer (C1), and the background loops.

pub mod crypto;
pub mod redis_queue;
pub mod worker;

use std::sync::Arc;

use redis::aio::ConnectionManager;

use crate::application::bank_sync_engine::BankSyncEngine;

use self::crypto::{KEY_BYTES, PayloadCipher};
use self::redis_queue::{RedisBankSyncPublisher, ResultConsumer};
use self::worker::{BankSyncNotify, DISPATCH_INTERVAL, WATCHDOG_INTERVAL};
use super::wiring::BankSyncAdapters;

/// The bank-sync queue as configured: running (Redis connected, payload key
/// set) or unavailable.
pub struct BankSyncRuntime {
    pub adapters: BankSyncAdapters,
    notify: Arc<BankSyncNotify>,
    queue: Option<(redis::Client, ConnectionManager, PayloadCipher)>,
}

impl BankSyncRuntime {
    /// Connects to Redis when both `REDIS_URL` and the payload key are set;
    /// anything missing or failing leaves the automation unavailable with a
    /// warning (the backend still starts).
    pub async fn prepare(
        redis_url: Option<&str>,
        payload_key: Option<[u8; KEY_BYTES]>,
        run_timeout_minutes: i64,
    ) -> Self {
        let notify = Arc::new(BankSyncNotify::default());
        let mut adapters = BankSyncAdapters {
            wake: notify.clone(),
            run_timeout_minutes,
            ..BankSyncAdapters::default()
        };
        let (Some(url), Some(key)) = (redis_url, payload_key) else {
            tracing::warn!(
                "REDIS_URL or BANK_SYNC_PAYLOAD_KEY is not set: automatic bank sync is disabled"
            );
            return Self {
                adapters,
                notify,
                queue: None,
            };
        };
        let cipher = PayloadCipher::new(&key);
        let queue = match redis_queue::connect(url).await {
            Ok((client, conn)) => {
                adapters.publisher =
                    Arc::new(RedisBankSyncPublisher::new(conn.clone(), cipher.clone()));
                Some((client, conn, cipher))
            }
            Err(failure) => {
                tracing::warn!(code = %failure.code, detail = ?failure.detail, "Redis is not reachable: automatic bank sync is disabled");
                None
            }
        };
        Self {
            adapters,
            notify,
            queue,
        }
    }

    /// Starts the dispatcher, the result consumer and the watchdog when the
    /// queue is available.
    pub fn spawn(self, engine: &Arc<BankSyncEngine>) {
        let Some((client, conn, cipher)) = self.queue else {
            return;
        };
        worker::spawn_dispatcher(engine.clone(), self.notify, DISPATCH_INTERVAL);
        worker::spawn_watchdog(engine.clone(), WATCHDOG_INTERVAL);
        worker::spawn_result_consumer(ResultConsumer::new(
            client,
            conn,
            cipher,
            engine.clone(),
            consumer_name(),
        ));
        tracing::info!("automatic bank sync workers started");
    }
}

/// `hostname-pid`: unique per replica and process.
fn consumer_name() -> String {
    let host = std::env::var("HOSTNAME")
        .ok()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "backend".to_string());
    format!("{host}-{}", std::process::id())
}
