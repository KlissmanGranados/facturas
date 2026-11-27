//! The background side of the bank-sync automation: the dispatcher that
//! turns due cycles and retries into queue jobs, the handler that applies
//! the results the worker sends back, and the watchdog that fails runs the
//! worker never answered.

use std::sync::Arc;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::Deserialize;

use crate::domain::bank_sync::{
    BankSyncRun, RunImport, RunOutcome, RunStatus, SyncFailureCode, failure_outcome,
};
use crate::domain::bank_sync_provider::{SyncCredentials, provider_by_id};
use crate::domain::error::{DomainResult, ErrorCategory, ErrorParam};
use crate::domain::statement::{ParsedRow, StatementFormat};

use super::ports::{
    BankSyncConfigRepository, BankSyncCycleRepository, BankSyncJobPublisher, BankSyncRunRepository,
    BankSyncSettingsRepository, SecretSealer,
};
use super::statement_imports::StatementImportService;

/// Most retries started in one dispatcher tick.
const RETRY_BATCH: i64 = 100;
/// Longest failure detail stored.
const MAX_DETAIL_CHARS: usize = 500;
/// Default time a run may stay running before the watchdog fails it.
pub const DEFAULT_RUN_TIMEOUT_MINUTES: i64 = 10;

/// What applying a result did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultDisposition {
    /// The result moved the run.
    Applied,
    /// The run was not waiting for it (a duplicate or stale delivery).
    Ignored,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
enum ResultPayload {
    Succeeded(SuccessPayload),
    Failed { error: ErrorPayload },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SuccessPayload {
    format: String,
    file_name: String,
    raw_text: String,
    movements: Vec<MovementPayload>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MovementPayload {
    booked_on: String,
    reference: String,
    description: String,
    amount_cents: i64,
    #[serde(default)]
    balance_cents: Option<i64>,
    raw_line: String,
}

#[derive(Deserialize)]
struct ErrorPayload {
    code: String,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    detail: Option<String>,
}

pub struct BankSyncEngine {
    settings: Arc<dyn BankSyncSettingsRepository>,
    cycles: Arc<dyn BankSyncCycleRepository>,
    configs: Arc<dyn BankSyncConfigRepository>,
    runs: Arc<dyn BankSyncRunRepository>,
    publisher: Arc<dyn BankSyncJobPublisher>,
    secrets: Arc<dyn SecretSealer>,
    imports: Arc<StatementImportService>,
    run_timeout: Duration,
}

impl BankSyncEngine {
    pub fn new(
        settings: Arc<dyn BankSyncSettingsRepository>,
        cycles: Arc<dyn BankSyncCycleRepository>,
        configs: Arc<dyn BankSyncConfigRepository>,
        runs: Arc<dyn BankSyncRunRepository>,
        publisher: Arc<dyn BankSyncJobPublisher>,
        secrets: Arc<dyn SecretSealer>,
        imports: Arc<StatementImportService>,
    ) -> Self {
        Self {
            settings,
            cycles,
            configs,
            runs,
            publisher,
            secrets,
            imports,
            run_timeout: Duration::minutes(DEFAULT_RUN_TIMEOUT_MINUTES),
        }
    }

    /// How long a run may stay running before the watchdog fails it.
    pub fn with_run_timeout(mut self, minutes: i64) -> Self {
        self.run_timeout = Duration::minutes(minutes.max(1));
        self
    }

    /// One dispatcher tick: starts the retries that are due, turns a due
    /// schedule into a queued cycle, expands queued cycles into runs and
    /// publishes one job per attempt started. Returns how many jobs were
    /// published. A publish that fails leaves its run running for the
    /// watchdog: the same (run, attempt) is never published twice.
    pub async fn dispatch_once(&self, now: DateTime<Utc>) -> DomainResult<usize> {
        let mut published = 0;
        for run in self.runs.list_due_retries(now, RETRY_BATCH).await? {
            published += self.start_logged(&run, now).await;
        }
        self.cycles.claim_scheduled_cycle(now).await?;
        while let Some(cycle) = self.cycles.claim_queued_cycle(now).await? {
            tracing::info!(cycle_id = cycle.id, "bank sync cycle started");
            self.cycles.start_cycle_runs(cycle.id, now).await?;
        }
        for cycle in self.cycles.running_cycles().await? {
            let mut runs = self.runs.list_runs_for_cycle(cycle.id).await?;
            if runs.is_empty()
                && let Some((_, created)) = self.cycles.start_cycle_runs(cycle.id, now).await?
            {
                runs = created;
            }
            for run in runs.iter().filter(|run| run.status == RunStatus::Queued) {
                published += self.start_logged(run, now).await;
            }
            self.complete_cycle(cycle.id, now).await;
        }
        Ok(published)
    }

    /// Fails the runs that have been running for longer than the timeout
    /// (the worker never answered), through the normal retry policy.
    pub async fn watchdog_once(&self, now: DateTime<Utc>) -> DomainResult<usize> {
        let stale = self.runs.list_stale_running(now - self.run_timeout).await?;
        let mut failed = 0;
        for run in stale {
            let detail = format!("no result after {} minutes", self.run_timeout.num_minutes());
            match self
                .record_failure(
                    &run,
                    SyncFailureCode::WorkerUnresponsive,
                    Some(&detail),
                    now,
                )
                .await
            {
                Ok(true) => {
                    failed += 1;
                    tracing::warn!(run_id = %run.id, attempt = run.attempt, "bank sync run timed out");
                }
                Ok(false) => {}
                Err(failure) => {
                    tracing::warn!(run_id = %run.id, code = %failure.code, "bank sync watchdog failed on a run");
                }
            }
        }
        Ok(failed)
    }

    /// Applies one decrypted result. An error means the database work did
    /// not commit: the message must not be acknowledged.
    pub async fn handle_result(
        &self,
        run_id: uuid::Uuid,
        attempt: i32,
        plaintext: &[u8],
        now: DateTime<Utc>,
    ) -> DomainResult<ResultDisposition> {
        let Some(run) = self.runs.find_run(run_id).await? else {
            tracing::warn!(%run_id, attempt, "bank sync result for an unknown run dropped");
            return Ok(ResultDisposition::Ignored);
        };
        if run.status != RunStatus::Running || run.attempt != attempt {
            return Ok(ResultDisposition::Ignored);
        }
        let payload = match serde_json::from_slice::<ResultPayload>(plaintext) {
            Ok(payload) => payload,
            Err(_) => {
                return self
                    .fail_with(
                        &run,
                        SyncFailureCode::ExportFailed,
                        Some("the sync service returned an unreadable result"),
                        now,
                    )
                    .await;
            }
        };
        match payload {
            ResultPayload::Failed { error } => {
                let code =
                    SyncFailureCode::parse(&error.code).unwrap_or(SyncFailureCode::ExportFailed);
                let detail = error
                    .detail
                    .filter(|text| !text.trim().is_empty())
                    .or(error.message);
                self.fail_with(&run, code, detail.as_deref(), now).await
            }
            ResultPayload::Succeeded(success) => self.apply_succeeded(&run, success, now).await,
        }
    }

    async fn apply_succeeded(
        &self,
        run: &BankSyncRun,
        success: SuccessPayload,
        now: DateTime<Utc>,
    ) -> DomainResult<ResultDisposition> {
        let Some(format) = StatementFormat::from_code(&success.format) else {
            let detail = format!("unsupported file format {}", success.format);
            return self
                .fail_with(run, SyncFailureCode::ImportInvalid, Some(&detail), now)
                .await;
        };
        let rows = match parse_rows(&success) {
            Ok(rows) => rows,
            Err(detail) => {
                return self
                    .fail_with(run, SyncFailureCode::ImportInvalid, Some(&detail), now)
                    .await;
            }
        };
        let imported_period = rows
            .iter()
            .map(|row| row.booked_on)
            .min()
            .zip(rows.iter().map(|row| row.booked_on).max());
        let outcome = match self
            .imports
            .import_parsed(
                run.owner_id,
                run.bank_account_id,
                &success.file_name,
                &success.raw_text,
                format,
                rows,
            )
            .await
        {
            Ok(outcome) => outcome,
            Err(failure) if failure.category() == ErrorCategory::Validation => {
                let detail = failure.param(ErrorParam::Line).map_or_else(
                    || failure.code.as_str().to_string(),
                    |line| format!("line {line}"),
                );
                return self
                    .fail_with(run, SyncFailureCode::ImportInvalid, Some(&detail), now)
                    .await;
            }
            Err(failure) => return Err(failure),
        };
        let import = RunImport {
            rows_total: outcome.rows_total,
            rows_inserted: outcome.rows_inserted,
            rows_duplicated: outcome.rows_duplicated,
            statement_import_id: outcome.import_id,
            imported_period,
        };
        let applied = self
            .runs
            .apply_success(run.id, run.attempt, now, &import)
            .await?;
        self.complete_cycle(run.cycle_id, now).await;
        Ok(if applied {
            ResultDisposition::Applied
        } else {
            ResultDisposition::Ignored
        })
    }

    async fn fail_with(
        &self,
        run: &BankSyncRun,
        code: SyncFailureCode,
        detail: Option<&str>,
        now: DateTime<Utc>,
    ) -> DomainResult<ResultDisposition> {
        let applied = self.record_failure(run, code, detail, now).await?;
        Ok(if applied {
            ResultDisposition::Applied
        } else {
            ResultDisposition::Ignored
        })
    }

    /// Applies a failed attempt through the retry / suspension policy.
    async fn record_failure(
        &self,
        run: &BankSyncRun,
        code: SyncFailureCode,
        detail: Option<&str>,
        now: DateTime<Utc>,
    ) -> DomainResult<bool> {
        let schedule = self.settings.settings().await?.schedule;
        let consecutive = self
            .configs
            .find_stored_config_by_id(run.config_id)
            .await?
            .map_or(0, |stored| stored.config.consecutive_failures);
        let outcome = failure_outcome(&schedule, run.attempt, code, consecutive, now);
        let detail = detail.map(clip);
        let applied = self
            .runs
            .apply_failure(run.id, run.attempt, now, code, detail.as_deref(), &outcome)
            .await?;
        self.complete_cycle(run.cycle_id, now).await;
        Ok(applied)
    }

    async fn start_logged(&self, run: &BankSyncRun, now: DateTime<Utc>) -> usize {
        match self.start_attempt(run, now).await {
            Ok(true) => 1,
            Ok(false) => 0,
            Err(failure) => {
                tracing::warn!(run_id = %run.id, code = %failure.code, "bank sync attempt could not be started");
                0
            }
        }
    }

    /// Marks the attempt running and publishes its job.
    async fn start_attempt(&self, run: &BankSyncRun, now: DateTime<Utc>) -> DomainResult<bool> {
        let schedule = self.settings.settings().await?.schedule;
        let today = now.with_timezone(&schedule.timezone()).date_naive();
        let (from, to) = schedule.period_ending(today);
        let Some(run) = self.runs.begin_attempt(run.id, now, from, to).await? else {
            return Ok(false);
        };
        let job = match self.build_job(&run, from, to).await {
            Ok(job) => job,
            Err(detail) => {
                let outcome = RunOutcome::Failed { disable: None };
                self.runs
                    .apply_failure(
                        run.id,
                        run.attempt,
                        now,
                        SyncFailureCode::InvalidInput,
                        Some(detail),
                        &outcome,
                    )
                    .await?;
                self.complete_cycle(run.cycle_id, now).await;
                return Ok(false);
            }
        };
        match self.publisher.publish(run.id, run.attempt, &job).await {
            Ok(()) => {
                tracing::info!(run_id = %run.id, attempt = run.attempt, "bank sync job published");
                Ok(true)
            }
            Err(failure) => {
                // Left running: the watchdog fails it and the retry policy
                // schedules the next attempt, so a (run, attempt) is never
                // published twice.
                tracing::warn!(run_id = %run.id, attempt = run.attempt, code = %failure.code, "bank sync job could not be published");
                Ok(false)
            }
        }
    }

    /// The plaintext C3 job; an `Err` is a fixed, secret-free reason.
    async fn build_job(
        &self,
        run: &BankSyncRun,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<u8>, &'static str> {
        let stored = self
            .configs
            .find_stored_config_by_id(run.config_id)
            .await
            .ok()
            .flatten()
            .filter(|stored| stored.config.enabled)
            .ok_or("the automation was turned off or removed")?;
        let provider =
            provider_by_id(&stored.config.provider).ok_or("the provider is not supported")?;
        let plain = self
            .secrets
            .open(&stored.credentials_sealed)
            .map_err(|_| "the stored credentials cannot be read")?;
        let credentials = SyncCredentials::from_json(&plain)
            .map_err(|_| "the stored credentials cannot be read")?;
        let mut job = serde_json::json!({
            "bank": provider.id,
            "credentials": credentials,
            "accountSuffix": stored.config.account_suffix,
            "from": from.format("%Y-%m-%d").to_string(),
            "to": to.format("%Y-%m-%d").to_string(),
        });
        // Only an optimization for the worker: without it, it reads everything.
        match self
            .imports
            .latest_reference(run.owner_id, run.bank_account_id)
            .await
        {
            Ok(Some(reference)) => job["lastReference"] = serde_json::Value::String(reference),
            Ok(None) => {}
            Err(failure) => {
                tracing::warn!(run_id = %run.id, code = %failure.code, "last stored reference unavailable");
            }
        }
        serde_json::to_vec(&job).map_err(|_| "the job cannot be encoded")
    }

    async fn complete_cycle(&self, cycle_id: i64, now: DateTime<Utc>) {
        match self.cycles.complete_cycle_if_finished(cycle_id, now).await {
            Ok(Some(cycle)) => tracing::info!(
                cycle_id,
                succeeded = cycle.runs_succeeded,
                failed = cycle.runs_failed,
                "bank sync cycle completed"
            ),
            Ok(None) => {}
            Err(failure) => {
                tracing::warn!(cycle_id, code = %failure.code, "bank sync cycle completion failed");
            }
        }
    }
}

fn clip(text: &str) -> String {
    text.trim().chars().take(MAX_DETAIL_CHARS).collect()
}

/// Maps the worker's movements to parsed rows. `line_no` is the line of
/// `rawText` the row's `rawLine` is found on (searching forward), so a
/// validation failure names a real line; the movement number otherwise.
fn parse_rows(success: &SuccessPayload) -> Result<Vec<ParsedRow>, String> {
    let lines: Vec<&str> = success.raw_text.lines().collect();
    let mut cursor = 0;
    let mut rows = Vec::with_capacity(success.movements.len());
    for (index, movement) in success.movements.iter().enumerate() {
        let booked_on = NaiveDate::parse_from_str(&movement.booked_on, "%Y-%m-%d")
            .map_err(|_| format!("movement {} has an invalid date", index + 1))?;
        let wanted = movement.raw_line.trim();
        let found = lines
            .iter()
            .skip(cursor)
            .position(|line| line.trim() == wanted)
            .map(|offset| cursor + offset);
        let line_no = match found {
            Some(position) => {
                cursor = position + 1;
                position + 1
            }
            None => index + 1,
        };
        rows.push(ParsedRow {
            line_no,
            booked_on,
            reference: movement.reference.clone(),
            description: movement.description.clone(),
            amount_cents: movement.amount_cents,
            balance_cents: movement.balance_cents,
            bank_tx_code: None,
            raw_line: movement.raw_line.clone(),
        });
    }
    Ok(rows)
}
