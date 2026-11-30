//! Bank-movement sync automation: the admin settings (schedule, lookback,
//! retries, suspension), the cycle / configuration / run / attempt entities
//! and the pure policy that decides what happens after a failed attempt.

use std::fmt;

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};

use super::backup::{BackupFrequency, BackupSchedule, BackupScheduleInput, format_time};
use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};

pub const MIN_LOOKBACK_DAYS: i32 = 1;
pub const MAX_LOOKBACK_DAYS: i32 = 31;
pub const DEFAULT_LOOKBACK_DAYS: i32 = 3;
pub const MAX_RETRIES: i32 = 5;
pub const DEFAULT_MAX_RETRIES: i32 = 2;
pub const MIN_RETRY_DELAY_MINUTES: i32 = 1;
pub const MAX_RETRY_DELAY_MINUTES: i32 = 1440;
pub const DEFAULT_RETRY_DELAY_MINUTES: i32 = 15;
pub const MAX_SUSPEND_AFTER_FAILURES: i32 = 20;
pub const DEFAULT_SUSPEND_AFTER_FAILURES: i32 = 3;
const DEFAULT_HOUR: u32 = 6;
/// Placeholder shown when the provider sent no detail for a failure.
const NO_DETAIL: &str = "-";
/// A backup retention that always passes `BackupScheduleInput` validation; the
/// schedule parsing is shared with backups and retention is irrelevant here.
const UNUSED_RETENTION: i32 = 1;

fn setting_invalid(field: &'static str) -> Failure {
    Failure::new(ErrorCode::BankSyncSettingsInvalid).with(ErrorParam::Field, field)
}

/// Raw settings as submitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankSyncSettingsInput {
    pub enabled: bool,
    pub frequency: String,
    pub weekday: Option<String>,
    pub day_of_month: Option<i32>,
    pub time: String,
    pub timezone: String,
    pub lookback_days: i32,
    pub max_retries: i32,
    pub retry_delay_minutes: i32,
    pub suspend_after_failures: i32,
}

impl BankSyncSettingsInput {
    pub fn prepare(&self) -> DomainResult<BankSyncSchedule> {
        // Reuses the backup schedule parsing; its errors are reported as a
        // settings error naming the offending field.
        let timing = BackupScheduleInput {
            enabled: self.enabled,
            frequency: self.frequency.clone(),
            weekday: self.weekday.clone(),
            day_of_month: self.day_of_month,
            time: self.time.clone(),
            timezone: self.timezone.clone(),
            retention: UNUSED_RETENTION,
        }
        .prepare()
        .map_err(|failure| match failure.code {
            ErrorCode::BackupFrequencyInvalid => setting_invalid("frequency"),
            ErrorCode::BackupWeekdayInvalid => setting_invalid("weekday"),
            ErrorCode::BackupDayOfMonthInvalid => setting_invalid("day_of_month"),
            ErrorCode::BackupTimeInvalid => setting_invalid("time"),
            ErrorCode::BackupTimezoneInvalid => setting_invalid("timezone"),
            _ => failure,
        })?;
        check_range(
            self.lookback_days,
            MIN_LOOKBACK_DAYS,
            MAX_LOOKBACK_DAYS,
            "lookback_days",
        )?;
        check_range(self.max_retries, 0, MAX_RETRIES, "max_retries")?;
        check_range(
            self.retry_delay_minutes,
            MIN_RETRY_DELAY_MINUTES,
            MAX_RETRY_DELAY_MINUTES,
            "retry_delay_minutes",
        )?;
        check_range(
            self.suspend_after_failures,
            0,
            MAX_SUSPEND_AFTER_FAILURES,
            "suspend_after_failures",
        )?;
        Ok(BankSyncSchedule {
            timing,
            lookback_days: self.lookback_days,
            max_retries: self.max_retries,
            retry_delay_minutes: self.retry_delay_minutes,
            suspend_after_failures: self.suspend_after_failures,
        })
    }
}

fn check_range(value: i32, min: i32, max: i32, field: &'static str) -> DomainResult<()> {
    if (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(setting_invalid(field))
    }
}

/// Validated settings: when cycles run, the period they ask the bank for and
/// the retry / suspension policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BankSyncSchedule {
    /// Enabled flag, frequency, local time and timezone (retention unused).
    timing: BackupSchedule,
    pub lookback_days: i32,
    pub max_retries: i32,
    pub retry_delay_minutes: i32,
    /// Consecutive failed runs that suspend an account; 0 = never.
    pub suspend_after_failures: i32,
}

impl Default for BankSyncSchedule {
    fn default() -> Self {
        Self {
            timing: BackupSchedule {
                enabled: false,
                frequency: BackupFrequency::Daily,
                time: NaiveTime::from_hms_opt(DEFAULT_HOUR, 0, 0).expect("valid default time"),
                timezone: "America/Caracas".parse().expect("valid default timezone"),
                retention: UNUSED_RETENTION,
            },
            lookback_days: DEFAULT_LOOKBACK_DAYS,
            max_retries: DEFAULT_MAX_RETRIES,
            retry_delay_minutes: DEFAULT_RETRY_DELAY_MINUTES,
            suspend_after_failures: DEFAULT_SUSPEND_AFTER_FAILURES,
        }
    }
}

impl BankSyncSchedule {
    /// Rebuilds the schedule from stored values (already validated once).
    pub fn from_parts(
        timing: BackupSchedule,
        lookback_days: i32,
        max_retries: i32,
        retry_delay_minutes: i32,
        suspend_after_failures: i32,
    ) -> Self {
        Self {
            timing: BackupSchedule {
                retention: UNUSED_RETENTION,
                ..timing
            },
            lookback_days,
            max_retries,
            retry_delay_minutes,
            suspend_after_failures,
        }
    }

    pub fn enabled(&self) -> bool {
        self.timing.enabled
    }

    pub fn frequency(&self) -> BackupFrequency {
        self.timing.frequency
    }

    pub fn time(&self) -> NaiveTime {
        self.timing.time
    }

    pub fn time_text(&self) -> String {
        format_time(self.timing.time)
    }

    pub fn timezone(&self) -> chrono_tz::Tz {
        self.timing.timezone
    }

    /// The first scheduled instant strictly after `now`, `None` while disabled.
    pub fn next_run_after(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.timing.next_run_after(now)
    }

    /// The persisted next run after saving `self` over `current` at `now`:
    /// cleared while disabled; kept when only the lookback or retry policy
    /// changed on an enabled schedule (unless there was none); computed from
    /// `now` otherwise.
    pub fn next_run_when_saved(
        &self,
        current: &BankSyncSettings,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        let before = &current.schedule.timing;
        if !self.timing.enabled {
            None
        } else if before.enabled
            && before.frequency == self.timing.frequency
            && before.time == self.timing.time
            && before.timezone == self.timing.timezone
        {
            current
                .next_run_at
                .or_else(|| self.timing.next_run_after(now))
        } else {
            self.timing.next_run_after(now)
        }
    }

    /// The period a run asks the bank for when it starts on `today` (the
    /// schedule's local date): `[today - lookback, today]`.
    pub fn period_ending(&self, today: NaiveDate) -> (NaiveDate, NaiveDate) {
        (today - Duration::days(i64::from(self.lookback_days)), today)
    }

    /// Whether another attempt is allowed after `attempt` (1-based) failed.
    pub fn retries_left(&self, attempt: i32) -> bool {
        attempt <= self.max_retries
    }

    /// Total attempts a run may make.
    pub fn max_attempts(&self) -> i32 {
        self.max_retries + 1
    }
}

/// Settings as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BankSyncSettings {
    pub schedule: BankSyncSchedule,
    pub next_run_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub updated_by: Option<i64>,
}

macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }

            pub fn parse(value: &str) -> Option<Self> {
                match value {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

string_enum!(CycleTrigger {
    Scheduled => "scheduled",
    Manual => "manual",
});

string_enum!(CycleStatus {
    Queued => "queued",
    Running => "running",
    Completed => "completed",
});

string_enum!(RunStatus {
    Queued => "queued",
    Running => "running",
    RetryScheduled => "retry_scheduled",
    Succeeded => "succeeded",
    Failed => "failed",
});

impl RunStatus {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed)
    }
}

string_enum!(AttemptStatus {
    Succeeded => "succeeded",
    Failed => "failed",
});

string_enum!(
    /// Why an account's automation was switched off automatically.
    DisableReason {
        LoginRejected => "login_rejected",
        SuspendedAfterFailures => "suspended_after_failures",
    }
);

string_enum!(
    /// Failure codes of the bank-sync worker (contract C3) plus the ones the
    /// backend raises itself (`WORKER_UNRESPONSIVE`, `IMPORT_INVALID`).
    SyncFailureCode {
        InvalidInput => "INVALID_INPUT",
        UnknownBank => "UNKNOWN_BANK",
        SessionBusy => "SESSION_BUSY",
        CapacityExceeded => "CAPACITY_EXCEEDED",
        LoginRejected => "LOGIN_REJECTED",
        BinanceKeyRejected => "BINANCE_KEY_REJECTED",
        SecurityQuestionUnknown => "SECURITY_QUESTION_UNKNOWN",
        AccountNotFound => "ACCOUNT_NOT_FOUND",
        BankUnavailable => "BANK_UNAVAILABLE",
        ExportFailed => "EXPORT_FAILED",
        Timeout => "TIMEOUT",
        ParseFailed => "PARSE_FAILED",
        WorkerUnresponsive => "WORKER_UNRESPONSIVE",
        ImportInvalid => "IMPORT_INVALID",
    }
);

impl SyncFailureCode {
    /// Transient failures worth another attempt (S7).
    pub fn is_retryable(self) -> bool {
        matches!(
            self,
            Self::BankUnavailable
                | Self::Timeout
                | Self::SessionBusy
                | Self::CapacityExceeded
                | Self::WorkerUnresponsive
        )
    }

    /// The localized message of this failure reason.
    pub fn error_code(self) -> ErrorCode {
        match self {
            Self::InvalidInput => ErrorCode::BankSyncInvalidInput,
            Self::UnknownBank => ErrorCode::BankSyncUnknownBank,
            Self::SessionBusy => ErrorCode::BankSyncSessionBusy,
            Self::CapacityExceeded => ErrorCode::BankSyncCapacityExceeded,
            Self::LoginRejected => ErrorCode::BankSyncLoginRejected,
            Self::BinanceKeyRejected => ErrorCode::BankSyncBinanceRunKeyRejected,
            Self::SecurityQuestionUnknown => ErrorCode::BankSyncSecurityQuestionUnknown,
            Self::AccountNotFound => ErrorCode::BankSyncAccountNotFound,
            Self::BankUnavailable => ErrorCode::BankSyncBankUnavailable,
            Self::ExportFailed => ErrorCode::BankSyncExportFailed,
            Self::Timeout => ErrorCode::BankSyncTimeout,
            Self::ParseFailed => ErrorCode::BankSyncParseFailed,
            Self::WorkerUnresponsive => ErrorCode::BankSyncWorkerUnresponsive,
            Self::ImportInvalid => ErrorCode::BankSyncImportInvalid,
        }
    }

    /// The failure to localize for a stored `error_code` / `error_detail`;
    /// the `detail` placeholder is always filled.
    pub fn describe(self, detail: Option<&str>) -> Failure {
        let detail = detail.map(str::trim).filter(|text| !text.is_empty());
        Failure::new(self.error_code()).with(ErrorParam::Detail, detail.unwrap_or(NO_DETAIL))
    }
}

/// What happens to a run after one of its attempts failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    /// The run stays alive; its next attempt is due at this instant.
    RetryAt(DateTime<Utc>),
    /// The run ends failed. `disable` is the reason the account's automation
    /// must be switched off, if any.
    Failed { disable: Option<DisableReason> },
}

/// Decides the outcome of a failed attempt.
///
/// - `LOGIN_REJECTED` always ends the run and disables the account, never
///   retried, whatever the settings say (S8).
/// - A retryable code is retried at `now + retry_delay` while attempts remain
///   (`attempt` is 1-based; up to `max_retries` retries follow the first).
/// - Otherwise the run ends failed; if it is the `suspend_after_failures`-th
///   consecutive failed run (`consecutive_failures_before` counts the earlier
///   ones) the account is suspended. `suspend_after_failures == 0` never
///   suspends (S7, A2).
pub fn failure_outcome(
    schedule: &BankSyncSchedule,
    attempt: i32,
    code: SyncFailureCode,
    consecutive_failures_before: i32,
    now: DateTime<Utc>,
) -> RunOutcome {
    if matches!(
        code,
        SyncFailureCode::LoginRejected | SyncFailureCode::BinanceKeyRejected
    ) {
        return RunOutcome::Failed {
            disable: Some(DisableReason::LoginRejected),
        };
    }
    if code.is_retryable() && schedule.retries_left(attempt) {
        return RunOutcome::RetryAt(
            now + Duration::minutes(i64::from(schedule.retry_delay_minutes)),
        );
    }
    let suspend = schedule.suspend_after_failures > 0
        && consecutive_failures_before + 1 >= schedule.suspend_after_failures;
    RunOutcome::Failed {
        disable: suspend.then_some(DisableReason::SuspendedAfterFailures),
    }
}

/// A failure for a stored enum value the code does not know.
pub fn corrupt(what: &str) -> Failure {
    Failure::internal(format!("stored bank sync {what} is invalid"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankSyncCycle {
    pub id: i64,
    pub trigger: CycleTrigger,
    pub triggered_by: Option<i64>,
    pub status: CycleStatus,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub runs_total: i32,
    pub runs_succeeded: i32,
    pub runs_failed: i32,
}

/// A bank account's sync configuration without its secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankSyncConfig {
    pub id: i64,
    pub owner_id: i64,
    pub bank_account_id: i64,
    pub provider: String,
    pub account_suffix: String,
    pub enabled: bool,
    pub consecutive_failures: i32,
    pub disabled_reason: Option<DisableReason>,
    pub disabled_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A configuration with its sealed credentials; never leaves the backend.
#[derive(Clone, PartialEq, Eq)]
pub struct StoredBankSyncConfig {
    pub config: BankSyncConfig,
    pub credentials_sealed: Vec<u8>,
}

impl fmt::Debug for StoredBankSyncConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredBankSyncConfig")
            .field("config", &self.config)
            .field("credentials_sealed", &"[redacted]")
            .finish()
    }
}

/// What a sealed configuration is saved from.
#[derive(Clone, PartialEq, Eq)]
pub struct NewBankSyncConfig {
    pub provider: String,
    pub credentials_sealed: Vec<u8>,
    pub account_suffix: String,
    pub enabled: bool,
}

impl fmt::Debug for NewBankSyncConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewBankSyncConfig")
            .field("provider", &self.provider)
            .field("credentials_sealed", &"[redacted]")
            .field("account_suffix", &self.account_suffix)
            .field("enabled", &self.enabled)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankSyncRun {
    pub id: uuid::Uuid,
    pub cycle_id: i64,
    pub config_id: i64,
    pub owner_id: i64,
    pub bank_account_id: i64,
    /// Current attempt, 1-based.
    pub attempt: i32,
    pub status: RunStatus,
    pub attempt_started_at: Option<DateTime<Utc>>,
    pub next_attempt_at: Option<DateTime<Utc>>,
    pub period_from: Option<NaiveDate>,
    pub period_to: Option<NaiveDate>,
    pub rows_total: i32,
    pub rows_inserted: i32,
    pub rows_duplicated: i32,
    pub statement_import_id: Option<i64>,
    pub error_code: Option<String>,
    pub error_detail: Option<String>,
    pub created_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

impl BankSyncRun {
    /// The failure to localize for the latest failed attempt, when known.
    pub fn failure(&self) -> Option<Failure> {
        let code = SyncFailureCode::parse(self.error_code.as_deref()?)?;
        Some(code.describe(self.error_detail.as_deref()))
    }
}

/// One entry of the append-only attempt history, with its run's context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankSyncAttempt {
    pub run_id: uuid::Uuid,
    pub cycle_id: i64,
    pub attempt: i32,
    pub status: AttemptStatus,
    pub error_code: Option<String>,
    pub error_detail: Option<String>,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub period_from: Option<NaiveDate>,
    pub period_to: Option<NaiveDate>,
    /// Counters and import of the run; only meaningful for the succeeded attempt.
    pub rows_total: i32,
    pub rows_inserted: i32,
    pub rows_duplicated: i32,
    pub statement_import_id: Option<i64>,
}

impl BankSyncAttempt {
    pub fn failure(&self) -> Option<Failure> {
        let code = SyncFailureCode::parse(self.error_code.as_deref()?)?;
        Some(code.describe(self.error_detail.as_deref()))
    }
}

/// What a succeeded attempt imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RunImport {
    pub rows_total: i32,
    pub rows_inserted: i32,
    pub rows_duplicated: i32,
    pub statement_import_id: Option<i64>,
    /// First and last booking date of the rows the result carried; it
    /// replaces the run's requested period. `None` (no rows) keeps it.
    pub imported_period: Option<(NaiveDate, NaiveDate)>,
}

/// The note that follows a failure message: which attempt it was and whether
/// a retry is coming. `None` when the failure was final and not a retry case
/// (non-retryable codes, `LOGIN_REJECTED`).
pub fn retry_note(
    schedule: &BankSyncSchedule,
    attempt: i32,
    code: SyncFailureCode,
    outcome: &RunOutcome,
    retry_at_text: impl FnOnce(DateTime<Utc>) -> String,
) -> Option<Failure> {
    let note = match outcome {
        RunOutcome::RetryAt(at) => Failure::new(ErrorCode::BankSyncRetryScheduled)
            .with(ErrorParam::RetryAt, retry_at_text(*at)),
        RunOutcome::Failed { .. } if code.is_retryable() => {
            Failure::new(ErrorCode::BankSyncRetriesExhausted)
        }
        RunOutcome::Failed { .. } => return None,
    };
    Some(
        note.with(ErrorParam::Attempt, attempt)
            .with(ErrorParam::Attempts, schedule.max_attempts()),
    )
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn at(hour: u32, minute: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 27, hour, minute, 0).unwrap()
    }

    fn input() -> BankSyncSettingsInput {
        BankSyncSettingsInput {
            enabled: true,
            frequency: "daily".into(),
            weekday: None,
            day_of_month: None,
            time: "06:30".into(),
            timezone: "America/Caracas".into(),
            lookback_days: 3,
            max_retries: 2,
            retry_delay_minutes: 15,
            suspend_after_failures: 3,
        }
    }

    fn policy(max_retries: i32, delay: i32, suspend: i32) -> BankSyncSchedule {
        BankSyncSchedule {
            max_retries,
            retry_delay_minutes: delay,
            suspend_after_failures: suspend,
            ..input().prepare().unwrap()
        }
    }

    type RangeCase = (&'static str, fn(&mut BankSyncSettingsInput, i32), i32, i32);

    fn field(failure: &Failure) -> Option<&str> {
        assert_eq!(failure.code, ErrorCode::BankSyncSettingsInvalid);
        failure.param(ErrorParam::Field)
    }

    #[test]
    fn valid_input_prepares_and_defaults_match_the_spec() {
        let schedule = input().prepare().unwrap();
        assert!(schedule.enabled());
        assert_eq!(schedule.time_text(), "06:30");
        let defaults = BankSyncSchedule::default();
        assert!(!defaults.enabled());
        assert_eq!(
            (
                defaults.lookback_days,
                defaults.max_retries,
                defaults.retry_delay_minutes,
                defaults.suspend_after_failures
            ),
            (3, 2, 15, 3)
        );
        assert_eq!(defaults.timezone().name(), "America/Caracas");
    }

    #[test]
    fn every_range_is_enforced_at_both_ends() {
        let cases: [RangeCase; 4] = [
            ("lookback_days", |i, v| i.lookback_days = v, 1, 31),
            ("max_retries", |i, v| i.max_retries = v, 0, 5),
            (
                "retry_delay_minutes",
                |i, v| i.retry_delay_minutes = v,
                1,
                1440,
            ),
            (
                "suspend_after_failures",
                |i, v| i.suspend_after_failures = v,
                0,
                20,
            ),
        ];
        for (name, set, min, max) in cases {
            for ok in [min, max] {
                let mut candidate = input();
                set(&mut candidate, ok);
                assert!(candidate.prepare().is_ok(), "{name}={ok}");
            }
            for bad in [min - 1, max + 1] {
                let mut candidate = input();
                set(&mut candidate, bad);
                let failure = candidate.prepare().unwrap_err();
                assert_eq!(field(&failure), Some(name), "{name}={bad}");
            }
        }
    }

    #[test]
    fn schedule_errors_name_the_field() {
        let mut bad = input();
        bad.frequency = "hourly".into();
        assert_eq!(field(&bad.prepare().unwrap_err()), Some("frequency"));
        let mut bad = input();
        bad.frequency = "weekly".into();
        assert_eq!(field(&bad.prepare().unwrap_err()), Some("weekday"));
        let mut bad = input();
        bad.frequency = "monthly".into();
        bad.day_of_month = Some(29);
        assert_eq!(field(&bad.prepare().unwrap_err()), Some("day_of_month"));
        let mut bad = input();
        bad.time = "6:30".into();
        assert_eq!(field(&bad.prepare().unwrap_err()), Some("time"));
        let mut bad = input();
        bad.timezone = "Mars/Base".into();
        assert_eq!(field(&bad.prepare().unwrap_err()), Some("timezone"));
    }

    #[test]
    fn next_run_follows_the_local_time_and_clears_while_disabled() {
        let schedule = input().prepare().unwrap();
        // 06:30 in Caracas (UTC-4) is 10:30 UTC.
        assert_eq!(schedule.next_run_after(at(9, 0)), Some(at(10, 30)));
        assert_eq!(
            schedule.next_run_after(at(10, 30)),
            Some(at(10, 30) + Duration::days(1))
        );
        let mut disabled = input();
        disabled.enabled = false;
        assert_eq!(disabled.prepare().unwrap().next_run_after(at(9, 0)), None);
    }

    #[test]
    fn saving_keeps_the_next_run_when_only_the_policy_changed() {
        let current_schedule = input().prepare().unwrap();
        let current = BankSyncSettings {
            schedule: current_schedule,
            next_run_at: Some(at(10, 30)),
            ..Default::default()
        };
        let mut policy_only = input();
        policy_only.max_retries = 5;
        let saved = policy_only.prepare().unwrap();
        assert_eq!(
            saved.next_run_when_saved(&current, at(8, 0)),
            Some(at(10, 30))
        );

        let mut moved = input();
        moved.time = "07:00".into();
        let moved = moved.prepare().unwrap();
        assert_eq!(
            moved.next_run_when_saved(&current, at(8, 0)),
            Some(at(11, 0))
        );

        let mut off = input();
        off.enabled = false;
        assert_eq!(
            off.prepare()
                .unwrap()
                .next_run_when_saved(&current, at(8, 0)),
            None
        );

        let was_off = BankSyncSettings::default();
        assert_eq!(
            current_schedule.next_run_when_saved(&was_off, at(8, 0)),
            Some(at(10, 30))
        );
    }

    #[test]
    fn the_period_looks_back_from_today() {
        let schedule = input().prepare().unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 11, 27).unwrap();
        assert_eq!(
            schedule.period_ending(today),
            (NaiveDate::from_ymd_opt(2026, 11, 24).unwrap(), today)
        );
    }

    #[test]
    fn failure_codes_round_trip_and_only_transient_ones_retry() {
        let retryable = [
            SyncFailureCode::BankUnavailable,
            SyncFailureCode::Timeout,
            SyncFailureCode::SessionBusy,
            SyncFailureCode::CapacityExceeded,
            SyncFailureCode::WorkerUnresponsive,
        ];
        let others = [
            SyncFailureCode::InvalidInput,
            SyncFailureCode::UnknownBank,
            SyncFailureCode::LoginRejected,
            SyncFailureCode::BinanceKeyRejected,
            SyncFailureCode::SecurityQuestionUnknown,
            SyncFailureCode::AccountNotFound,
            SyncFailureCode::ExportFailed,
            SyncFailureCode::ParseFailed,
            SyncFailureCode::ImportInvalid,
        ];
        for code in retryable.iter().chain(others.iter()) {
            assert_eq!(SyncFailureCode::parse(code.as_str()), Some(*code));
            assert_eq!(code.is_retryable(), retryable.contains(code), "{code}");
        }
        assert_eq!(SyncFailureCode::parse("NOPE"), None);
    }

    #[test]
    fn retryable_failures_retry_after_the_delay_until_retries_run_out() {
        let schedule = policy(2, 15, 3);
        let now = at(10, 0);
        for attempt in [1, 2] {
            assert_eq!(
                failure_outcome(&schedule, attempt, SyncFailureCode::Timeout, 0, now),
                RunOutcome::RetryAt(at(10, 15)),
                "attempt {attempt}"
            );
        }
        // Attempt 3 is the last of 1 + 2 retries.
        assert_eq!(
            failure_outcome(&schedule, 3, SyncFailureCode::Timeout, 0, now),
            RunOutcome::Failed { disable: None }
        );
    }

    #[test]
    fn zero_retries_fail_a_retryable_code_on_the_first_attempt() {
        assert_eq!(
            failure_outcome(
                &policy(0, 15, 0),
                1,
                SyncFailureCode::BankUnavailable,
                0,
                at(10, 0)
            ),
            RunOutcome::Failed { disable: None }
        );
    }

    #[test]
    fn non_retryable_failures_end_the_run_at_once() {
        let schedule = policy(5, 15, 0);
        for code in [
            SyncFailureCode::SecurityQuestionUnknown,
            SyncFailureCode::AccountNotFound,
            SyncFailureCode::ExportFailed,
            SyncFailureCode::ParseFailed,
            SyncFailureCode::InvalidInput,
            SyncFailureCode::UnknownBank,
            SyncFailureCode::ImportInvalid,
        ] {
            assert_eq!(
                failure_outcome(&schedule, 1, code, 0, at(10, 0)),
                RunOutcome::Failed { disable: None },
                "{code}"
            );
        }
    }

    #[test]
    fn login_rejected_always_disables_and_is_never_retried() {
        // Even with retries, no suspension limit and a fresh counter.
        for schedule in [policy(5, 1, 0), policy(0, 1, 1), policy(2, 15, 20)] {
            for attempt in [1, 2] {
                assert_eq!(
                    failure_outcome(
                        &schedule,
                        attempt,
                        SyncFailureCode::LoginRejected,
                        0,
                        at(10, 0)
                    ),
                    RunOutcome::Failed {
                        disable: Some(DisableReason::LoginRejected)
                    }
                );
            }
        }
    }

    #[test]
    fn the_account_is_suspended_on_the_nth_consecutive_failed_run() {
        let schedule = policy(1, 15, 3);
        let failed = |before| {
            failure_outcome(
                &schedule,
                1,
                SyncFailureCode::ExportFailed,
                before,
                at(10, 0),
            )
        };
        assert_eq!(failed(0), RunOutcome::Failed { disable: None });
        assert_eq!(failed(1), RunOutcome::Failed { disable: None });
        assert_eq!(
            failed(2),
            RunOutcome::Failed {
                disable: Some(DisableReason::SuspendedAfterFailures)
            }
        );
        // A counter already past the limit still suspends.
        assert_eq!(
            failed(7),
            RunOutcome::Failed {
                disable: Some(DisableReason::SuspendedAfterFailures)
            }
        );
    }

    #[test]
    fn a_retry_in_progress_does_not_count_toward_suspension() {
        let schedule = policy(2, 15, 1);
        assert!(matches!(
            failure_outcome(&schedule, 1, SyncFailureCode::Timeout, 5, at(10, 0)),
            RunOutcome::RetryAt(_)
        ));
        // Retries exhausted: the run failed, so it counts and suspends.
        assert_eq!(
            failure_outcome(&schedule, 3, SyncFailureCode::Timeout, 0, at(10, 0)),
            RunOutcome::Failed {
                disable: Some(DisableReason::SuspendedAfterFailures)
            }
        );
    }

    #[test]
    fn suspension_limit_zero_never_suspends() {
        let schedule = policy(0, 15, 0);
        assert_eq!(
            failure_outcome(&schedule, 1, SyncFailureCode::ExportFailed, 100, at(10, 0)),
            RunOutcome::Failed { disable: None }
        );
    }

    #[test]
    fn a_failure_always_fills_the_detail_placeholder() {
        let described = SyncFailureCode::SecurityQuestionUnknown.describe(Some(" Color? "));
        assert_eq!(described.code, ErrorCode::BankSyncSecurityQuestionUnknown);
        assert_eq!(described.param(ErrorParam::Detail), Some("Color?"));
        assert_eq!(
            SyncFailureCode::Timeout
                .describe(None)
                .param(ErrorParam::Detail),
            Some("-")
        );
        assert_eq!(
            SyncFailureCode::Timeout
                .describe(Some("  "))
                .param(ErrorParam::Detail),
            Some("-")
        );
    }

    #[test]
    fn the_retry_note_reports_the_attempt_and_the_next_step() {
        let schedule = policy(2, 15, 3);
        let retry = RunOutcome::RetryAt(at(10, 15));
        let note = retry_note(&schedule, 2, SyncFailureCode::Timeout, &retry, |_| {
            "06:15".into()
        })
        .unwrap();
        assert_eq!(note.code, ErrorCode::BankSyncRetryScheduled);
        assert_eq!(note.param(ErrorParam::Attempt), Some("2"));
        assert_eq!(note.param(ErrorParam::Attempts), Some("3"));
        assert_eq!(note.param(ErrorParam::RetryAt), Some("06:15"));

        let exhausted = RunOutcome::Failed { disable: None };
        let note = retry_note(&schedule, 3, SyncFailureCode::Timeout, &exhausted, |_| {
            String::new()
        })
        .unwrap();
        assert_eq!(note.code, ErrorCode::BankSyncRetriesExhausted);
        assert!(
            retry_note(
                &schedule,
                1,
                SyncFailureCode::ExportFailed,
                &exhausted,
                |_| String::new()
            )
            .is_none()
        );
    }
}
