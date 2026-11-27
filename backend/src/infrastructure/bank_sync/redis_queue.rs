//! Redis Streams side of the bank-sync queue (contract C1/C2): the job
//! publisher the dispatcher uses and the consumer of the results stream.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use redis::AsyncCommands;
use redis::aio::{ConnectionManager, MultiplexedConnection};
use redis::streams::{
    StreamAutoClaimOptions, StreamAutoClaimReply, StreamId, StreamMaxlen, StreamReadOptions,
    StreamReadReply,
};
use uuid::Uuid;

use crate::application::bank_sync_engine::BankSyncEngine;
use crate::application::ports::BankSyncJobPublisher;
use crate::domain::error::{DomainResult, ErrorCode, Failure};

use super::crypto::{PayloadCipher, PayloadKind, aad};

pub const JOBS_STREAM: &str = "bank-sync:jobs";
pub const RESULTS_STREAM: &str = "bank-sync:results";
pub const JOBS_GROUP: &str = "bank-sync";
pub const RESULTS_GROUP: &str = "backend";
/// Contract version of the messages.
pub const MESSAGE_VERSION: &str = "1";
/// `MAXLEN ~` of both streams.
pub const MAX_STREAM_LEN: usize = 10_000;
/// Idle time after which a pending result is reclaimed.
pub const RESULT_MIN_IDLE_MS: usize = 60_000;
const READ_BATCH: usize = 10;
const CLAIM_BATCH: usize = 50;
const BLOCK_MS: usize = 5_000;
/// Slack added to the block time for the dedicated reader's response timeout.
const BLOCK_RESPONSE_SLACK: Duration = Duration::from_secs(10);

fn queue_failure(error: &redis::RedisError) -> Failure {
    // The message never carries the URL or the payload.
    Failure::internal(format!("bank sync queue error: {}", error.category()))
}

/// Creates both streams and their consumer groups when missing.
pub async fn ensure_groups(conn: &mut ConnectionManager) -> DomainResult<()> {
    for (stream, group) in [(JOBS_STREAM, JOBS_GROUP), (RESULTS_STREAM, RESULTS_GROUP)] {
        let created: redis::RedisResult<()> = conn.xgroup_create_mkstream(stream, group, "0").await;
        match created {
            Ok(()) => {}
            Err(error) if error.code() == Some("BUSYGROUP") => {}
            Err(error) => return Err(queue_failure(&error)),
        }
    }
    Ok(())
}

/// Connects (with automatic reconnection) and prepares the groups. The
/// client is kept to open the consumer's dedicated blocking connection.
pub async fn connect(url: &str) -> DomainResult<(redis::Client, ConnectionManager)> {
    let client = redis::Client::open(url)
        .map_err(|_| Failure::internal("REDIS_URL is not a valid Redis URL"))?;
    let mut conn = ConnectionManager::new(client.clone())
        .await
        .map_err(|error| queue_failure(&error))?;
    ensure_groups(&mut conn).await?;
    Ok((client, conn))
}

pub struct RedisBankSyncPublisher {
    conn: ConnectionManager,
    cipher: PayloadCipher,
}

impl RedisBankSyncPublisher {
    pub fn new(conn: ConnectionManager, cipher: PayloadCipher) -> Self {
        Self { conn, cipher }
    }
}

#[async_trait]
impl BankSyncJobPublisher for RedisBankSyncPublisher {
    fn available(&self) -> bool {
        true
    }

    async fn publish(&self, run_id: Uuid, attempt: i32, job_json: &[u8]) -> DomainResult<()> {
        let payload = self
            .cipher
            .encrypt(job_json, &aad(PayloadKind::Job, run_id, attempt))
            .map_err(|_| Failure::internal("bank sync job cannot be encrypted"))?;
        let mut conn = self.conn.clone();
        let _: Option<String> = conn
            .xadd_maxlen(
                JOBS_STREAM,
                StreamMaxlen::Approx(MAX_STREAM_LEN),
                "*",
                &[
                    ("v", MESSAGE_VERSION.to_string()),
                    ("runId", run_id.to_string()),
                    ("attempt", attempt.to_string()),
                    ("payload", payload),
                ],
            )
            .await
            .map_err(|error| queue_failure(&error))?;
        Ok(())
    }
}

/// The publisher of a backend without queue or payload key: every call
/// reports the feature as unavailable.
pub struct UnavailableBankSyncPublisher;

#[async_trait]
impl BankSyncJobPublisher for UnavailableBankSyncPublisher {
    fn available(&self) -> bool {
        false
    }

    async fn publish(&self, _: Uuid, _: i32, _: &[u8]) -> DomainResult<()> {
        Err(ErrorCode::BankSyncUnavailable.into())
    }
}

/// Reads the results stream as consumer `consumer` of group `backend`.
pub struct ResultConsumer {
    conn: ConnectionManager,
    /// Opens the dedicated connection of the blocking read: a blocking
    /// command would stall every other command of the shared connection
    /// and would hit its (short) response timeout.
    client: redis::Client,
    reader: tokio::sync::Mutex<Option<MultiplexedConnection>>,
    cipher: PayloadCipher,
    engine: Arc<BankSyncEngine>,
    consumer: String,
    min_idle_ms: usize,
    block_ms: usize,
}

impl ResultConsumer {
    pub fn new(
        client: redis::Client,
        conn: ConnectionManager,
        cipher: PayloadCipher,
        engine: Arc<BankSyncEngine>,
        consumer: String,
    ) -> Self {
        Self {
            conn,
            client,
            reader: tokio::sync::Mutex::new(None),
            cipher,
            engine,
            consumer,
            min_idle_ms: RESULT_MIN_IDLE_MS,
            block_ms: BLOCK_MS,
        }
    }

    /// Overrides the idle time after which a pending result is reclaimed
    /// and how long a read blocks (tests).
    pub fn with_timing(mut self, min_idle_ms: usize, block_ms: usize) -> Self {
        self.min_idle_ms = min_idle_ms;
        self.block_ms = block_ms;
        self
    }

    /// Reclaims results idle in other consumers' pending lists, then reads
    /// new ones (blocking up to the block time). Returns how many messages
    /// were handled.
    pub async fn poll_once(&self) -> DomainResult<usize> {
        let mut handled = 0;
        let mut conn = self.conn.clone();
        let claimed: StreamAutoClaimReply = conn
            .xautoclaim_options(
                RESULTS_STREAM,
                RESULTS_GROUP,
                &self.consumer,
                self.min_idle_ms,
                "0-0",
                StreamAutoClaimOptions::default().count(CLAIM_BATCH),
            )
            .await
            .map_err(|error| queue_failure(&error))?;
        for entry in &claimed.claimed {
            self.process(&mut conn, entry).await;
            handled += 1;
        }
        let options = StreamReadOptions::default()
            .group(RESULTS_GROUP, &self.consumer)
            .count(READ_BATCH)
            .block(self.block_ms);
        let reply = self.read_blocking(&options).await?;
        for key in reply.into_iter().flat_map(|reply| reply.keys) {
            for entry in &key.ids {
                self.process(&mut conn, entry).await;
                handled += 1;
            }
        }
        Ok(handled)
    }

    /// The blocking `XREADGROUP` on the dedicated connection. An empty
    /// stream is a normal `None`; on a real error the connection is dropped
    /// so the next poll reconnects (the worker backs off between polls).
    async fn read_blocking(
        &self,
        options: &StreamReadOptions,
    ) -> DomainResult<Option<StreamReadReply>> {
        let mut guard = self.reader.lock().await;
        if guard.is_none() {
            let timeout = Duration::from_millis(self.block_ms as u64) + BLOCK_RESPONSE_SLACK;
            let config = redis::AsyncConnectionConfig::new().set_response_timeout(Some(timeout));
            let conn = self
                .client
                .get_multiplexed_async_connection_with_config(&config)
                .await
                .map_err(|error| queue_failure(&error))?;
            *guard = Some(conn);
        }
        let Some(conn) = guard.as_mut() else {
            return Ok(None);
        };
        let reply: redis::RedisResult<Option<StreamReadReply>> =
            conn.xread_options(&[RESULTS_STREAM], &[">"], options).await;
        match reply {
            Ok(reply) => Ok(reply),
            Err(error) => {
                *guard = None;
                Err(queue_failure(&error))
            }
        }
    }

    /// Handles one entry and acknowledges it once its effect is durable.
    async fn process(&self, conn: &mut ConnectionManager, entry: &StreamId) {
        if self.decide(entry).await {
            let acked: redis::RedisResult<usize> = conn
                .xack(RESULTS_STREAM, RESULTS_GROUP, &[entry.id.as_str()])
                .await;
            if let Err(error) = acked {
                tracing::warn!(message_id = %entry.id, error = %error.category(), "bank sync result not acknowledged");
            }
        }
    }

    /// `true` when the message must be acknowledged: handled, duplicate or
    /// undecodable. `false` leaves it pending to be reclaimed later (the
    /// database work did not commit).
    async fn decide(&self, entry: &StreamId) -> bool {
        let field = |name: &str| entry.get::<String>(name);
        if field("v").as_deref() != Some(super::redis_queue::MESSAGE_VERSION) {
            tracing::warn!(message_id = %entry.id, "bank sync result with an unknown version dropped");
            return true;
        }
        let (Some(run_id), Some(attempt), Some(payload)) = (
            field("runId").and_then(|text| Uuid::parse_str(&text).ok()),
            field("attempt")
                .and_then(|text| text.parse::<i32>().ok())
                .filter(|attempt| *attempt >= 1),
            field("payload"),
        ) else {
            tracing::warn!(message_id = %entry.id, "bank sync result with invalid fields dropped");
            return true;
        };
        let Ok(plain) = self
            .cipher
            .decrypt(&payload, &aad(PayloadKind::Result, run_id, attempt))
        else {
            tracing::warn!(message_id = %entry.id, %run_id, attempt, "bank sync result that cannot be decrypted dropped");
            return true;
        };
        match self
            .engine
            .handle_result(run_id, attempt, &plain, Utc::now())
            .await
        {
            Ok(disposition) => {
                tracing::info!(%run_id, attempt, ?disposition, "bank sync result handled");
                true
            }
            Err(failure) => {
                tracing::warn!(%run_id, attempt, code = %failure.code, "bank sync result could not be applied; it stays pending");
                false
            }
        }
    }
}
