//! Bank-sync management: the admin settings and manual trigger, and the
//! per-bank-account configuration (write-only secrets) and run history.

use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::domain::bank::BankAccount;
use crate::domain::bank_sync::{
    BankSyncAttempt, BankSyncConfig, BankSyncCycle, BankSyncRun, BankSyncSchedule,
    BankSyncSettings, BankSyncSettingsInput, CycleTrigger, NewBankSyncConfig, RunOutcome,
    RunStatus, SyncFailureCode, retry_note,
};
use crate::domain::bank_sync_provider::{
    FIELD_API_KEY, FIELD_API_SECRET, FIELD_PASSWORD, FIELD_SECURITY_ANSWERS, Provider,
    SecurityAnswer, SyncCredentials, default_account_suffix, provider_by_id,
    provider_for_bank_code,
};
use crate::domain::binance::{BinanceError, BinanceKey, USDT_CURRENCY};
use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::user::User;

use super::access::AccessService;
use super::ports::{
    BankAccountRepository, BankSyncConfigRepository, BankSyncCycleRepository, BankSyncJobPublisher,
    BankSyncRunRepository, BankSyncSettingsRepository, BankSyncWake, BinanceAccountClient, Clock,
    SecretSealer,
};

/// Admin side: settings, manual trigger and cycle history.
pub struct BankSyncAdminService {
    settings: Arc<dyn BankSyncSettingsRepository>,
    cycles: Arc<dyn BankSyncCycleRepository>,
    runs: Arc<dyn BankSyncRunRepository>,
    publisher: Arc<dyn BankSyncJobPublisher>,
    wake: Arc<dyn BankSyncWake>,
}

impl BankSyncAdminService {
    pub fn new(
        settings: Arc<dyn BankSyncSettingsRepository>,
        cycles: Arc<dyn BankSyncCycleRepository>,
        runs: Arc<dyn BankSyncRunRepository>,
        publisher: Arc<dyn BankSyncJobPublisher>,
        wake: Arc<dyn BankSyncWake>,
    ) -> Self {
        Self {
            settings,
            cycles,
            runs,
            publisher,
            wake,
        }
    }

    /// Whether the queue and payload key are configured.
    pub fn available(&self) -> bool {
        self.publisher.available()
    }

    pub async fn get_settings(&self, actor: &User) -> DomainResult<BankSyncSettings> {
        actor.require_admin()?;
        self.settings.settings().await
    }

    /// Validates and stores the settings; the next run is recomputed like
    /// the backups' (see `BankSyncSchedule::next_run_when_saved`).
    pub async fn update_settings(
        &self,
        actor: &User,
        input: &BankSyncSettingsInput,
        now: DateTime<Utc>,
    ) -> DomainResult<BankSyncSettings> {
        actor.require_admin()?;
        let schedule = input.prepare()?;
        self.settings
            .update_settings(&schedule, actor.id, now)
            .await
    }

    /// Queues a manual cycle and wakes the dispatcher. Allowed while the
    /// schedule is disabled; `bank_sync.already_running` while one is
    /// queued or running.
    pub async fn trigger_manual(
        &self,
        actor: &User,
        now: DateTime<Utc>,
    ) -> DomainResult<BankSyncCycle> {
        actor.require_admin()?;
        if !self.publisher.available() {
            return Err(ErrorCode::BankSyncUnavailable.into());
        }
        let cycle = self
            .cycles
            .create_cycle(CycleTrigger::Manual, Some(actor.id), now)
            .await?;
        self.wake.wake();
        Ok(cycle)
    }

    /// The queued or running cycle, if any.
    pub async fn active_cycle(&self, actor: &User) -> DomainResult<Option<BankSyncCycle>> {
        actor.require_admin()?;
        self.cycles.active_cycle().await
    }

    /// Newest first, with the total count.
    pub async fn list_cycles(
        &self,
        actor: &User,
        limit: i64,
        offset: i64,
    ) -> DomainResult<(Vec<BankSyncCycle>, i64)> {
        actor.require_admin()?;
        self.cycles.list_cycles(limit, offset).await
    }

    pub async fn cycle_runs(
        &self,
        actor: &User,
        cycle_id: i64,
    ) -> DomainResult<(BankSyncCycle, Vec<CycleRunView>)> {
        actor.require_admin()?;
        let cycle = self
            .cycles
            .find_cycle(cycle_id)
            .await?
            .ok_or(Failure::new(ErrorCode::BankSyncCycleNotFound))?;
        let labels = self.runs.list_run_labels_for_cycle(cycle_id).await?;
        let views = self
            .runs
            .list_runs_for_cycle(cycle_id)
            .await?
            .into_iter()
            .map(|run| {
                let label = labels.iter().find(|label| label.run_id == run.id);
                CycleRunView {
                    alias: label.map(|label| label.alias.clone()),
                    bank_code: label.map(|label| label.bank_code.clone()),
                    failure: run.failure(),
                    run,
                }
            })
            .collect();
        Ok((cycle, views))
    }
}

/// A run of a cycle as the admin sees it: no credentials, only the bank
/// account it belongs to and the reason it failed.
#[derive(Debug, Clone, PartialEq)]
pub struct CycleRunView {
    pub run: BankSyncRun,
    pub alias: Option<String>,
    pub bank_code: Option<String>,
    pub failure: Option<Failure>,
}

/// A configuration in the list of a billing account, with its latest run.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigSummary {
    pub config: BankSyncConfig,
    pub last_run: Option<BankSyncRun>,
}

/// The catalog entries available for a bank account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderOffer {
    pub providers: Vec<&'static Provider>,
    /// Last digits of the account's mask, to prefill `accountSuffix`.
    pub default_account_suffix: Option<String>,
}

/// A configuration as the client sees it: no secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigView {
    pub config: BankSyncConfig,
    /// Empty for Binance: its API key is write-only (`api_key_set`).
    pub username: String,
    /// The password, or the API secret of a Binance configuration.
    pub password_set: bool,
    pub api_key_set: bool,
    pub security_questions: Vec<QuestionView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionView {
    pub question: String,
    pub answer_set: bool,
}

/// A security answer as submitted; `answer` omitted keeps the stored one
/// of the same question.
#[derive(Clone, PartialEq, Eq)]
pub struct AnswerInput {
    pub question: String,
    pub answer: Option<String>,
}

impl std::fmt::Debug for AnswerInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnswerInput")
            .field("question", &self.question)
            .field("answer", &self.answer.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}

/// A configuration as submitted; omitted secrets keep the stored values.
#[derive(Clone, PartialEq, Eq)]
pub struct ConfigInput {
    pub username: String,
    pub password: Option<String>,
    pub security_answers: Vec<AnswerInput>,
    pub account_suffix: String,
    pub enabled: bool,
}

impl std::fmt::Debug for ConfigInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfigInput")
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "[redacted]"))
            .field("security_answers", &self.security_answers)
            .field("account_suffix", &self.account_suffix)
            .field("enabled", &self.enabled)
            .finish()
    }
}

/// One attempt of a run with its localizable reason.
#[derive(Debug, Clone, PartialEq)]
pub struct AttemptView {
    pub attempt: BankSyncAttempt,
    /// The reason it failed (code message with the detail filled).
    pub failure: Option<Failure>,
    /// "Attempt n of m: retry at ..." / "no retries left" when it applies.
    pub note: Option<Failure>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunView {
    pub run: BankSyncRun,
    /// Attempts a run may make with the current settings.
    pub max_attempts: i32,
    pub failure: Option<Failure>,
    pub note: Option<Failure>,
    /// Oldest first.
    pub attempts: Vec<AttemptView>,
}

/// Client side: configuration and history of one bank account.
pub struct BankSyncService {
    access: Arc<AccessService>,
    accounts: Arc<dyn BankAccountRepository>,
    settings: Arc<dyn BankSyncSettingsRepository>,
    configs: Arc<dyn BankSyncConfigRepository>,
    runs: Arc<dyn BankSyncRunRepository>,
    secrets: Arc<dyn SecretSealer>,
    publisher: Arc<dyn BankSyncJobPublisher>,
    clock: Arc<dyn Clock>,
    binance: Option<Arc<dyn BinanceAccountClient>>,
}

impl BankSyncService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        access: Arc<AccessService>,
        accounts: Arc<dyn BankAccountRepository>,
        settings: Arc<dyn BankSyncSettingsRepository>,
        configs: Arc<dyn BankSyncConfigRepository>,
        runs: Arc<dyn BankSyncRunRepository>,
        secrets: Arc<dyn SecretSealer>,
        publisher: Arc<dyn BankSyncJobPublisher>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            access,
            accounts,
            settings,
            configs,
            runs,
            secrets,
            publisher,
            clock,
            binance: None,
        }
    }

    /// The client that checks a Binance key is read-only when it is saved.
    pub fn with_binance(mut self, binance: Arc<dyn BinanceAccountClient>) -> Self {
        self.binance = Some(binance);
        self
    }

    /// The providers of the account's bank (none when it has none).
    pub async fn providers(
        &self,
        actor: &User,
        owner_id: i64,
        bank_account_id: i64,
    ) -> DomainResult<ProviderOffer> {
        self.access.require_read(actor, owner_id).await?;
        let account = self.bank_account(owner_id, bank_account_id).await?;
        Ok(ProviderOffer {
            providers: provider_for_bank_code(&account.bank_code)
                .into_iter()
                .collect(),
            default_account_suffix: default_account_suffix(&account.account_mask),
        })
    }

    /// The configurations of the billing account's bank accounts, with the
    /// latest run of each (for the badges of the banks list).
    pub async fn list_configs(
        &self,
        actor: &User,
        owner_id: i64,
    ) -> DomainResult<Vec<ConfigSummary>> {
        self.access.require_read(actor, owner_id).await?;
        let configs = self.configs.list_configs(owner_id).await?;
        let mut summaries = Vec::with_capacity(configs.len());
        for config in configs {
            let (runs, _) = self
                .runs
                .list_runs_for_account(owner_id, config.bank_account_id, 1, 0)
                .await?;
            summaries.push(ConfigSummary {
                config,
                last_run: runs.into_iter().next(),
            });
        }
        Ok(summaries)
    }

    pub async fn get_config(
        &self,
        actor: &User,
        owner_id: i64,
        bank_account_id: i64,
    ) -> DomainResult<Option<ConfigView>> {
        self.access.require_read(actor, owner_id).await?;
        self.bank_account(owner_id, bank_account_id).await?;
        let Some(stored) = self
            .configs
            .find_stored_config(owner_id, bank_account_id)
            .await?
        else {
            return Ok(None);
        };
        let credentials = self.open(&stored.credentials_sealed)?;
        let binance = provider_by_id(&stored.config.provider).is_some_and(Provider::is_binance);
        Ok(Some(ConfigView {
            config: stored.config,
            api_key_set: binance && !credentials.username.is_empty(),
            username: if binance {
                String::new()
            } else {
                credentials.username
            },
            password_set: !credentials.password.is_empty(),
            security_questions: credentials
                .security_answers
                .into_iter()
                .map(|entry| QuestionView {
                    question: entry.question,
                    answer_set: !entry.answer.is_empty(),
                })
                .collect(),
        }))
    }

    /// Creates or replaces the configuration. Omitted secrets keep the
    /// stored ones; the merged credentials are validated and sealed again.
    pub async fn save_config(
        &self,
        actor: &User,
        owner_id: i64,
        bank_account_id: i64,
        input: ConfigInput,
    ) -> DomainResult<ConfigView> {
        self.access.require_write(actor, owner_id).await?;
        self.require_available()?;
        let account = self.bank_account(owner_id, bank_account_id).await?;
        let provider = provider_for_bank_code(&account.bank_code)
            .ok_or(Failure::new(ErrorCode::BankSyncProviderUnsupported))?;
        if !self.secrets.available() {
            return Err(ErrorCode::BankSyncSecretKeyMissing.into());
        }
        let stored = self
            .configs
            .find_stored_config(owner_id, bank_account_id)
            .await?
            .filter(|stored| provider_by_id(&stored.config.provider) == Some(provider));
        let previous = match &stored {
            Some(stored) => Some(self.open(&stored.credentials_sealed)?),
            None => None,
        };
        let binance = provider.is_binance();
        let validated = if binance {
            if account.currency_code != USDT_CURRENCY {
                return Err(Failure::new(ErrorCode::BankSyncFieldInvalid)
                    .with(ErrorParam::Field, "currency"));
            }
            let merged = merge_api_key(&input, previous.as_ref())?;
            let validated = provider.validate_api_key(&merged)?;
            self.require_read_only(&validated.credentials).await?;
            validated
        } else {
            let merged = merge_credentials(&input, previous.as_ref())?;
            provider.validate(&merged, &input.account_suffix)?
        };
        let sealed = self.secrets.seal(&validated.credentials.to_json()?)?;
        let config = self
            .configs
            .upsert_config(
                owner_id,
                bank_account_id,
                &NewBankSyncConfig {
                    provider: validated.provider.to_string(),
                    credentials_sealed: sealed,
                    account_suffix: validated.account_suffix,
                    enabled: input.enabled,
                },
                self.clock.now(),
            )
            .await?;
        Ok(ConfigView {
            config,
            api_key_set: binance,
            username: if binance {
                String::new()
            } else {
                validated.credentials.username
            },
            password_set: true,
            security_questions: validated
                .credentials
                .security_answers
                .into_iter()
                .map(|entry| QuestionView {
                    question: entry.question,
                    answer_set: true,
                })
                .collect(),
        })
    }

    /// Switches the automation on or off. Enabling clears the disabled
    /// reason and the failure counter.
    pub async fn set_enabled(
        &self,
        actor: &User,
        owner_id: i64,
        bank_account_id: i64,
        enabled: bool,
    ) -> DomainResult<BankSyncConfig> {
        self.access.require_write(actor, owner_id).await?;
        self.require_available()?;
        self.bank_account(owner_id, bank_account_id).await?;
        self.configs
            .set_config_enabled(owner_id, bank_account_id, enabled, self.clock.now())
            .await?
            .ok_or(Failure::new(ErrorCode::BankSyncConfigNotFound))
    }

    /// The account's runs, newest first, each with its attempts and the
    /// localizable reason of its failures.
    pub async fn list_runs(
        &self,
        actor: &User,
        owner_id: i64,
        bank_account_id: i64,
        limit: i64,
        offset: i64,
    ) -> DomainResult<(Vec<RunView>, i64)> {
        self.access.require_read(actor, owner_id).await?;
        self.bank_account(owner_id, bank_account_id).await?;
        let schedule = self.settings.settings().await?.schedule;
        let (runs, total) = self
            .runs
            .list_runs_for_account(owner_id, bank_account_id, limit, offset)
            .await?;
        // One query for the attempts of every listed run.
        let run_ids = runs.iter().map(|run| run.id).collect::<Vec<_>>();
        let mut attempts = self.runs.list_attempts_for_runs(owner_id, &run_ids).await?;
        let views = runs
            .into_iter()
            .map(|run| {
                let own = attempts.remove(&run.id).unwrap_or_default();
                run_view(&schedule, run, own)
            })
            .collect();
        Ok((views, total))
    }

    /// Refuses a Binance key that can do anything but read, or that cannot be
    /// checked: nothing is stored then.
    async fn require_read_only(&self, credentials: &SyncCredentials) -> DomainResult<()> {
        let key = BinanceKey {
            api_key: credentials.username.clone(),
            api_secret: credentials.password.clone(),
        };
        let client = self.binance.as_ref().ok_or_else(|| {
            Failure::new(ErrorCode::BankSyncBinanceUnavailable)
                .with(ErrorParam::Detail, "not configured")
        })?;
        let restrictions = client
            .api_restrictions(&key)
            .await
            .map_err(binance_failure)?;
        let violations = restrictions.violations();
        if violations.is_empty() {
            Ok(())
        } else {
            Err(Failure::new(ErrorCode::BankSyncBinanceKeyNotReadOnly)
                .with(ErrorParam::Detail, violations.join(", ")))
        }
    }

    fn require_available(&self) -> DomainResult<()> {
        if self.publisher.available() {
            Ok(())
        } else {
            Err(ErrorCode::BankSyncUnavailable.into())
        }
    }

    fn open(&self, sealed: &[u8]) -> DomainResult<SyncCredentials> {
        if !self.secrets.available() {
            return Err(ErrorCode::BankSyncSecretKeyMissing.into());
        }
        SyncCredentials::from_json(&self.secrets.open(sealed)?)
    }

    async fn bank_account(&self, owner_id: i64, id: i64) -> DomainResult<BankAccount> {
        self.accounts
            .find(owner_id, id)
            .await?
            .ok_or(Failure::new(ErrorCode::BankAccountNotFound))
    }
}

/// The typed failure of a Binance call made while saving a configuration.
fn binance_failure(error: BinanceError) -> Failure {
    match error {
        BinanceError::KeyInvalid => Failure::new(ErrorCode::BankSyncBinanceKeyInvalid),
        BinanceError::Unavailable(detail) => {
            Failure::new(ErrorCode::BankSyncBinanceUnavailable).with(ErrorParam::Detail, detail)
        }
        BinanceError::Malformed(_) => Failure::new(ErrorCode::BankSyncBinanceUnavailable)
            .with(ErrorParam::Detail, "unexpected response"),
    }
}

/// A Binance key pair from the input (`username` is the API key, `password`
/// the secret), filling omitted ones from the stored credentials.
fn merge_api_key(
    input: &ConfigInput,
    previous: Option<&SyncCredentials>,
) -> DomainResult<SyncCredentials> {
    let pick = |given: Option<&str>, stored: Option<&str>, field: &str| {
        given
            .filter(|value| !value.trim().is_empty())
            .or(stored.filter(|value| !value.is_empty()))
            .map(|value| value.trim().to_string())
            .ok_or_else(|| {
                Failure::new(ErrorCode::BankSyncFieldRequired).with(ErrorParam::Field, field)
            })
    };
    Ok(SyncCredentials {
        username: pick(
            Some(&input.username),
            previous.map(|stored| stored.username.as_str()),
            FIELD_API_KEY,
        )?,
        password: pick(
            input.password.as_deref(),
            previous.map(|stored| stored.password.as_str()),
            FIELD_API_SECRET,
        )?,
        security_answers: Vec::new(),
    })
}

fn blank(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(|text| text.trim().is_empty())
}

/// Credentials from the input, filling omitted secrets from the stored
/// ones (the password; an answer of the same question).
fn merge_credentials(
    input: &ConfigInput,
    previous: Option<&SyncCredentials>,
) -> DomainResult<SyncCredentials> {
    let password = match (&input.password, previous) {
        (Some(password), _) if !password.trim().is_empty() => password.clone(),
        (_, Some(previous)) => previous.password.clone(),
        _ => String::new(),
    };
    let mut security_answers = Vec::with_capacity(input.security_answers.len());
    for (index, entry) in input.security_answers.iter().enumerate() {
        let answer = if blank(&entry.answer) {
            previous
                .and_then(|previous| {
                    previous
                        .security_answers
                        .iter()
                        .find(|stored| stored.question.trim() == entry.question.trim())
                })
                .map(|stored| stored.answer.clone())
                .ok_or_else(|| {
                    Failure::new(ErrorCode::BankSyncFieldRequired).with(
                        ErrorParam::Field,
                        format!("{FIELD_SECURITY_ANSWERS}[{index}].answer"),
                    )
                })?
        } else {
            entry.answer.clone().unwrap_or_default()
        };
        security_answers.push(SecurityAnswer {
            question: entry.question.clone(),
            answer,
        });
    }
    if password.is_empty() && previous.is_none() {
        return Err(
            Failure::new(ErrorCode::BankSyncFieldRequired).with(ErrorParam::Field, FIELD_PASSWORD)
        );
    }
    Ok(SyncCredentials {
        username: input.username.clone(),
        password,
        security_answers,
    })
}

fn format_at(schedule: &BankSyncSchedule, at: DateTime<Utc>) -> String {
    at.with_timezone(&schedule.timezone())
        .format("%d/%m/%Y %H:%M")
        .to_string()
}

fn run_view(
    schedule: &BankSyncSchedule,
    run: BankSyncRun,
    attempts: Vec<BankSyncAttempt>,
) -> RunView {
    let latest_code = run.error_code.as_deref().and_then(SyncFailureCode::parse);
    let note = match (run.status, latest_code) {
        (RunStatus::RetryScheduled, Some(code)) => run.next_attempt_at.and_then(|at| {
            retry_note(
                schedule,
                run.attempt,
                code,
                &RunOutcome::RetryAt(at),
                |at| format_at(schedule, at),
            )
        }),
        (RunStatus::Failed, Some(code)) => retry_note(
            schedule,
            run.attempt,
            code,
            &RunOutcome::Failed { disable: None },
            |at| format_at(schedule, at),
        ),
        _ => None,
    };
    let views = attempts
        .into_iter()
        .map(|attempt| {
            // Only the latest attempt carries the retry note; the earlier
            // ones were retried by definition.
            let note = (attempt.attempt == run.attempt)
                .then(|| note.clone())
                .flatten();
            AttemptView {
                failure: attempt.failure(),
                note,
                attempt,
            }
        })
        .collect();
    RunView {
        max_attempts: schedule.max_attempts(),
        failure: run.failure(),
        note,
        attempts: views,
        run,
    }
}
