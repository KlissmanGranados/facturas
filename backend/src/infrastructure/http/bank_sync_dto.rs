use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::application::bank_sync::{
    AnswerInput, AttemptView, ConfigInput, ConfigSummary, ConfigView, CycleRunView, ProviderOffer,
    QuestionView, RunView,
};
use crate::domain::backup::{format_time, weekday_name};
use crate::domain::bank_sync::{
    BankSyncAttempt, BankSyncConfig, BankSyncCycle, BankSyncRun, BankSyncSettings,
    BankSyncSettingsInput,
};
use crate::domain::bank_sync_provider::Provider;
use crate::domain::error::Failure;
use crate::domain::invoice::DATE_FORMAT;
use crate::domain::settings::Language;
use crate::infrastructure::i18n::Catalog;

use super::dto::timestamp;

const DEFAULT_LIMIT: i64 = 20;
const MAX_LIMIT: i64 = 100;

#[derive(Deserialize)]
pub struct CyclePath {
    pub id: i64,
}

/// `?limit&offset` of the paginated lists (limit 1..=100, default 20).
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PageQuery {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

impl PageQuery {
    pub fn limit(&self) -> i64 {
        self.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
    }

    pub fn offset(&self) -> i64 {
        self.offset.unwrap_or(0).max(0)
    }
}

#[derive(Serialize)]
pub struct PageDto<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

/// A reason in a 200 payload: the machine-readable code and params (the web
/// client localizes with its own catalog) plus the server-localized text.
#[derive(Serialize)]
pub struct FailureDto {
    pub code: &'static str,
    pub params: BTreeMap<&'static str, String>,
    pub message: String,
}

impl FailureDto {
    pub fn new(failure: &Failure, catalog: &Catalog, language: Language) -> Self {
        Self {
            code: failure.code.as_str(),
            params: failure
                .params
                .iter()
                .map(|(param, value)| (param.as_str(), value.clone()))
                .collect(),
            message: catalog.message(language, failure.code, &failure.params),
        }
    }

    fn of(failure: Option<&Failure>, catalog: &Catalog, language: Language) -> Option<Self> {
        failure.map(|failure| Self::new(failure, catalog, language))
    }
}

// ---- admin ----

/// Body of `PUT /admin/bank-sync/settings`.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct BankSyncSettingsRequest {
    pub enabled: bool,
    /// `daily`, `weekly` or `monthly`.
    pub frequency: String,
    /// `monday`..`sunday`, required when weekly.
    pub weekday: Option<String>,
    /// 1..=28, required when monthly.
    pub day_of_month: Option<i32>,
    /// Local time of day, `HH:MM`.
    pub time: String,
    /// IANA time zone name.
    pub timezone: String,
    /// 1..=31.
    pub lookback_days: i32,
    /// 0..=5.
    pub max_retries: i32,
    /// 1..=1440.
    pub retry_delay_minutes: i32,
    /// 0..=20; 0 never suspends.
    pub suspend_after_failures: i32,
}

impl From<BankSyncSettingsRequest> for BankSyncSettingsInput {
    fn from(request: BankSyncSettingsRequest) -> Self {
        Self {
            enabled: request.enabled,
            frequency: request.frequency,
            weekday: request.weekday,
            day_of_month: request.day_of_month,
            time: request.time,
            timezone: request.timezone,
            lookback_days: request.lookback_days,
            max_retries: request.max_retries,
            retry_delay_minutes: request.retry_delay_minutes,
            suspend_after_failures: request.suspend_after_failures,
        }
    }
}

#[derive(Serialize)]
pub struct BankSyncSettingsDto {
    pub enabled: bool,
    pub frequency: &'static str,
    pub weekday: Option<&'static str>,
    pub day_of_month: Option<u32>,
    pub time: String,
    pub timezone: String,
    pub lookback_days: i32,
    pub max_retries: i32,
    pub retry_delay_minutes: i32,
    pub suspend_after_failures: i32,
    /// Next scheduled cycle; `null` while scheduling is disabled.
    pub next_run_at: Option<String>,
    /// False when the server has no queue or payload key configured.
    pub available: bool,
}

impl BankSyncSettingsDto {
    pub fn new(settings: BankSyncSettings, available: bool) -> Self {
        let schedule = settings.schedule;
        Self {
            enabled: schedule.enabled(),
            frequency: schedule.frequency().name(),
            weekday: schedule.frequency().weekday().map(weekday_name),
            day_of_month: schedule.frequency().day_of_month(),
            time: format_time(schedule.time()),
            timezone: schedule.timezone().name().to_string(),
            lookback_days: schedule.lookback_days,
            max_retries: schedule.max_retries,
            retry_delay_minutes: schedule.retry_delay_minutes,
            suspend_after_failures: schedule.suspend_after_failures,
            next_run_at: settings.next_run_at.map(timestamp),
            available,
        }
    }
}

#[derive(Serialize)]
pub struct BankSyncCycleDto {
    pub id: i64,
    /// `scheduled` or `manual`.
    pub trigger: &'static str,
    pub triggered_by: Option<i64>,
    /// `queued`, `running` or `completed`.
    pub status: &'static str,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub runs_total: i32,
    pub runs_succeeded: i32,
    pub runs_failed: i32,
}

impl From<BankSyncCycle> for BankSyncCycleDto {
    fn from(cycle: BankSyncCycle) -> Self {
        Self {
            id: cycle.id,
            trigger: cycle.trigger.as_str(),
            triggered_by: cycle.triggered_by,
            status: cycle.status.as_str(),
            created_at: timestamp(cycle.created_at),
            started_at: cycle.started_at.map(timestamp),
            finished_at: cycle.finished_at.map(timestamp),
            runs_total: cycle.runs_total,
            runs_succeeded: cycle.runs_succeeded,
            runs_failed: cycle.runs_failed,
        }
    }
}

#[derive(Serialize)]
pub struct CycleRunDto {
    pub id: String,
    pub bank_account_id: i64,
    pub owner_id: i64,
    pub bank_account_alias: Option<String>,
    pub bank_code: Option<String>,
    /// `queued`, `running`, `retry_scheduled`, `succeeded` or `failed`.
    pub status: &'static str,
    pub attempt: i32,
    pub period_from: Option<String>,
    pub period_to: Option<String>,
    pub rows_total: i32,
    pub rows_inserted: i32,
    pub rows_duplicated: i32,
    pub statement_import_id: Option<i64>,
    pub failure: Option<FailureDto>,
    pub created_at: String,
    pub finished_at: Option<String>,
}

impl CycleRunDto {
    fn new(view: CycleRunView, catalog: &Catalog, language: Language) -> Self {
        let run = view.run;
        Self {
            id: run.id.to_string(),
            bank_account_id: run.bank_account_id,
            owner_id: run.owner_id,
            bank_account_alias: view.alias,
            bank_code: view.bank_code,
            status: run.status.as_str(),
            attempt: run.attempt,
            period_from: run
                .period_from
                .map(|date| date.format(DATE_FORMAT).to_string()),
            period_to: run
                .period_to
                .map(|date| date.format(DATE_FORMAT).to_string()),
            rows_total: run.rows_total,
            rows_inserted: run.rows_inserted,
            rows_duplicated: run.rows_duplicated,
            statement_import_id: run.statement_import_id,
            failure: FailureDto::of(view.failure.as_ref(), catalog, language),
            created_at: timestamp(run.created_at),
            finished_at: run.finished_at.map(timestamp),
        }
    }
}

#[derive(Serialize)]
pub struct CycleDetailDto {
    pub cycle: BankSyncCycleDto,
    pub runs: Vec<CycleRunDto>,
}

impl CycleDetailDto {
    pub fn new(
        cycle: BankSyncCycle,
        runs: Vec<CycleRunView>,
        catalog: &Catalog,
        language: Language,
    ) -> Self {
        Self {
            cycle: cycle.into(),
            runs: runs
                .into_iter()
                .map(|view| CycleRunDto::new(view, catalog, language))
                .collect(),
        }
    }
}

// ---- client ----

#[derive(Serialize)]
pub struct ProviderFieldDto {
    pub key: &'static str,
    /// `text`, `secret`, `question_answer_list` or `digits`.
    pub kind: &'static str,
    pub required: bool,
    /// Minimum digits (`digits`) or entries (`question_answer_list`).
    pub min: Option<usize>,
}

#[derive(Serialize)]
pub struct ProviderDto {
    pub id: &'static str,
    pub bank_code: &'static str,
    pub name: &'static str,
    pub fields: Vec<ProviderFieldDto>,
}

impl From<&Provider> for ProviderDto {
    fn from(provider: &Provider) -> Self {
        Self {
            id: provider.id,
            bank_code: provider.bank_code,
            name: provider.name,
            fields: provider
                .fields
                .iter()
                .map(|field| ProviderFieldDto {
                    key: field.key,
                    kind: field.kind.as_str(),
                    required: field.required,
                    min: field.min,
                })
                .collect(),
        }
    }
}

#[derive(Serialize)]
pub struct ProviderOfferDto {
    /// Empty when the bank has no provider.
    pub providers: Vec<ProviderDto>,
    pub default_account_suffix: Option<String>,
}

impl From<ProviderOffer> for ProviderOfferDto {
    fn from(offer: ProviderOffer) -> Self {
        Self {
            providers: offer.providers.into_iter().map(ProviderDto::from).collect(),
            default_account_suffix: offer.default_account_suffix,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct AnswerRequest {
    pub question: String,
    /// Omitted or blank keeps the stored answer of the same question.
    pub answer: Option<String>,
}

fn default_enabled() -> bool {
    true
}

/// Body of `PUT .../sync`. The credential fields also accept the provider
/// descriptor keys (`securityAnswers`, `accountSuffix`).
#[derive(Deserialize)]
#[serde(default)]
pub struct ConfigRequest {
    /// The bank username; for Binance, the API key (`apiKey`). Blank keeps
    /// the stored Binance key.
    #[serde(alias = "apiKey", alias = "api_key")]
    pub username: String,
    /// Omitted or blank keeps the stored password; for Binance, the API
    /// secret (`apiSecret`).
    #[serde(alias = "apiSecret", alias = "api_secret")]
    pub password: Option<String>,
    #[serde(alias = "securityAnswers")]
    pub security_answers: Vec<AnswerRequest>,
    #[serde(alias = "accountSuffix")]
    pub account_suffix: String,
    /// Default true.
    pub enabled: bool,
}

impl Default for ConfigRequest {
    fn default() -> Self {
        Self {
            username: String::new(),
            password: None,
            security_answers: Vec::new(),
            account_suffix: String::new(),
            enabled: default_enabled(),
        }
    }
}

impl From<ConfigRequest> for ConfigInput {
    fn from(request: ConfigRequest) -> Self {
        Self {
            username: request.username,
            password: request.password,
            security_answers: request
                .security_answers
                .into_iter()
                .map(|entry| AnswerInput {
                    question: entry.question,
                    answer: entry.answer,
                })
                .collect(),
            account_suffix: request.account_suffix,
            enabled: request.enabled,
        }
    }
}

#[derive(Serialize)]
pub struct QuestionDto {
    pub question: String,
    pub answer_set: bool,
}

impl From<QuestionView> for QuestionDto {
    fn from(view: QuestionView) -> Self {
        Self {
            question: view.question,
            answer_set: view.answer_set,
        }
    }
}

/// A configuration without its secrets: `password_set` and the questions
/// with `answer_set` say what is stored.
#[derive(Serialize)]
pub struct ConfigDto {
    pub bank_account_id: i64,
    pub provider: String,
    pub account_suffix: String,
    pub enabled: bool,
    /// `login_rejected` or `suspended_after_failures` when the automation
    /// was switched off automatically.
    pub disabled_reason: Option<&'static str>,
    pub disabled_at: Option<String>,
    pub consecutive_failures: i32,
    pub username: String,
    pub password_set: bool,
    /// Binance only: whether the API key is stored (it is never returned).
    pub api_key_set: bool,
    pub security_questions: Vec<QuestionDto>,
    pub updated_at: String,
}

impl From<ConfigView> for ConfigDto {
    fn from(view: ConfigView) -> Self {
        let config = view.config;
        Self {
            bank_account_id: config.bank_account_id,
            provider: config.provider,
            account_suffix: config.account_suffix,
            enabled: config.enabled,
            disabled_reason: config.disabled_reason.map(|reason| reason.as_str()),
            disabled_at: config.disabled_at.map(timestamp),
            consecutive_failures: config.consecutive_failures,
            username: view.username,
            password_set: view.password_set,
            api_key_set: view.api_key_set,
            security_questions: view
                .security_questions
                .into_iter()
                .map(QuestionDto::from)
                .collect(),
            updated_at: timestamp(config.updated_at),
        }
    }
}

#[derive(Serialize)]
pub struct LastRunDto {
    pub id: String,
    pub status: &'static str,
    pub created_at: String,
    pub finished_at: Option<String>,
    pub failure: Option<FailureDto>,
}

impl LastRunDto {
    fn new(run: &BankSyncRun, catalog: &Catalog, language: Language) -> Self {
        Self {
            id: run.id.to_string(),
            status: run.status.as_str(),
            created_at: timestamp(run.created_at),
            finished_at: run.finished_at.map(timestamp),
            failure: FailureDto::of(run.failure().as_ref(), catalog, language),
        }
    }
}

/// One entry of `GET /accounts/{account_id}/bank-sync/configs`.
#[derive(Serialize)]
pub struct ConfigSummaryDto {
    pub bank_account_id: i64,
    pub provider: String,
    pub account_suffix: String,
    pub enabled: bool,
    pub disabled_reason: Option<&'static str>,
    pub disabled_at: Option<String>,
    pub last_run: Option<LastRunDto>,
}

impl ConfigSummaryDto {
    pub fn new(summary: ConfigSummary, catalog: &Catalog, language: Language) -> Self {
        let BankSyncConfig {
            bank_account_id,
            provider,
            account_suffix,
            enabled,
            disabled_reason,
            disabled_at,
            ..
        } = summary.config;
        Self {
            bank_account_id,
            provider,
            account_suffix,
            enabled,
            disabled_reason: disabled_reason.map(|reason| reason.as_str()),
            disabled_at: disabled_at.map(timestamp),
            last_run: summary
                .last_run
                .as_ref()
                .map(|run| LastRunDto::new(run, catalog, language)),
        }
    }
}

#[derive(Serialize)]
pub struct AttemptDto {
    pub attempt: i32,
    /// `succeeded` or `failed`.
    pub status: &'static str,
    pub started_at: String,
    pub finished_at: String,
    pub failure: Option<FailureDto>,
    /// "Attempt n of m: retry at ..." on the latest attempt when it applies.
    pub note: Option<FailureDto>,
}

impl AttemptDto {
    fn new(view: AttemptView, catalog: &Catalog, language: Language) -> Self {
        let BankSyncAttempt {
            attempt,
            status,
            started_at,
            finished_at,
            ..
        } = view.attempt;
        Self {
            attempt,
            status: status.as_str(),
            started_at: timestamp(started_at),
            finished_at: timestamp(finished_at),
            failure: FailureDto::of(view.failure.as_ref(), catalog, language),
            note: FailureDto::of(view.note.as_ref(), catalog, language),
        }
    }
}

#[derive(Serialize)]
pub struct RunDto {
    pub id: String,
    pub cycle_id: i64,
    /// `queued`, `running`, `retry_scheduled`, `succeeded` or `failed`.
    pub status: &'static str,
    /// Current attempt, 1-based.
    pub attempt: i32,
    /// Attempts a run may make with the current settings.
    pub max_attempts: i32,
    pub period_from: Option<String>,
    pub period_to: Option<String>,
    pub rows_total: i32,
    pub rows_inserted: i32,
    pub rows_duplicated: i32,
    pub statement_import_id: Option<i64>,
    pub created_at: String,
    pub finished_at: Option<String>,
    pub next_attempt_at: Option<String>,
    pub failure: Option<FailureDto>,
    pub note: Option<FailureDto>,
    /// Oldest first.
    pub attempts: Vec<AttemptDto>,
}

impl RunDto {
    pub fn new(view: RunView, catalog: &Catalog, language: Language) -> Self {
        let run = view.run;
        Self {
            id: run.id.to_string(),
            cycle_id: run.cycle_id,
            status: run.status.as_str(),
            attempt: run.attempt,
            max_attempts: view.max_attempts,
            period_from: run
                .period_from
                .map(|date| date.format(DATE_FORMAT).to_string()),
            period_to: run
                .period_to
                .map(|date| date.format(DATE_FORMAT).to_string()),
            rows_total: run.rows_total,
            rows_inserted: run.rows_inserted,
            rows_duplicated: run.rows_duplicated,
            statement_import_id: run.statement_import_id,
            created_at: timestamp(run.created_at),
            finished_at: run.finished_at.map(timestamp),
            next_attempt_at: run.next_attempt_at.map(timestamp),
            failure: FailureDto::of(view.failure.as_ref(), catalog, language),
            note: FailureDto::of(view.note.as_ref(), catalog, language),
            attempts: view
                .attempts
                .into_iter()
                .map(|attempt| AttemptDto::new(attempt, catalog, language))
                .collect(),
        }
    }
}
