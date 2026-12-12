use std::collections::HashMap;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::application::ports::{
    BankSyncConfigRepository, BankSyncCycleRepository, BankSyncRunRepository,
    BankSyncSettingsRepository, RunLabel,
};
use crate::domain::backup::{BackupFrequency, BackupSchedule, parse_time, weekday_name};
use crate::domain::bank_sync::{
    AttemptStatus, BankSyncAttempt, BankSyncConfig, BankSyncCycle, BankSyncRun, BankSyncSchedule,
    BankSyncSettings, CycleStatus, CycleTrigger, DisableReason, NewBankSyncConfig, RunImport,
    RunOutcome, RunStatus, StoredBankSyncConfig, SyncFailureCode, corrupt,
};
use crate::domain::error::{DomainResult, ErrorCode, Failure};

use super::errors::failure;

macro_rules! settings_columns {
    () => {
        "enabled, frequency, weekday, day_of_month, run_time, timezone, lookback_days, \
         max_retries, retry_delay_minutes, suspend_after_failures, next_run_at, updated_at, \
         updated_by"
    };
}

macro_rules! cycle_columns {
    () => {
        "id, trigger, triggered_by, status, created_at, started_at, finished_at, runs_total, \
         runs_succeeded, runs_failed"
    };
}

macro_rules! config_columns {
    () => {
        "id, owner_id, bank_account_id, provider, account_suffix, enabled, \
         consecutive_failures, disabled_reason, disabled_at, created_at, updated_at"
    };
}

macro_rules! run_columns {
    () => {
        "id, cycle_id, config_id, owner_id, bank_account_id, attempt, status, \
         attempt_started_at, next_attempt_at, period_from, period_to, rows_total, \
         rows_inserted, rows_duplicated, statement_import_id, error_code, error_detail, \
         created_at, finished_at"
    };
}

pub struct PgBankSyncRepository {
    pool: PgPool,
}

impl PgBankSyncRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_settings(row: &PgRow) -> DomainResult<BankSyncSettings> {
    let frequency: String = row.try_get("frequency").map_err(failure)?;
    let weekday: Option<String> = row.try_get("weekday").map_err(failure)?;
    let day_of_month: Option<i32> = row.try_get("day_of_month").map_err(failure)?;
    let run_time: String = row.try_get("run_time").map_err(failure)?;
    let timezone: String = row.try_get("timezone").map_err(failure)?;
    let timing = BackupSchedule {
        enabled: row.try_get("enabled").map_err(failure)?,
        frequency: BackupFrequency::parse(&frequency, weekday.as_deref(), day_of_month)
            .map_err(|_| corrupt("frequency"))?,
        time: parse_time(&run_time).map_err(|_| corrupt("time"))?,
        timezone: timezone.parse().map_err(|_| corrupt("timezone"))?,
        retention: 1,
    };
    Ok(BankSyncSettings {
        schedule: BankSyncSchedule::from_parts(
            timing,
            row.try_get("lookback_days").map_err(failure)?,
            row.try_get("max_retries").map_err(failure)?,
            row.try_get("retry_delay_minutes").map_err(failure)?,
            row.try_get("suspend_after_failures").map_err(failure)?,
        ),
        next_run_at: row.try_get("next_run_at").map_err(failure)?,
        updated_at: Some(row.try_get("updated_at").map_err(failure)?),
        updated_by: row.try_get("updated_by").map_err(failure)?,
    })
}

fn map_cycle(row: &PgRow) -> DomainResult<BankSyncCycle> {
    let trigger: String = row.try_get("trigger").map_err(failure)?;
    let status: String = row.try_get("status").map_err(failure)?;
    Ok(BankSyncCycle {
        id: row.try_get("id").map_err(failure)?,
        trigger: CycleTrigger::parse(&trigger).ok_or_else(|| corrupt("cycle trigger"))?,
        triggered_by: row.try_get("triggered_by").map_err(failure)?,
        status: CycleStatus::parse(&status).ok_or_else(|| corrupt("cycle status"))?,
        created_at: row.try_get("created_at").map_err(failure)?,
        started_at: row.try_get("started_at").map_err(failure)?,
        finished_at: row.try_get("finished_at").map_err(failure)?,
        runs_total: row.try_get("runs_total").map_err(failure)?,
        runs_succeeded: row.try_get("runs_succeeded").map_err(failure)?,
        runs_failed: row.try_get("runs_failed").map_err(failure)?,
    })
}

fn map_config(row: &PgRow) -> DomainResult<BankSyncConfig> {
    let reason: Option<String> = row.try_get("disabled_reason").map_err(failure)?;
    Ok(BankSyncConfig {
        id: row.try_get("id").map_err(failure)?,
        owner_id: row.try_get("owner_id").map_err(failure)?,
        bank_account_id: row.try_get("bank_account_id").map_err(failure)?,
        provider: row.try_get("provider").map_err(failure)?,
        account_suffix: row.try_get("account_suffix").map_err(failure)?,
        enabled: row.try_get("enabled").map_err(failure)?,
        consecutive_failures: row.try_get("consecutive_failures").map_err(failure)?,
        disabled_reason: reason
            .map(|text| DisableReason::parse(&text).ok_or_else(|| corrupt("disabled reason")))
            .transpose()?,
        disabled_at: row.try_get("disabled_at").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
        updated_at: row.try_get("updated_at").map_err(failure)?,
    })
}

fn map_stored(row: &PgRow) -> DomainResult<StoredBankSyncConfig> {
    Ok(StoredBankSyncConfig {
        config: map_config(row)?,
        credentials_sealed: row.try_get("credentials_sealed").map_err(failure)?,
    })
}

fn map_run(row: &PgRow) -> DomainResult<BankSyncRun> {
    let status: String = row.try_get("status").map_err(failure)?;
    Ok(BankSyncRun {
        id: row.try_get("id").map_err(failure)?,
        cycle_id: row.try_get("cycle_id").map_err(failure)?,
        config_id: row.try_get("config_id").map_err(failure)?,
        owner_id: row.try_get("owner_id").map_err(failure)?,
        bank_account_id: row.try_get("bank_account_id").map_err(failure)?,
        attempt: row.try_get("attempt").map_err(failure)?,
        status: RunStatus::parse(&status).ok_or_else(|| corrupt("run status"))?,
        attempt_started_at: row.try_get("attempt_started_at").map_err(failure)?,
        next_attempt_at: row.try_get("next_attempt_at").map_err(failure)?,
        period_from: row.try_get("period_from").map_err(failure)?,
        period_to: row.try_get("period_to").map_err(failure)?,
        rows_total: row.try_get("rows_total").map_err(failure)?,
        rows_inserted: row.try_get("rows_inserted").map_err(failure)?,
        rows_duplicated: row.try_get("rows_duplicated").map_err(failure)?,
        statement_import_id: row.try_get("statement_import_id").map_err(failure)?,
        error_code: row.try_get("error_code").map_err(failure)?,
        error_detail: row.try_get("error_detail").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
        finished_at: row.try_get("finished_at").map_err(failure)?,
    })
}

fn map_attempt(row: &PgRow) -> DomainResult<BankSyncAttempt> {
    let status: String = row.try_get("status").map_err(failure)?;
    Ok(BankSyncAttempt {
        run_id: row.try_get("run_id").map_err(failure)?,
        cycle_id: row.try_get("cycle_id").map_err(failure)?,
        attempt: row.try_get("attempt").map_err(failure)?,
        status: AttemptStatus::parse(&status).ok_or_else(|| corrupt("attempt status"))?,
        error_code: row.try_get("error_code").map_err(failure)?,
        error_detail: row.try_get("error_detail").map_err(failure)?,
        started_at: row.try_get("started_at").map_err(failure)?,
        finished_at: row.try_get("finished_at").map_err(failure)?,
        period_from: row.try_get("period_from").map_err(failure)?,
        period_to: row.try_get("period_to").map_err(failure)?,
        rows_total: row.try_get("rows_total").map_err(failure)?,
        rows_inserted: row.try_get("rows_inserted").map_err(failure)?,
        rows_duplicated: row.try_get("rows_duplicated").map_err(failure)?,
        statement_import_id: row.try_get("statement_import_id").map_err(failure)?,
    })
}

const ATTEMPT_SELECT: &str = "SELECT a.run_id, r.cycle_id, a.attempt, a.status, a.error_code, \
     a.error_detail, a.started_at, a.finished_at, r.period_from, r.period_to, \
     CASE WHEN a.status = 'succeeded' THEN r.rows_total ELSE 0 END AS rows_total, \
     CASE WHEN a.status = 'succeeded' THEN r.rows_inserted ELSE 0 END AS rows_inserted, \
     CASE WHEN a.status = 'succeeded' THEN r.rows_duplicated ELSE 0 END AS rows_duplicated, \
     CASE WHEN a.status = 'succeeded' THEN r.statement_import_id END AS statement_import_id \
     FROM bank_sync_run_attempts a JOIN bank_sync_runs r ON r.id = a.run_id";

#[async_trait]
impl BankSyncSettingsRepository for PgBankSyncRepository {
    async fn settings(&self) -> DomainResult<BankSyncSettings> {
        let row = sqlx::query(concat!(
            "SELECT ",
            settings_columns!(),
            " FROM bank_sync_settings"
        ))
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_settings(&row)
    }

    async fn update_settings(
        &self,
        schedule: &BankSyncSchedule,
        updated_by: i64,
        now: DateTime<Utc>,
    ) -> DomainResult<BankSyncSettings> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        let row = sqlx::query(concat!(
            "SELECT ",
            settings_columns!(),
            " FROM bank_sync_settings FOR UPDATE"
        ))
        .fetch_one(&mut *tx)
        .await
        .map_err(failure)?;
        let current = map_settings(&row)?;
        let next_run_at = schedule.next_run_when_saved(&current, now);
        let frequency = schedule.frequency();
        let row = sqlx::query(concat!(
            "UPDATE bank_sync_settings SET enabled = $1, frequency = $2, weekday = $3, \
             day_of_month = $4, run_time = $5, timezone = $6, lookback_days = $7, \
             max_retries = $8, retry_delay_minutes = $9, suspend_after_failures = $10, \
             next_run_at = $11, updated_at = $12, updated_by = $13 RETURNING ",
            settings_columns!()
        ))
        .bind(schedule.enabled())
        .bind(frequency.name())
        .bind(frequency.weekday().map(weekday_name))
        .bind(
            frequency
                .day_of_month()
                .and_then(|day| i32::try_from(day).ok()),
        )
        .bind(schedule.time_text())
        .bind(schedule.timezone().name())
        .bind(schedule.lookback_days)
        .bind(schedule.max_retries)
        .bind(schedule.retry_delay_minutes)
        .bind(schedule.suspend_after_failures)
        .bind(next_run_at)
        .bind(now)
        .bind(updated_by)
        .fetch_one(&mut *tx)
        .await
        .map_err(failure)?;
        let settings = map_settings(&row)?;
        tx.commit().await.map_err(failure)?;
        Ok(settings)
    }
}

async fn runs_of_cycle(conn: &mut PgConnection, cycle_id: i64) -> DomainResult<Vec<BankSyncRun>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        run_columns!(),
        " FROM bank_sync_runs WHERE cycle_id = $1 ORDER BY created_at, id"
    ))
    .bind(cycle_id)
    .fetch_all(conn)
    .await
    .map_err(failure)?;
    rows.iter().map(map_run).collect()
}

#[async_trait]
impl BankSyncCycleRepository for PgBankSyncRepository {
    async fn create_cycle(
        &self,
        trigger: CycleTrigger,
        triggered_by: Option<i64>,
        now: DateTime<Utc>,
    ) -> DomainResult<BankSyncCycle> {
        // The partial unique index turns a second active cycle into a
        // unique violation, mapped to `bank_sync.already_running`.
        let row = sqlx::query(concat!(
            "INSERT INTO bank_sync_cycles (trigger, triggered_by, status, created_at) \
             VALUES ($1, $2, 'queued', $3) RETURNING ",
            cycle_columns!()
        ))
        .bind(trigger.as_str())
        .bind(triggered_by)
        .bind(now)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_cycle(&row)
    }

    async fn claim_scheduled_cycle(
        &self,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<BankSyncCycle>> {
        // The due condition is in the locking statement itself: a row that is
        // not due is filtered out before it is locked, so an idle poll (the
        // common case, every 30 s) takes no row lock and writes nothing, and
        // never waits for a settings save. A due row is locked with SKIP
        // LOCKED: when another backend (or a save) holds it, this poll
        // claims nothing and the next one tries again, instead of queueing
        // behind that lock. The condition is re-evaluated on the locked
        // (latest) version of the row, so a save that commits first wins.
        let mut tx = self.pool.begin().await.map_err(failure)?;
        let row = sqlx::query(concat!(
            "SELECT ",
            settings_columns!(),
            " FROM bank_sync_settings WHERE enabled AND next_run_at <= $1 \
             FOR UPDATE SKIP LOCKED"
        ))
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failure)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let settings = map_settings(&row)?;
        // An active cycle makes the insert a no-op; the whole claim is then
        // rolled back and the run stays due.
        let inserted = sqlx::query(concat!(
            "INSERT INTO bank_sync_cycles (trigger, status, created_at) \
             VALUES ('scheduled', 'queued', $1) ON CONFLICT DO NOTHING RETURNING ",
            cycle_columns!()
        ))
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failure)?;
        let Some(inserted) = inserted else {
            return Ok(None);
        };
        sqlx::query("UPDATE bank_sync_settings SET next_run_at = $1")
            .bind(settings.schedule.next_run_after(now))
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        tx.commit().await.map_err(failure)?;
        map_cycle(&inserted).map(Some)
    }

    async fn claim_queued_cycle(&self, now: DateTime<Utc>) -> DomainResult<Option<BankSyncCycle>> {
        let row = sqlx::query(concat!(
            "UPDATE bank_sync_cycles SET status = 'running', started_at = $1 \
             WHERE id = (SELECT id FROM bank_sync_cycles WHERE status = 'queued' \
             ORDER BY id FOR UPDATE SKIP LOCKED LIMIT 1) RETURNING ",
            cycle_columns!()
        ))
        .bind(now)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_cycle).transpose()
    }

    async fn start_cycle_runs(
        &self,
        cycle_id: i64,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<(BankSyncCycle, Vec<BankSyncRun>)>> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        let locked = sqlx::query(
            "SELECT id FROM bank_sync_cycles WHERE id = $1 AND status = 'running' FOR UPDATE",
        )
        .bind(cycle_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failure)?;
        if locked.is_none() {
            return Ok(None);
        }
        sqlx::query(
            "INSERT INTO bank_sync_runs (cycle_id, config_id, owner_id, bank_account_id, created_at) \
             SELECT $1, id, owner_id, bank_account_id, $2 FROM bank_sync_configs \
             WHERE enabled ON CONFLICT (cycle_id, config_id) DO NOTHING",
        )
        .bind(cycle_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(failure)?;
        let row = sqlx::query(concat!(
            "UPDATE bank_sync_cycles c SET runs_total = \
             (SELECT count(*)::int FROM bank_sync_runs WHERE cycle_id = c.id), \
             status = CASE WHEN EXISTS (SELECT 1 FROM bank_sync_runs WHERE cycle_id = c.id) \
                 THEN 'running' ELSE 'completed' END, \
             finished_at = CASE WHEN EXISTS (SELECT 1 FROM bank_sync_runs WHERE cycle_id = c.id) \
                 THEN NULL ELSE $2 END \
             WHERE c.id = $1 RETURNING ",
            cycle_columns!()
        ))
        .bind(cycle_id)
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(failure)?;
        let cycle = map_cycle(&row)?;
        let runs = runs_of_cycle(&mut tx, cycle_id).await?;
        tx.commit().await.map_err(failure)?;
        Ok(Some((cycle, runs)))
    }

    async fn complete_cycle_if_finished(
        &self,
        cycle_id: i64,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<BankSyncCycle>> {
        let row = sqlx::query(concat!(
            "UPDATE bank_sync_cycles c SET status = 'completed', finished_at = $2, \
             runs_succeeded = (SELECT count(*)::int FROM bank_sync_runs \
                 WHERE cycle_id = c.id AND status = 'succeeded'), \
             runs_failed = (SELECT count(*)::int FROM bank_sync_runs \
                 WHERE cycle_id = c.id AND status = 'failed') \
             WHERE c.id = $1 AND c.status = 'running' AND c.runs_total > 0 \
             AND NOT EXISTS (SELECT 1 FROM bank_sync_runs r WHERE r.cycle_id = c.id \
                 AND r.status NOT IN ('succeeded', 'failed')) RETURNING ",
            cycle_columns!()
        ))
        .bind(cycle_id)
        .bind(now)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_cycle).transpose()
    }

    async fn find_cycle(&self, id: i64) -> DomainResult<Option<BankSyncCycle>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            cycle_columns!(),
            " FROM bank_sync_cycles WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_cycle).transpose()
    }

    async fn active_cycle(&self) -> DomainResult<Option<BankSyncCycle>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            cycle_columns!(),
            " FROM bank_sync_cycles WHERE status IN ('queued', 'running')"
        ))
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_cycle).transpose()
    }

    async fn running_cycles(&self) -> DomainResult<Vec<BankSyncCycle>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            cycle_columns!(),
            " FROM bank_sync_cycles WHERE status = 'running' ORDER BY id"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_cycle).collect()
    }

    async fn list_cycles(
        &self,
        limit: i64,
        offset: i64,
    ) -> DomainResult<(Vec<BankSyncCycle>, i64)> {
        let total: i64 = sqlx::query_scalar("SELECT count(*) FROM bank_sync_cycles")
            .fetch_one(&self.pool)
            .await
            .map_err(failure)?;
        let rows = sqlx::query(concat!(
            "SELECT ",
            cycle_columns!(),
            " FROM bank_sync_cycles ORDER BY created_at DESC, id DESC LIMIT $1 OFFSET $2"
        ))
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        Ok((
            rows.iter().map(map_cycle).collect::<DomainResult<_>>()?,
            total,
        ))
    }
}

#[async_trait]
impl BankSyncConfigRepository for PgBankSyncRepository {
    async fn upsert_config(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        config: &NewBankSyncConfig,
        now: DateTime<Utc>,
    ) -> DomainResult<BankSyncConfig> {
        // The WHERE keeps another owner from taking over an existing row; a
        // foreign account fails the composite foreign key on insert.
        let row = sqlx::query(concat!(
            "INSERT INTO bank_sync_configs (owner_id, bank_account_id, provider, \
             credentials_sealed, account_suffix, enabled, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $7) \
             ON CONFLICT (bank_account_id) DO UPDATE SET \
             provider = EXCLUDED.provider, credentials_sealed = EXCLUDED.credentials_sealed, \
             account_suffix = EXCLUDED.account_suffix, enabled = EXCLUDED.enabled, \
             consecutive_failures = CASE WHEN EXCLUDED.enabled THEN 0 \
                 ELSE bank_sync_configs.consecutive_failures END, \
             disabled_reason = CASE WHEN EXCLUDED.enabled THEN NULL \
                 ELSE bank_sync_configs.disabled_reason END, \
             disabled_at = CASE WHEN EXCLUDED.enabled THEN NULL \
                 ELSE bank_sync_configs.disabled_at END, \
             updated_at = EXCLUDED.updated_at \
             WHERE bank_sync_configs.owner_id = EXCLUDED.owner_id RETURNING ",
            config_columns!()
        ))
        .bind(owner_id)
        .bind(bank_account_id)
        .bind(&config.provider)
        .bind(&config.credentials_sealed)
        .bind(&config.account_suffix)
        .bind(config.enabled)
        .bind(now)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        let row = row.ok_or_else(|| Failure::new(ErrorCode::BankAccountNotFound))?;
        map_config(&row)
    }

    async fn find_config(
        &self,
        owner_id: i64,
        bank_account_id: i64,
    ) -> DomainResult<Option<BankSyncConfig>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            config_columns!(),
            " FROM bank_sync_configs WHERE owner_id = $1 AND bank_account_id = $2"
        ))
        .bind(owner_id)
        .bind(bank_account_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_config).transpose()
    }

    async fn find_stored_config(
        &self,
        owner_id: i64,
        bank_account_id: i64,
    ) -> DomainResult<Option<StoredBankSyncConfig>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            config_columns!(),
            ", credentials_sealed FROM bank_sync_configs \
             WHERE owner_id = $1 AND bank_account_id = $2"
        ))
        .bind(owner_id)
        .bind(bank_account_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_stored).transpose()
    }

    async fn find_stored_config_by_id(
        &self,
        config_id: i64,
    ) -> DomainResult<Option<StoredBankSyncConfig>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            config_columns!(),
            ", credentials_sealed FROM bank_sync_configs WHERE id = $1"
        ))
        .bind(config_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_stored).transpose()
    }

    async fn list_configs(&self, owner_id: i64) -> DomainResult<Vec<BankSyncConfig>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            config_columns!(),
            " FROM bank_sync_configs WHERE owner_id = $1 ORDER BY bank_account_id"
        ))
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_config).collect()
    }

    async fn list_enabled_configs(&self) -> DomainResult<Vec<BankSyncConfig>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            config_columns!(),
            " FROM bank_sync_configs WHERE enabled ORDER BY id"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_config).collect()
    }

    async fn set_config_enabled(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        enabled: bool,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<BankSyncConfig>> {
        let row = sqlx::query(concat!(
            "UPDATE bank_sync_configs SET enabled = $3, \
             consecutive_failures = CASE WHEN $3 THEN 0 ELSE consecutive_failures END, \
             disabled_reason = CASE WHEN $3 THEN NULL ELSE disabled_reason END, \
             disabled_at = CASE WHEN $3 THEN NULL ELSE disabled_at END, \
             updated_at = $4 WHERE owner_id = $1 AND bank_account_id = $2 RETURNING ",
            config_columns!()
        ))
        .bind(owner_id)
        .bind(bank_account_id)
        .bind(enabled)
        .bind(now)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_config).transpose()
    }

    async fn disable_config(
        &self,
        config_id: i64,
        reason: DisableReason,
        now: DateTime<Utc>,
    ) -> DomainResult<bool> {
        let updated = sqlx::query(
            "UPDATE bank_sync_configs SET enabled = FALSE, disabled_reason = $2, \
             disabled_at = $3, updated_at = $3 WHERE id = $1",
        )
        .bind(config_id)
        .bind(reason.as_str())
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn reset_failures(&self, config_id: i64, now: DateTime<Utc>) -> DomainResult<bool> {
        let updated = sqlx::query(
            "UPDATE bank_sync_configs SET consecutive_failures = 0, updated_at = $2 WHERE id = $1",
        )
        .bind(config_id)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(updated.rows_affected() > 0)
    }
}

/// The guard of C5: the run is applied only while this attempt is running.
async fn finish_attempt(
    tx: &mut PgConnection,
    run_id: Uuid,
    attempt: i32,
    now: DateTime<Utc>,
    status: AttemptStatus,
    code: Option<&str>,
    detail: Option<&str>,
) -> DomainResult<()> {
    sqlx::query(
        "INSERT INTO bank_sync_run_attempts (run_id, attempt, status, error_code, error_detail, \
         started_at, finished_at) \
         SELECT id, attempt, $3, $4, $5, COALESCE(attempt_started_at, $6), $6 \
         FROM bank_sync_runs WHERE id = $1 AND attempt = $2",
    )
    .bind(run_id)
    .bind(attempt)
    .bind(status.as_str())
    .bind(code)
    .bind(detail)
    .bind(now)
    .execute(tx)
    .await
    .map_err(failure)?;
    Ok(())
}

#[async_trait]
impl BankSyncRunRepository for PgBankSyncRepository {
    async fn begin_attempt(
        &self,
        run_id: Uuid,
        now: DateTime<Utc>,
        period_from: NaiveDate,
        period_to: NaiveDate,
    ) -> DomainResult<Option<BankSyncRun>> {
        let row = sqlx::query(concat!(
            "UPDATE bank_sync_runs SET status = 'running', \
             attempt = CASE WHEN status = 'retry_scheduled' THEN attempt + 1 ELSE attempt END, \
             attempt_started_at = $2, next_attempt_at = NULL, period_from = $3, period_to = $4 \
             WHERE id = $1 AND status IN ('queued', 'retry_scheduled') RETURNING ",
            run_columns!()
        ))
        .bind(run_id)
        .bind(now)
        .bind(period_from)
        .bind(period_to)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_run).transpose()
    }

    async fn apply_success(
        &self,
        run_id: Uuid,
        attempt: i32,
        now: DateTime<Utc>,
        import: &RunImport,
    ) -> DomainResult<bool> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        let updated = sqlx::query_scalar::<_, i64>(
            "UPDATE bank_sync_runs SET status = 'succeeded', rows_total = $3, rows_inserted = $4, \
             rows_duplicated = $5, statement_import_id = $6, error_code = NULL, \
             error_detail = NULL, next_attempt_at = NULL, finished_at = $7, \
             period_from = COALESCE($8, period_from), period_to = COALESCE($9, period_to) \
             WHERE id = $1 AND attempt = $2 AND status = 'running' RETURNING config_id",
        )
        .bind(run_id)
        .bind(attempt)
        .bind(import.rows_total)
        .bind(import.rows_inserted)
        .bind(import.rows_duplicated)
        .bind(import.statement_import_id)
        .bind(now)
        .bind(import.imported_period.map(|(from, _)| from))
        .bind(import.imported_period.map(|(_, to)| to))
        .fetch_optional(&mut *tx)
        .await
        .map_err(failure)?;
        let Some(config_id) = updated else {
            return Ok(false);
        };
        finish_attempt(
            &mut tx,
            run_id,
            attempt,
            now,
            AttemptStatus::Succeeded,
            None,
            None,
        )
        .await?;
        sqlx::query(
            "UPDATE bank_sync_configs SET consecutive_failures = 0, updated_at = $2 WHERE id = $1",
        )
        .bind(config_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(failure)?;
        tx.commit().await.map_err(failure)?;
        Ok(true)
    }

    async fn apply_failure(
        &self,
        run_id: Uuid,
        attempt: i32,
        now: DateTime<Utc>,
        code: SyncFailureCode,
        detail: Option<&str>,
        outcome: &RunOutcome,
    ) -> DomainResult<bool> {
        let (status, next_attempt_at, finished_at) = match outcome {
            RunOutcome::RetryAt(at) => (RunStatus::RetryScheduled, Some(*at), None),
            RunOutcome::Failed { .. } => (RunStatus::Failed, None, Some(now)),
        };
        let mut tx = self.pool.begin().await.map_err(failure)?;
        let updated = sqlx::query_scalar::<_, i64>(
            "UPDATE bank_sync_runs SET status = $3, next_attempt_at = $4, finished_at = $5, \
             error_code = $6, error_detail = $7 \
             WHERE id = $1 AND attempt = $2 AND status = 'running' RETURNING config_id",
        )
        .bind(run_id)
        .bind(attempt)
        .bind(status.as_str())
        .bind(next_attempt_at)
        .bind(finished_at)
        .bind(code.as_str())
        .bind(detail)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failure)?;
        let Some(config_id) = updated else {
            return Ok(false);
        };
        finish_attempt(
            &mut tx,
            run_id,
            attempt,
            now,
            AttemptStatus::Failed,
            Some(code.as_str()),
            detail,
        )
        .await?;
        if let RunOutcome::Failed { disable } = outcome {
            sqlx::query(
                "UPDATE bank_sync_configs SET consecutive_failures = consecutive_failures + 1, \
                 enabled = CASE WHEN $2::text IS NOT NULL THEN FALSE ELSE enabled END, \
                 disabled_reason = COALESCE($2, disabled_reason), \
                 disabled_at = CASE WHEN $2::text IS NOT NULL THEN $3 ELSE disabled_at END, \
                 updated_at = $3 WHERE id = $1",
            )
            .bind(config_id)
            .bind(disable.map(DisableReason::as_str))
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        }
        tx.commit().await.map_err(failure)?;
        Ok(true)
    }

    async fn list_due_retries(
        &self,
        now: DateTime<Utc>,
        limit: i64,
    ) -> DomainResult<Vec<BankSyncRun>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            run_columns!(),
            " FROM bank_sync_runs WHERE status = 'retry_scheduled' AND next_attempt_at <= $1 \
             ORDER BY next_attempt_at, id LIMIT $2"
        ))
        .bind(now)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_run).collect()
    }

    async fn list_stale_running(
        &self,
        started_before: DateTime<Utc>,
    ) -> DomainResult<Vec<BankSyncRun>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            run_columns!(),
            " FROM bank_sync_runs WHERE status = 'running' AND attempt_started_at < $1 \
             ORDER BY attempt_started_at, id"
        ))
        .bind(started_before)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_run).collect()
    }

    async fn find_run(&self, run_id: Uuid) -> DomainResult<Option<BankSyncRun>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            run_columns!(),
            " FROM bank_sync_runs WHERE id = $1"
        ))
        .bind(run_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_run).transpose()
    }

    async fn list_runs_for_cycle(&self, cycle_id: i64) -> DomainResult<Vec<BankSyncRun>> {
        let mut conn = self.pool.acquire().await.map_err(failure)?;
        runs_of_cycle(&mut conn, cycle_id).await
    }

    async fn list_run_labels_for_cycle(&self, cycle_id: i64) -> DomainResult<Vec<RunLabel>> {
        let rows = sqlx::query(
            "SELECT r.id, a.alias, a.bank_code FROM bank_sync_runs r \
             JOIN bank_accounts a ON a.id = r.bank_account_id AND a.owner_id = r.owner_id \
             WHERE r.cycle_id = $1",
        )
        .bind(cycle_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter()
            .map(|row| {
                Ok(RunLabel {
                    run_id: row.try_get("id").map_err(failure)?,
                    alias: row.try_get("alias").map_err(failure)?,
                    bank_code: row.try_get("bank_code").map_err(failure)?,
                })
            })
            .collect()
    }

    async fn list_runs_for_account(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        limit: i64,
        offset: i64,
    ) -> DomainResult<(Vec<BankSyncRun>, i64)> {
        let total: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM bank_sync_runs WHERE owner_id = $1 AND bank_account_id = $2",
        )
        .bind(owner_id)
        .bind(bank_account_id)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        let rows = sqlx::query(concat!(
            "SELECT ",
            run_columns!(),
            " FROM bank_sync_runs WHERE owner_id = $1 AND bank_account_id = $2 \
             ORDER BY created_at DESC, id LIMIT $3 OFFSET $4"
        ))
        .bind(owner_id)
        .bind(bank_account_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        Ok((
            rows.iter().map(map_run).collect::<DomainResult<_>>()?,
            total,
        ))
    }

    async fn list_attempts_for_account(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        limit: i64,
        offset: i64,
    ) -> DomainResult<(Vec<BankSyncAttempt>, i64)> {
        let total: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM bank_sync_run_attempts a JOIN bank_sync_runs r ON r.id = a.run_id \
             WHERE r.owner_id = $1 AND r.bank_account_id = $2",
        )
        .bind(owner_id)
        .bind(bank_account_id)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{ATTEMPT_SELECT} WHERE r.owner_id = $1 AND r.bank_account_id = $2 \
             ORDER BY a.finished_at DESC, a.run_id, a.attempt DESC LIMIT $3 OFFSET $4"
        )))
        .bind(owner_id)
        .bind(bank_account_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        Ok((
            rows.iter().map(map_attempt).collect::<DomainResult<_>>()?,
            total,
        ))
    }

    async fn list_run_attempts(&self, run_id: Uuid) -> DomainResult<Vec<BankSyncAttempt>> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{ATTEMPT_SELECT} WHERE a.run_id = $1 ORDER BY a.attempt"
        )))
        .bind(run_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_attempt).collect()
    }

    async fn list_attempts_for_runs(
        &self,
        owner_id: i64,
        run_ids: &[Uuid],
    ) -> DomainResult<HashMap<Uuid, Vec<BankSyncAttempt>>> {
        let mut grouped: HashMap<Uuid, Vec<BankSyncAttempt>> = HashMap::new();
        if run_ids.is_empty() {
            return Ok(grouped);
        }
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{ATTEMPT_SELECT} WHERE r.owner_id = $1 AND a.run_id = ANY($2) \
             ORDER BY a.run_id, a.attempt"
        )))
        .bind(owner_id)
        .bind(run_ids)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        for row in &rows {
            let attempt = map_attempt(row)?;
            grouped.entry(attempt.run_id).or_default().push(attempt);
        }
        Ok(grouped)
    }
}
