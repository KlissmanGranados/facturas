//! Redis Streams side of the bank-sync queue (contract C1/C2): the job
//! publisher the dispatcher uses and the consumer of the results stream.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use redis::AsyncCommands;
use redis::aio::{ConnectionManager, MultiplexedConnection};
use redis::streams::{
    StreamAutoClaimOptions, StreamAutoClaimReply, StreamId, StreamMaxlen, StreamPendingCountReply,
    StreamReadOptions, StreamReadReply,
};
use uuid::Uuid;

use crate::application::bank_sync_engine::BankSyncEngine;
use crate::application::ports::BankSyncJobPublisher;
use crate::domain::error::{DomainResult, ErrorCode, Failure};

use crate::infrastructure::supervise::run_isolated;

use super::crypto::{PayloadCipher, PayloadKind, aad};

pub const JOBS_STREAM: &str = "bank-sync:jobs";
pub const RESULTS_STREAM: &str = "bank-sync:results";
pub const JOBS_GROUP: &str = "bank-sync";
pub const RESULTS_GROUP: &str = "backend";
/// Where a result that cannot be processed is moved (the counterpart of the
/// worker's `bank-sync:jobs:dead`): the original is acknowledged, so it is
/// never delivered again.
pub const RESULTS_DEAD_STREAM: &str = "bank-sync:results:dead";
/// A result delivered more often than this is dead-lettered instead of being
/// reclaimed again. Redis counts each delivery, and a failed one is
/// reclaimed no sooner than `RESULT_MIN_IDLE_MS` later, so ten deliveries
/// span about ten minutes: the run timeout, after which the watchdog has
/// failed the run anyway and a late result would be ignored.
pub const MAX_RESULT_DELIVERIES: usize = 10;
/// Longest a single result may take to apply before the consumer gives up on
/// it (it stays pending, counted as a delivery). Below `RESULT_MIN_IDLE_MS`,
/// so a consumer lets go of a message before another one may reclaim it.
pub const RESULT_HANDLING_TIMEOUT: Duration = Duration::from_secs(30);
/// `MAXLEN ~` of the dead-letter stream, as in the worker's.
const DEAD_LETTER_MAXLEN: usize = 1_000;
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
    results_stream: String,
    group: String,
    dead_stream: String,
    handling_timeout: Duration,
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
            results_stream: RESULTS_STREAM.to_string(),
            group: RESULTS_GROUP.to_string(),
            dead_stream: RESULTS_DEAD_STREAM.to_string(),
            handling_timeout: RESULT_HANDLING_TIMEOUT,
        }
    }

    /// Reads another stream and group than the contract's (tests, so they
    /// never touch the streams of a real deployment).
    pub fn with_streams(mut self, results_stream: &str, group: &str, dead_stream: &str) -> Self {
        self.results_stream = results_stream.to_string();
        self.group = group.to_string();
        self.dead_stream = dead_stream.to_string();
        self
    }

    /// Overrides how long applying one result may take (tests).
    pub fn with_handling_timeout(mut self, timeout: Duration) -> Self {
        self.handling_timeout = timeout;
        self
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
                &self.results_stream,
                &self.group,
                &self.consumer,
                self.min_idle_ms,
                "0-0",
                StreamAutoClaimOptions::default().count(CLAIM_BATCH),
            )
            .await
            .map_err(|error| queue_failure(&error))?;
        for entry in &claimed.claimed {
            self.process(&mut conn, entry, true).await;
            handled += 1;
        }
        let options = StreamReadOptions::default()
            .group(&self.group, &self.consumer)
            .count(READ_BATCH)
            .block(self.block_ms);
        let reply = self.read_blocking(&options).await?;
        for key in reply.into_iter().flat_map(|reply| reply.keys) {
            for entry in &key.ids {
                self.process(&mut conn, entry, false).await;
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
        let reply: redis::RedisResult<Option<StreamReadReply>> = conn
            .xread_options(&[self.results_stream.as_str()], &[">"], options)
            .await;
        match reply {
            Ok(reply) => Ok(reply),
            Err(error) => {
                *guard = None;
                Err(queue_failure(&error))
            }
        }
    }

    /// Handles one entry and acknowledges it once its effect is durable (or
    /// once it is parked in the dead-letter stream).
    async fn process(&self, conn: &mut ConnectionManager, entry: &StreamId, reclaimed: bool) {
        let deliveries = if reclaimed {
            self.deliveries(conn, entry).await
        } else {
            // Read for the first time by this group: its first delivery.
            Some(1)
        };
        let acknowledge = match deliveries {
            Some(count) if count > MAX_RESULT_DELIVERIES => self.give_up(conn, entry, count).await,
            _ => match self.decide(entry).await {
                Verdict::Handled => true,
                Verdict::Malformed(reason) => {
                    self.dead_letter(conn, entry, reason, deliveries.unwrap_or(1))
                        .await
                }
                Verdict::Retry => false,
            },
        };
        if acknowledge {
            let acked: redis::RedisResult<usize> = conn
                .xack(&self.results_stream, &self.group, &[entry.id.as_str()])
                .await;
            if let Err(error) = acked {
                tracing::warn!(message_id = %entry.id, error = %error.category(), "bank sync result not acknowledged");
            }
        }
    }

    /// How many times Redis has delivered the entry. `None` when it cannot
    /// be read: the entry is then handled as usual.
    async fn deliveries(&self, conn: &mut ConnectionManager, entry: &StreamId) -> Option<usize> {
        let reply: redis::RedisResult<StreamPendingCountReply> = conn
            .xpending_count(&self.results_stream, &self.group, &entry.id, &entry.id, 1)
            .await;
        match reply {
            Ok(reply) => reply.ids.first().map(|pending| pending.times_delivered),
            Err(error) => {
                tracing::warn!(message_id = %entry.id, error = %error.category(), "bank sync result delivery count unreadable");
                None
            }
        }
    }

    /// The attempts of a result are spent: it is parked in the dead-letter
    /// stream and the run it belonged to is failed (through the retry
    /// policy) instead of waiting for the watchdog. The result had been
    /// decrypted on earlier deliveries, so it is genuine. `true` when it may
    /// be acknowledged.
    async fn give_up(&self, conn: &mut ConnectionManager, entry: &StreamId, count: usize) -> bool {
        let parked = self
            .dead_letter(conn, entry, "attempts exhausted", count)
            .await;
        if parked && let Some((run_id, attempt)) = run_of(entry) {
            match self
                .engine
                .fail_unprocessed_result(run_id, attempt, Utc::now())
                .await
            {
                Ok(_) => {}
                // The watchdog fails it after the run timeout.
                Err(failure) => {
                    tracing::warn!(%run_id, attempt, code = %failure.code, "bank sync run of a dead-lettered result could not be failed");
                }
            }
        }
        parked
    }

    /// Copies the entry (its fields are the contract's: version, run id,
    /// attempt and the still encrypted payload) to the dead-letter stream with
    /// why and how often it was delivered. The log line carries the run id and
    /// the reason, never the payload. `false` when it could not be parked: it
    /// stays pending and is tried again at the next reclaim.
    async fn dead_letter(
        &self,
        conn: &mut ConnectionManager,
        entry: &StreamId,
        reason: &'static str,
        deliveries: usize,
    ) -> bool {
        let mut fields: Vec<(&str, String)> = ["v", "runId", "attempt", "payload"]
            .into_iter()
            .filter_map(|name| entry.get::<String>(name).map(|value| (name, value)))
            .collect();
        fields.push(("deliveries", deliveries.to_string()));
        fields.push(("originalId", entry.id.clone()));
        fields.push(("reason", reason.to_string()));
        let added: redis::RedisResult<Option<String>> = conn
            .xadd_maxlen(
                &self.dead_stream,
                StreamMaxlen::Approx(DEAD_LETTER_MAXLEN),
                "*",
                &fields,
            )
            .await;
        match added {
            Ok(_) => {
                let run = run_of(entry).map(|(run_id, _)| run_id);
                tracing::warn!(message_id = %entry.id, run_id = ?run, reason, deliveries, "bank sync result moved to the dead-letter stream");
                true
            }
            Err(error) => {
                tracing::warn!(message_id = %entry.id, error = %error.category(), "bank sync result could not be dead-lettered");
                false
            }
        }
    }

    /// What to do with the message. A message that can never be applied
    /// (unknown version, invalid fields, undecryptable) is `Malformed`: it is
    /// not retried. One that could not be applied for a reason that may pass
    /// (the database, a crash, a timeout) is `Retry`: it stays pending and is
    /// reclaimed after the idle time, no more than the delivery cap.
    async fn decide(&self, entry: &StreamId) -> Verdict {
        let field = |name: &str| entry.get::<String>(name);
        if field("v").as_deref() != Some(super::redis_queue::MESSAGE_VERSION) {
            return Verdict::Malformed("unknown version");
        }
        let (Some(run_id), Some(attempt), Some(payload)) = (
            field("runId").and_then(|text| Uuid::parse_str(&text).ok()),
            field("attempt")
                .and_then(|text| text.parse::<i32>().ok())
                .filter(|attempt| *attempt >= 1),
            field("payload"),
        ) else {
            return Verdict::Malformed("invalid fields");
        };
        let Ok(plain) = self
            .cipher
            .decrypt(&payload, &aad(PayloadKind::Result, run_id, attempt))
        else {
            return Verdict::Malformed("cannot be decrypted");
        };
        // A task of its own, bounded: a panic or a stuck query while applying
        // one result must not take the poll (and every result behind it) down.
        let engine = self.engine.clone();
        let applied = tokio::time::timeout(
            self.handling_timeout,
            run_isolated("bank sync result", async move {
                engine
                    .handle_result(run_id, attempt, &plain, Utc::now())
                    .await
            }),
        )
        .await;
        match applied {
            Ok(Some(Ok(disposition))) => {
                tracing::info!(%run_id, attempt, ?disposition, "bank sync result handled");
                Verdict::Handled
            }
            Ok(Some(Err(failure))) => {
                tracing::warn!(%run_id, attempt, code = %failure.code, "bank sync result could not be applied; it stays pending");
                Verdict::Retry
            }
            Ok(None) => {
                tracing::warn!(%run_id, attempt, "bank sync result crashed while being applied; it stays pending");
                Verdict::Retry
            }
            Err(_) => {
                tracing::warn!(%run_id, attempt, "bank sync result took too long to apply; it stays pending");
                Verdict::Retry
            }
        }
    }
}

enum Verdict {
    /// Applied, duplicate or stale: acknowledge.
    Handled,
    /// Can never be applied: park it and acknowledge, without retrying.
    Malformed(&'static str),
    /// Leave it pending for the next reclaim.
    Retry,
}

/// The run and attempt an entry names, when its fields are valid.
fn run_of(entry: &StreamId) -> Option<(Uuid, i32)> {
    let run_id = Uuid::parse_str(&entry.get::<String>("runId")?).ok()?;
    let attempt = entry.get::<String>("attempt")?.parse::<i32>().ok()?;
    (attempt >= 1).then_some((run_id, attempt))
}
