use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};

use facturas_backend::application::ports::{
    ArchiveSummary, AttachmentRepository, BackupArchiver, BackupFiles, BackupQueue,
    BackupRepository, BankAccountRepository, BankSyncConfigRepository, BankSyncCycleRepository,
    BankSyncRunRepository, BankSyncSettingsRepository, ClientRepository, Clock,
    EmailCodeRepository, EmailMessage, ExchangeRateRepository, ExportArchiver, ExportBundle,
    ExportQueue, ExportRepository, FileStorage, GrantRepository, HostResolver, InvoiceRenderer,
    InvoiceRepository, InvoiceView, IssuedToken, LinkCheck, MailSenderRepository, Mailer,
    MailerFactory, MfaTokenClaims, MicrosoftConnection, MicrosoftOAuth, MovementExportWriter,
    NewEmailCode, NewSession, NewUserRecord, OAuthSession, OAuthTokenLock, PasswordHasher,
    PdfTextExtractor, RateProvider, ReconciliationRepository, RecurringInvoiceRepository,
    SecretSealer, SecurityRecord, SecurityRepository, SessionRepository, SettingsRepository,
    SmtpOAuthRepository, StatementRepository, StoredEmailCode, StoredSession,
    SystemMailSettingsRepository, TaxRepository, TaxUnitRepository, TokenClaims, TokenService,
    UploadSource, UserCredentials, UserRepository, WithholdingRepository,
};
use facturas_backend::application::ports::{
    MailTemplateRepository, SenderDeletion, TemplateDeletion,
};
use facturas_backend::application::ports::{PocketAttachmentRepository, PocketRepository};
use facturas_backend::application::system_mail::SystemMailer;
use facturas_backend::application::{Ports, Services};
use facturas_backend::domain::access::{Grant, GrantLevel};
use facturas_backend::domain::attachment::{
    Attachment, NewAttachment, StoredAttachment, UploadedFile,
};
use facturas_backend::domain::backup::{
    Backup, BackupKind, BackupSchedule, BackupSettings, BackupStatus,
};
use facturas_backend::domain::bank::{BankAccount, BankAccountDraft};
use facturas_backend::domain::bank_sync::{
    AttemptStatus, BankSyncAttempt, BankSyncConfig, BankSyncCycle, BankSyncRun, BankSyncSchedule,
    BankSyncSettings, CycleStatus, CycleTrigger, DisableReason, NewBankSyncConfig, RunImport,
    RunOutcome, RunStatus, StoredBankSyncConfig, SyncFailureCode,
};
use facturas_backend::domain::client::{Client, ClientDraft};
use facturas_backend::domain::error::{DomainResult, ErrorCode, Failure};
use facturas_backend::domain::exchange_rate::{CurrencyPair, RateError, RateQuote, RateSource};
use facturas_backend::domain::export::{
    Export, ExportKind, ExportState, MAX_EXPORT_ATTEMPTS, NewExport, dedupe_key_for,
    dedupe_key_for_movement_filter,
};
use facturas_backend::domain::invoice::{
    Invoice, InvoiceDirection, InvoiceDraft, InvoiceEmail, InvoiceFilter, InvoicePayment,
    InvoiceStatus, format_invoice_number,
};
use facturas_backend::domain::invoice_page::InvoiceEntry;
use facturas_backend::domain::mail_template::{MailTemplate, MailTemplateDraft};
use facturas_backend::domain::mfa::EmailPurpose;
use facturas_backend::domain::reconciliation::InvoiceBankLink;
use facturas_backend::domain::recurring::{NewRun, RecurringDraft, RecurringInvoice, RecurringRun};
use facturas_backend::domain::settings::Settings;
use facturas_backend::domain::smtp::{MailSender, StoredAccountSmtp, StoredMailSender};
use facturas_backend::domain::statement::{
    AmountMatch, BankMovement, MovementCursor, MovementDirection, MovementFilter, NewImport,
    NewMovement, StatementImport,
};
use facturas_backend::domain::system_mail::StoredSystemMail;
use facturas_backend::domain::tax::{Tax, TaxDraft};
use facturas_backend::domain::tax_unit::{TaxUnit, TaxUnitDraft};
use facturas_backend::domain::user::AdminChange;
use facturas_backend::domain::user::{Role, User, UserSummary};
use facturas_backend::domain::withholding::{Withholding, WithholdingDraft};
use facturas_backend::infrastructure::bank_sync::redis_queue::UnavailableBankSyncPublisher;
use facturas_backend::infrastructure::bank_sync::worker::BankSyncNotify;
use facturas_backend::infrastructure::binance::UnavailableBinanceClient;
use facturas_backend::infrastructure::exchange_rates::SystemClock;
use facturas_backend::infrastructure::mail::SmtpMailerFactory;
use facturas_backend::infrastructure::microsoft::UnavailableMicrosoft;
use facturas_backend::infrastructure::pdf::PdfInvoiceRenderer;
use facturas_backend::infrastructure::security::cipher::SecretCipher;
use facturas_backend::infrastructure::security::rate_limit::InMemoryRateLimiter;
use facturas_backend::infrastructure::security::totp::Aes256GcmTotp;

/// Resolves only the names it was told about; any other name is unresolvable.
#[derive(Default)]
pub struct FakeResolver {
    hosts: Mutex<HashMap<String, Vec<std::net::IpAddr>>>,
}

impl FakeResolver {
    /// Changes what `host` resolves to (DNS can change between two calls).
    pub fn set(&self, host: &str, ips: &[&str]) {
        self.hosts.lock().unwrap().insert(
            host.to_string(),
            ips.iter().map(|ip| ip.parse().unwrap()).collect(),
        );
    }
}

#[async_trait]
impl HostResolver for FakeResolver {
    async fn resolve(&self, host: &str) -> Vec<std::net::IpAddr> {
        self.hosts
            .lock()
            .unwrap()
            .get(host)
            .cloned()
            .unwrap_or_default()
    }
}

/// A rate source that never answers: these tests do not use exchange rates.
pub struct NoRates;

#[async_trait]
impl RateProvider for NoRates {
    async fn fetch(&self, _from: &str, _to: &str) -> Result<RateQuote, RateError> {
        Err(RateError::SourceUnavailable)
    }
}

/// An in-memory U.T. registry.
#[derive(Clone, Default)]
pub struct FakeTaxUnits {
    units: Arc<Mutex<Vec<TaxUnit>>>,
}

impl FakeTaxUnits {
    /// The two seeded values: 9 from 2023-01-01 and 43 from 2025-06-02.
    pub fn seeded() -> Self {
        let fake = Self::default();
        for (id, (year, month, day), value) in [(1, (2023, 1, 1), 9.0), (2, (2025, 6, 2), 43.0)] {
            fake.units.lock().unwrap().push(TaxUnit {
                id,
                valid_from: NaiveDate::from_ymd_opt(year, month, day).unwrap(),
                value,
                gazette_ref: None,
                source: Some("seed".into()),
                created_at: Utc::now(),
            });
        }
        fake
    }

    pub fn repository(&self) -> Arc<dyn TaxUnitRepository> {
        Arc::new(self.clone())
    }
}

#[async_trait]
impl TaxUnitRepository for FakeTaxUnits {
    async fn list(&self) -> DomainResult<Vec<TaxUnit>> {
        let mut units = self.units.lock().unwrap().clone();
        units.sort_by_key(|unit| std::cmp::Reverse(unit.valid_from));
        Ok(units)
    }

    async fn insert(&self, draft: &TaxUnitDraft) -> DomainResult<TaxUnit> {
        let mut units = self.units.lock().unwrap();
        if units.iter().any(|unit| unit.valid_from == draft.valid_from) {
            return Err(ErrorCode::TaxUnitDateDuplicated.into());
        }
        let unit = TaxUnit {
            id: units.iter().map(|unit| unit.id).max().unwrap_or(0) + 1,
            valid_from: draft.valid_from,
            value: draft.value,
            gazette_ref: draft.gazette_ref.clone(),
            source: Some(draft.source.clone()),
            created_at: Utc::now(),
        };
        units.push(unit.clone());
        Ok(unit)
    }

    async fn value_on(&self, date: NaiveDate) -> DomainResult<Option<TaxUnit>> {
        let units = self.units.lock().unwrap();
        Ok(units
            .iter()
            .filter(|unit| unit.valid_from <= date)
            .max_by_key(|unit| unit.valid_from)
            .cloned())
    }

    async fn delete(&self, id: i64) -> DomainResult<bool> {
        let mut units = self.units.lock().unwrap();
        let before = units.len();
        units.retain(|unit| unit.id != id);
        Ok(units.len() < before)
    }
}

/// An empty rate history: these tests do not use exchange rates.
pub struct NoRateHistory;

#[async_trait]
impl ExchangeRateRepository for NoRateHistory {
    async fn insert(&self, _source: RateSource, _quote: &RateQuote) -> DomainResult<()> {
        Ok(())
    }

    async fn latest(&self, _pair: &CurrencyPair) -> DomainResult<Option<RateQuote>> {
        Ok(None)
    }

    async fn is_empty(&self) -> DomainResult<bool> {
        Ok(true)
    }

    async fn history(
        &self,
        _pair: &CurrencyPair,
        _from: DateTime<Utc>,
        _to: DateTime<Utc>,
    ) -> DomainResult<Vec<RateQuote>> {
        Ok(Vec::new())
    }
}

/// The Microsoft OAuth side of a test's services.
pub struct MicrosoftParts {
    pub repository: Arc<dyn SmtpOAuthRepository>,
    pub oauth: Arc<dyn MicrosoftOAuth>,
    pub clock: Arc<dyn Clock>,
}

/// No Microsoft connections.
pub struct NoOAuth;

#[async_trait]
impl SmtpOAuthRepository for NoOAuth {
    async fn create_session(&self, _: &OAuthSession, _: DateTime<Utc>) -> DomainResult<()> {
        Ok(())
    }

    async fn find_session(&self, _: &str) -> DomainResult<Option<OAuthSession>> {
        Ok(None)
    }

    async fn claim_poll(&self, _: &str, _: DateTime<Utc>, _: DateTime<Utc>) -> DomainResult<bool> {
        Ok(false)
    }

    async fn reschedule_session(&self, _: &str, _: i64, _: DateTime<Utc>) -> DomainResult<()> {
        Ok(())
    }

    async fn delete_session(&self, _: &str) -> DomainResult<()> {
        Ok(())
    }

    async fn connect(
        &self,
        _: i64,
        _: i64,
        _: &str,
        _: &MicrosoftConnection,
    ) -> DomainResult<MailSender> {
        unreachable!("no Microsoft connections in these tests")
    }

    async fn disconnect(&self, _: i64, _: i64) -> DomainResult<()> {
        Ok(())
    }

    async fn lock_tokens(&self, _: i64, _: i64) -> DomainResult<Option<Box<dyn OAuthTokenLock>>> {
        Ok(None)
    }
}

/// In-memory mail senders (the real rules run against Postgres in the HTTP
/// tests). Empty by default: these tests then use the server mailer only.
#[derive(Default)]
pub struct MemSenders {
    rows: Mutex<Vec<(i64, StoredMailSender)>>,
}

impl MemSenders {
    /// Adds a sender for `account_id`; the first one is the default.
    pub fn add(&self, account_id: i64, name: &str, stored: StoredAccountSmtp) -> i64 {
        let mut rows = self.rows.lock().unwrap();
        let id = i64::try_from(rows.len()).unwrap() + 1;
        let is_default = !rows.iter().any(|(owner, _)| *owner == account_id);
        rows.push((
            account_id,
            StoredMailSender {
                sender: MailSender {
                    id,
                    name: name.to_string(),
                    is_default,
                    smtp: stored.smtp,
                },
                sealed_password: stored.sealed_password,
            },
        ));
        id
    }

    /// The stored row of a sender.
    pub fn get(&self, id: i64) -> Option<StoredMailSender> {
        self.rows
            .lock()
            .unwrap()
            .iter()
            .find(|(_, row)| row.sender.id == id)
            .map(|(_, row)| row.clone())
    }
}

#[async_trait]
impl MailSenderRepository for MemSenders {
    async fn list(&self, account_id: i64) -> DomainResult<Vec<StoredMailSender>> {
        let mut found: Vec<_> = self
            .rows
            .lock()
            .unwrap()
            .iter()
            .filter(|(owner, _)| *owner == account_id)
            .map(|(_, row)| row.clone())
            .collect();
        found.sort_by(|a, b| {
            b.sender
                .is_default
                .cmp(&a.sender.is_default)
                .then_with(|| a.sender.name.cmp(&b.sender.name))
        });
        Ok(found)
    }

    async fn find(&self, account_id: i64, id: i64) -> DomainResult<Option<StoredMailSender>> {
        Ok(self
            .rows
            .lock()
            .unwrap()
            .iter()
            .find(|(owner, row)| *owner == account_id && row.sender.id == id)
            .map(|(_, row)| row.clone()))
    }

    async fn find_default(&self, account_id: i64) -> DomainResult<Option<StoredMailSender>> {
        Ok(self
            .rows
            .lock()
            .unwrap()
            .iter()
            .find(|(owner, row)| *owner == account_id && row.sender.is_default)
            .map(|(_, row)| row.clone()))
    }

    async fn create(
        &self,
        account_id: i64,
        name: &str,
        stored: &StoredAccountSmtp,
    ) -> DomainResult<StoredMailSender> {
        let id = self.add(account_id, name, stored.clone());
        Ok(self.get(id).unwrap())
    }

    async fn update(
        &self,
        account_id: i64,
        id: i64,
        name: &str,
        stored: &StoredAccountSmtp,
    ) -> DomainResult<Option<StoredMailSender>> {
        let mut rows = self.rows.lock().unwrap();
        let Some((_, row)) = rows
            .iter_mut()
            .find(|(owner, row)| *owner == account_id && row.sender.id == id)
        else {
            return Ok(None);
        };
        row.sender.name = name.to_string();
        row.sender.smtp = stored.smtp.clone();
        row.sealed_password = stored.sealed_password.clone();
        Ok(Some(row.clone()))
    }

    async fn delete(&self, account_id: i64, id: i64) -> DomainResult<SenderDeletion> {
        let mut rows = self.rows.lock().unwrap();
        let before = rows.len();
        rows.retain(|(owner, row)| !(*owner == account_id && row.sender.id == id));
        Ok(if rows.len() < before {
            SenderDeletion::Deleted
        } else {
            SenderDeletion::NotFound
        })
    }

    async fn set_default(
        &self,
        account_id: i64,
        id: i64,
    ) -> DomainResult<Option<StoredMailSender>> {
        let mut rows = self.rows.lock().unwrap();
        if !rows
            .iter()
            .any(|(owner, row)| *owner == account_id && row.sender.id == id)
        {
            return Ok(None);
        }
        for (owner, row) in rows.iter_mut().filter(|(owner, _)| *owner == account_id) {
            row.sender.is_default = row.sender.id == id;
            let _ = owner;
        }
        Ok(rows
            .iter()
            .find(|(_, row)| row.sender.id == id)
            .map(|(_, row)| row.clone()))
    }
}

/// No recurring invoices: these tests do not use them (the templates run
/// against Postgres in the HTTP and repository tests).
pub struct NoRecurring;

#[async_trait]
impl RecurringInvoiceRepository for NoRecurring {
    async fn list(&self, _: i64, _: Option<i64>) -> DomainResult<Vec<RecurringInvoice>> {
        Ok(Vec::new())
    }

    async fn find(&self, _: i64, _: i64) -> DomainResult<Option<RecurringInvoice>> {
        Ok(None)
    }

    async fn create(
        &self,
        _: i64,
        _: &RecurringDraft,
        _: Option<DateTime<Utc>>,
    ) -> DomainResult<RecurringInvoice> {
        unreachable!("recurring invoices are not used by these tests")
    }

    async fn update(
        &self,
        _: i64,
        _: i64,
        _: &RecurringDraft,
        _: Option<DateTime<Utc>>,
    ) -> DomainResult<Option<RecurringInvoice>> {
        Ok(None)
    }

    async fn delete(&self, _: i64, _: i64) -> DomainResult<bool> {
        Ok(false)
    }

    async fn set_active(
        &self,
        _: i64,
        _: i64,
        _: bool,
        _: Option<DateTime<Utc>>,
    ) -> DomainResult<Option<RecurringInvoice>> {
        Ok(None)
    }

    async fn set_auto_send(
        &self,
        _: i64,
        _: i64,
        _: bool,
    ) -> DomainResult<Option<RecurringInvoice>> {
        Ok(None)
    }

    async fn list_runs(&self, _: i64, _: i64, _: i64) -> DomainResult<Vec<RecurringRun>> {
        Ok(Vec::new())
    }

    async fn claim_due(
        &self,
        _: DateTime<Utc>,
        _: DateTime<Utc>,
    ) -> DomainResult<Option<RecurringInvoice>> {
        Ok(None)
    }

    async fn record_run(&self, _: &NewRun) -> DomainResult<Option<RecurringRun>> {
        Ok(None)
    }

    async fn find_run(&self, _: i64, _: &str) -> DomainResult<Option<RecurringRun>> {
        Ok(None)
    }

    async fn record_run_with_invoice(
        &self,
        _: i64,
        _: &InvoiceDraft,
        _: &NewRun,
    ) -> DomainResult<Option<RecurringRun>> {
        Ok(None)
    }

    async fn set_run_email_status(&self, _: i64, _: &str, _: Option<&str>) -> DomainResult<()> {
        Ok(())
    }

    async fn advance(
        &self,
        _: i64,
        _: Option<DateTime<Utc>>,
        _: Option<DateTime<Utc>>,
    ) -> DomainResult<()> {
        Ok(())
    }

    async fn postpone(&self, _: i64, _: DateTime<Utc>, _: DateTime<Utc>) -> DomainResult<bool> {
        Ok(false)
    }

    async fn update_failed_run_error(&self, _: i64, _: &str, _: &str) -> DomainResult<bool> {
        Ok(false)
    }
}

/// No bank accounts or statements: these tests do not use them (the
/// statement import runs against Postgres in the HTTP tests).
pub struct NoBank;

/// Minimal bank fixtures for application export tests.
#[derive(Default)]
struct MemoryBank {
    memory: Memory,
}

/// The list ordering key; the list is sorted by it, descending.
fn movement_key(movement: &BankMovement) -> (NaiveDate, i64, i32, i64) {
    (
        movement.booked_on,
        movement.import_id,
        movement.line_no,
        movement.id,
    )
}

impl MemoryBank {
    fn with_memory(memory: Memory) -> Self {
        Self { memory }
    }

    /// The movements the filter matches, in the production list order.
    fn matching_movements(&self, owner_id: i64, filter: &MovementFilter) -> Vec<BankMovement> {
        let state = self.memory.state.lock().unwrap();
        let mut movements = state
            .movements
            .iter()
            .filter(|(owner, movement)| {
                *owner == owner_id
                    && filter
                        .status
                        .is_none_or(|status| movement.reconciliation_status == status)
                    && filter.direction.is_none_or(|direction| {
                        MovementDirection::of(movement.amount_cents) == direction
                    })
                    && filter.text.as_ref().is_none_or(|text| {
                        movement.reference.contains(text) || movement.description.contains(text)
                    })
                    && filter.amount.is_none_or(|amount| match amount {
                        AmountMatch::Signed(value) => movement.amount_cents == value,
                        AmountMatch::Absolute(value) => {
                            i128::from(movement.amount_cents).abs() == i128::from(value)
                        }
                    })
                    && filter.from.is_none_or(|from| movement.booked_on >= from)
                    && filter.to.is_none_or(|to| movement.booked_on <= to)
                    && filter
                        .bank_account_id
                        .is_none_or(|id| movement.bank_account_id == id)
            })
            .map(|(_, movement)| movement.clone())
            .collect::<Vec<_>>();
        movements.sort_by_key(|movement| std::cmp::Reverse(movement_key(movement)));
        movements
    }
}

#[async_trait]
impl BankAccountRepository for MemoryBank {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<BankAccount>> {
        Ok(self
            .memory
            .state
            .lock()
            .unwrap()
            .bank_accounts
            .iter()
            .filter(|(owner, _)| *owner == owner_id)
            .map(|(_, account)| account.clone())
            .collect())
    }

    async fn find_many(&self, owner_id: i64, ids: &[i64]) -> DomainResult<Vec<BankAccount>> {
        self.memory.record("bank_accounts.find_many");
        Ok(self
            .memory
            .state
            .lock()
            .unwrap()
            .bank_accounts
            .iter()
            .filter(|(owner, account)| *owner == owner_id && ids.contains(&account.id))
            .map(|(_, account)| account.clone())
            .collect())
    }

    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<BankAccount>> {
        self.memory.record("bank_accounts.find");
        Ok(self
            .memory
            .state
            .lock()
            .unwrap()
            .bank_accounts
            .iter()
            .find(|(owner, account)| *owner == owner_id && account.id == id)
            .map(|(_, account)| account.clone()))
    }

    async fn create(&self, _owner_id: i64, _draft: &BankAccountDraft) -> DomainResult<BankAccount> {
        Err(Failure::internal("bank accounts are not faked"))
    }

    async fn update(
        &self,
        _owner_id: i64,
        _id: i64,
        _draft: &BankAccountDraft,
    ) -> DomainResult<Option<BankAccount>> {
        Ok(None)
    }

    async fn delete(&self, _owner_id: i64, _id: i64) -> DomainResult<bool> {
        Ok(false)
    }
}

#[async_trait]
impl StatementRepository for MemoryBank {
    async fn completed_import_exists(
        &self,
        _owner_id: i64,
        _bank_account_id: i64,
        _file_sha256: &str,
    ) -> DomainResult<bool> {
        Ok(false)
    }

    async fn existing_fingerprints(
        &self,
        _owner_id: i64,
        _bank_account_id: i64,
        _fingerprints: &[String],
    ) -> DomainResult<std::collections::HashSet<String>> {
        Ok(Default::default())
    }

    async fn record_failed(
        &self,
        _owner_id: i64,
        _import: &NewImport,
    ) -> DomainResult<StatementImport> {
        Err(Failure::internal("statements are not faked"))
    }

    async fn record_completed(
        &self,
        _owner_id: i64,
        _import: &NewImport,
        _movements: &[NewMovement],
    ) -> DomainResult<StatementImport> {
        Err(Failure::internal("statements are not faked"))
    }

    async fn list_imports(
        &self,
        _owner_id: i64,
        _bank_account_id: i64,
    ) -> DomainResult<Vec<StatementImport>> {
        Ok(Vec::new())
    }

    async fn find_import(&self, _owner_id: i64, _id: i64) -> DomainResult<Option<StatementImport>> {
        Ok(None)
    }

    async fn list_movements(
        &self,
        owner_id: i64,
        filter: &MovementFilter,
    ) -> DomainResult<Vec<BankMovement>> {
        self.memory.record("statements.list_movements");
        self.memory
            .state
            .lock()
            .unwrap()
            .movement_page_queries
            .push((filter.offset, filter.limit));
        let movements = self.matching_movements(owner_id, filter);
        let offset = usize::try_from(filter.offset.max(0)).unwrap_or(usize::MAX);
        let limit = usize::try_from(filter.limit.max(0)).unwrap_or(usize::MAX);
        Ok(movements.into_iter().skip(offset).take(limit).collect())
    }

    async fn list_movements_after(
        &self,
        owner_id: i64,
        filter: &MovementFilter,
        after: Option<&MovementCursor>,
        limit: i64,
    ) -> DomainResult<Vec<BankMovement>> {
        self.memory.record("statements.list_movements_after");
        self.memory
            .state
            .lock()
            .unwrap()
            .movement_page_queries
            .push((0, limit));
        let limit = usize::try_from(limit.max(0)).unwrap_or(usize::MAX);
        Ok(self
            .matching_movements(owner_id, filter)
            .into_iter()
            .filter(|movement| {
                after.is_none_or(|cursor| {
                    movement_key(movement)
                        < (
                            cursor.booked_on,
                            cursor.import_id,
                            cursor.line_no,
                            cursor.id,
                        )
                })
            })
            .take(limit)
            .collect())
    }

    async fn find_movement(&self, owner_id: i64, id: i64) -> DomainResult<Option<BankMovement>> {
        Ok(self
            .memory
            .state
            .lock()
            .unwrap()
            .movements
            .iter()
            .find(|(owner, movement)| *owner == owner_id && movement.id == id)
            .map(|(_, movement)| movement.clone()))
    }
    async fn latest_movement_reference(
        &self,
        _owner_id: i64,
        _bank_account_id: i64,
    ) -> DomainResult<Option<String>> {
        Ok(None)
    }
}

#[async_trait]
impl ReconciliationRepository for NoBank {
    async fn list_links(
        &self,
        _owner_id: i64,
        _invoice_id: i64,
    ) -> DomainResult<Vec<InvoiceBankLink>> {
        Ok(Vec::new())
    }

    async fn link(
        &self,
        _owner_id: i64,
        _linked_by: i64,
        _invoice_id: i64,
        _movement_id: i64,
        _mark_paid: bool,
        _check: &LinkCheck,
    ) -> DomainResult<InvoiceBankLink> {
        Err(Failure::internal("reconciliation is not faked"))
    }

    async fn unlink(
        &self,
        _owner_id: i64,
        _invoice_id: i64,
        _movement_id: i64,
    ) -> DomainResult<()> {
        Err(Failure::new(ErrorCode::ReconciliationLinkNotFound))
    }
}

#[async_trait]
impl PocketRepository for NoBank {
    async fn list(&self, _: i64) -> DomainResult<Vec<facturas_backend::domain::pocket::Pocket>> {
        Err(Failure::internal("pockets are not faked"))
    }
    async fn find(
        &self,
        _: i64,
        _: i64,
    ) -> DomainResult<Option<facturas_backend::domain::pocket::Pocket>> {
        Err(Failure::internal("pockets are not faked"))
    }
    async fn create(
        &self,
        _: i64,
        _: &facturas_backend::domain::pocket::PocketDraft,
    ) -> DomainResult<facturas_backend::domain::pocket::Pocket> {
        Err(Failure::internal("pockets are not faked"))
    }
    async fn update(
        &self,
        _: i64,
        _: i64,
        _: &facturas_backend::domain::pocket::PocketDraft,
    ) -> DomainResult<facturas_backend::domain::pocket::Pocket> {
        Err(Failure::internal("pockets are not faked"))
    }
    async fn delete(&self, _: i64, _: i64) -> DomainResult<bool> {
        Err(Failure::internal("pockets are not faked"))
    }
    async fn list_movements(
        &self,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
    ) -> DomainResult<Vec<facturas_backend::domain::pocket::PocketMovement>> {
        Err(Failure::internal("pockets are not faked"))
    }
    async fn create_movement(
        &self,
        _: i64,
        _: i64,
        _: i64,
        _: &facturas_backend::domain::pocket::PocketMovementDraft,
    ) -> DomainResult<facturas_backend::domain::pocket::PocketMovement> {
        Err(Failure::internal("pockets are not faked"))
    }
    async fn update_movement(
        &self,
        _: i64,
        _: i64,
        _: i64,
        _: &facturas_backend::domain::pocket::PocketMovementDraft,
    ) -> DomainResult<facturas_backend::domain::pocket::PocketMovement> {
        Err(Failure::internal("pockets are not faked"))
    }
    async fn delete_movement(&self, _: i64, _: i64, _: i64) -> DomainResult<Vec<String>> {
        Err(Failure::internal("pockets are not faked"))
    }
}

#[async_trait]
impl PocketAttachmentRepository for NoBank {
    async fn movement_exists(&self, _: i64, _: (i64, i64)) -> DomainResult<bool> {
        Err(Failure::internal("pockets are not faked"))
    }
    async fn list(
        &self,
        _: i64,
        _: (i64, i64),
    ) -> DomainResult<Vec<facturas_backend::domain::pocket::PocketAttachment>> {
        Err(Failure::internal("pockets are not faked"))
    }
    async fn find(
        &self,
        _: i64,
        _: (i64, i64),
        _: i64,
    ) -> DomainResult<Option<facturas_backend::domain::pocket::StoredPocketAttachment>> {
        Err(Failure::internal("pockets are not faked"))
    }
    async fn create(
        &self,
        _: i64,
        _: (i64, i64),
        _: &NewAttachment,
    ) -> DomainResult<facturas_backend::domain::pocket::PocketAttachment> {
        Err(Failure::internal("pockets are not faked"))
    }
    async fn delete(&self, _: i64, _: (i64, i64), _: i64) -> DomainResult<Option<String>> {
        Err(Failure::internal("pockets are not faked"))
    }
}

#[async_trait]
impl PdfTextExtractor for NoBank {
    async fn extract(&self, _pdf: &[u8]) -> DomainResult<String> {
        Err(Failure::new(ErrorCode::StatementUnreadable))
    }
}

const HASH_PREFIX: &str = "hashed:";
const TOKEN_PREFIX: &str = "token-";
const STORED_PREFIX: &str = "stored-";

#[derive(Default)]
struct State {
    next_id: i64,
    users: Vec<(User, String)>,
    sessions: Vec<StoredSession>,
    refresh_counter: u64,
    security: HashMap<i64, SecurityRecord>,
    codes: Vec<(i64, NewEmailCode, i32, bool)>,
    mails: Vec<EmailMessage>,
    mailer_off: bool,
    /// Failures for the next mail sends.
    mail_failures: Vec<Failure>,
    /// Messages sent through `send_with_known_outcome`.
    checked_mails: usize,
    emails: HashMap<(i64, i64), InvoiceEmail>,
    /// How many `record_email` calls still fail with an internal error.
    record_email_failures: usize,
    /// Mail templates by account, in creation order.
    mail_templates: Vec<(i64, MailTemplate)>,
    /// The mail template of the generating recurring template of an invoice.
    template_links: HashMap<(i64, i64), i64>,
    /// (owner, invoice) => latest linked bank movement.
    payments: HashMap<(i64, i64), InvoicePayment>,
    /// What the generating template of an invoice would add: (CC, BCC).
    template_recipients: HashMap<(i64, i64), (Vec<String>, Vec<String>)>,
    /// Invoice => when its email claim lapses.
    claims: HashMap<(i64, i64), DateTime<Utc>>,
    /// `email_attempt_started_at` of the invoices with an attempt marker.
    attempts: HashMap<(i64, i64), DateTime<Utc>>,
    grants: Vec<(i64, i64, GrantLevel, DateTime<Utc>)>,
    clients: Vec<(i64, Client)>,
    taxes: Vec<(i64, Tax)>,
    withholdings: Vec<(i64, Withholding)>,
    invoices: Vec<(i64, Invoice)>,
    bank_accounts: Vec<(i64, BankAccount)>,
    movements: Vec<(i64, BankMovement)>,
    /// (owner, direction, fiscal) => last assigned note number.
    sequences: HashMap<(i64, InvoiceDirection, bool), i64>,
    attachments: Vec<(i64, StoredAttachment)>,
    settings: HashMap<i64, Settings>,
    files: HashMap<String, Vec<u8>>,
    exports: Vec<(Export, String)>,
    /// Export id => bundle written by the archiver.
    archives: HashMap<i64, ExportBundle>,
    movement_page_queries: Vec<(i64, i64)>,
    /// Repository calls by `repository.method`, to prove how many queries ran.
    calls: HashMap<&'static str, usize>,
    /// Pending failures for the next archiver writes.
    archive_failures: Vec<Failure>,
    wakes: usize,
}

impl State {
    /// The last number of a sequence: its counter, or (before the first
    /// allocation) the highest trailing digits among the stored numbers.
    fn sequence_peek(&self, owner_id: i64, direction: InvoiceDirection, fiscal: bool) -> i64 {
        if let Some(value) = self.sequences.get(&(owner_id, direction, fiscal)) {
            return *value;
        }
        self.invoices
            .iter()
            .filter(|(o, i)| *o == owner_id && i.direction == direction && i.fiscal == fiscal)
            .filter_map(|(_, i)| {
                let number = i.invoice_number.trim_end();
                let digits = number
                    .chars()
                    .rev()
                    .take_while(char::is_ascii_digit)
                    .count();
                number[number.len() - digits.min(18)..].parse::<i64>().ok()
            })
            .max()
            .unwrap_or(0)
    }

    fn id(&mut self) -> i64 {
        self.next_id += 1;
        self.next_id
    }
}

#[derive(Clone, Default)]
pub struct Memory {
    state: Arc<Mutex<State>>,
}

impl Memory {
    pub fn services(&self) -> Services {
        self.services_with(
            Arc::new(MemSenders::default()),
            Arc::new(SecretCipher::new(None)),
            Arc::new(SmtpMailerFactory),
        )
    }

    pub fn services_with(
        &self,
        mail_senders: Arc<dyn MailSenderRepository>,
        secrets: Arc<dyn SecretSealer>,
        mailer_factory: Arc<dyn MailerFactory>,
    ) -> Services {
        self.services_with_hosts(
            mail_senders,
            secrets,
            mailer_factory,
            Arc::new(FakeResolver::default()),
            false,
        )
    }

    pub fn services_with_hosts(
        &self,
        mail_senders: Arc<dyn MailSenderRepository>,
        secrets: Arc<dyn SecretSealer>,
        mailer_factory: Arc<dyn MailerFactory>,
        host_resolver: Arc<dyn HostResolver>,
        allow_private_smtp_hosts: bool,
    ) -> Services {
        self.services_with_microsoft(
            mail_senders,
            secrets,
            mailer_factory,
            host_resolver,
            allow_private_smtp_hosts,
            MicrosoftParts {
                repository: Arc::new(NoOAuth),
                oauth: Arc::new(UnavailableMicrosoft),
                clock: Arc::new(SystemClock),
            },
        )
    }

    pub fn services_with_microsoft(
        &self,
        mail_senders: Arc<dyn MailSenderRepository>,
        secrets: Arc<dyn SecretSealer>,
        mailer_factory: Arc<dyn MailerFactory>,
        host_resolver: Arc<dyn HostResolver>,
        allow_private_smtp_hosts: bool,
        microsoft: MicrosoftParts,
    ) -> Services {
        let shared = Arc::new(self.clone());
        self.services_assembled(
            mail_senders,
            secrets,
            mailer_factory,
            host_resolver,
            allow_private_smtp_hosts,
            microsoft,
            shared.clone(),
            Arc::new(PdfInvoiceRenderer),
        )
    }

    /// The default services with a custom password hasher and invoice
    /// renderer, to observe where the CPU-heavy work runs.
    pub fn services_with_cpu_work(
        &self,
        hasher: Arc<dyn PasswordHasher>,
        renderer: Arc<dyn InvoiceRenderer>,
    ) -> Services {
        self.services_assembled(
            Arc::new(MemSenders::default()),
            Arc::new(SecretCipher::new(None)),
            Arc::new(SmtpMailerFactory),
            Arc::new(FakeResolver::default()),
            false,
            MicrosoftParts {
                repository: Arc::new(NoOAuth),
                oauth: Arc::new(UnavailableMicrosoft),
                clock: Arc::new(SystemClock),
            },
            hasher,
            renderer,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn services_assembled(
        &self,
        mail_senders: Arc<dyn MailSenderRepository>,
        secrets: Arc<dyn SecretSealer>,
        mailer_factory: Arc<dyn MailerFactory>,
        host_resolver: Arc<dyn HostResolver>,
        allow_private_smtp_hosts: bool,
        microsoft: MicrosoftParts,
        hasher: Arc<dyn PasswordHasher>,
        renderer: Arc<dyn InvoiceRenderer>,
    ) -> Services {
        let shared = Arc::new(self.clone());
        let bank = Arc::new(MemoryBank::with_memory(self.clone()));
        let backups = FakeBackups::default();
        let sync = FakeBankSync::default();
        let system_mail = Arc::new(FakeSystemMail::default());
        let system_mailer = Arc::new(SystemMailer::new(
            system_mail.clone(),
            secrets.clone(),
            mailer_factory.clone(),
        ));
        Services::new(Ports {
            users: shared.clone(),
            grants: shared.clone(),
            clients: shared.clone(),
            taxes: shared.clone(),
            withholdings: shared.clone(),
            invoices: shared.clone(),
            attachments: shared.clone(),
            settings: shared.clone(),
            mail_senders,
            mail_templates: shared.clone(),
            smtp_oauth: microsoft.repository,
            microsoft: microsoft.oauth,
            secrets,
            mailer_factory,
            host_resolver,
            allow_private_smtp_hosts,
            invoice_renderer: renderer,
            storage: shared.clone(),
            exports: shared.clone(),
            archiver: shared.clone(),
            queue: shared.clone(),
            backups: backups.repository(),
            backup_files: backups.files(),
            backup_archiver: backups.archiver(),
            backup_queue: backups.queue(),
            exchange_rates: Arc::new(NoRateHistory),
            tax_units: FakeTaxUnits::seeded().repository(),
            bank_accounts: bank.clone(),
            statements: bank,
            reconciliation: Arc::new(NoBank),
            pockets: Arc::new(NoBank),
            pocket_attachments: Arc::new(NoBank),
            recurring: Arc::new(NoRecurring),
            pdf_text: Arc::new(NoBank),
            bank_sync_settings: sync.settings_repository(),
            bank_sync_cycles: sync.cycles_repository(),
            bank_sync_configs: sync.configs_repository(),
            bank_sync_runs: sync.runs_repository(),
            bank_sync_publisher: Arc::new(UnavailableBankSyncPublisher),
            bank_sync_wake: Arc::new(BankSyncNotify::default()),
            bank_sync_run_timeout_minutes: 10,
            binance: Arc::new(UnavailableBinanceClient),
            bcv_rates: Arc::new(NoRates),
            frankfurter_rates: Arc::new(NoRates),
            binance_p2p_rates: Arc::new(NoRates),
            clock: microsoft.clock,
            hasher,
            tokens: shared.clone(),
            sessions: shared.clone(),
            security: shared.clone(),
            email_codes: shared.clone(),
            passkeys: Arc::new(crate::passkeys::FakePasskeys::default()),
            webauthn_challenges: Arc::new(crate::passkeys::FakeChallenges::default()),
            passkey_engine: Arc::new(crate::passkeys::FakeEngine),
            mailer: shared,
            system_mail,
            system_mailer,
            totp: Arc::new(Aes256GcmTotp::new(Some([5; 32]))),
            rate_limiter: Arc::new(InMemoryRateLimiter::default()),
            session_lifetime: chrono::Duration::days(30),
        })
    }

    /// A normal user that was also granted administration rights.
    pub fn add_admin_granted_user(&self, username: &str) -> User {
        let mut user = self.add_user(username, Role::User);
        user.admin_granted = true;
        let mut state = self.state.lock().unwrap();
        if let Some((stored, _)) = state.users.iter_mut().find(|(u, _)| u.id == user.id) {
            stored.admin_granted = true;
        }
        user
    }

    pub fn add_bank_account(&self, owner_id: i64, account: BankAccount) {
        self.state
            .lock()
            .unwrap()
            .bank_accounts
            .push((owner_id, account));
    }

    pub fn add_bank_movement(&self, owner_id: i64, movement: BankMovement) {
        self.state
            .lock()
            .unwrap()
            .movements
            .push((owner_id, movement));
    }

    pub fn disable(&self, user_id: i64) {
        let mut state = self.state.lock().unwrap();
        if let Some((stored, _)) = state.users.iter_mut().find(|(u, _)| u.id == user_id) {
            stored.disabled_at = Some(Utc::now());
        }
    }

    pub fn enable(&self, user_id: i64) {
        let mut state = self.state.lock().unwrap();
        if let Some((stored, _)) = state.users.iter_mut().find(|(u, _)| u.id == user_id) {
            stored.disabled_at = None;
        }
    }

    pub fn add_user(&self, username: &str, role: Role) -> User {
        let mut state = self.state.lock().unwrap();
        let user = User {
            id: state.id(),
            username: username.to_string(),
            display_name: username.to_uppercase(),
            role,
            admin_granted: false,
            disabled_at: None,
            must_change_password: false,
            created_at: Utc::now(),
            email: None,
            email_verified: false,
            mfa_enabled: false,
            has_passkeys: false,
        };
        state
            .users
            .push((user.clone(), format!("{HASH_PREFIX}password-{username}")));
        user
    }

    pub fn password_hash_of(&self, username: &str) -> Option<String> {
        let state = self.state.lock().unwrap();
        state
            .users
            .iter()
            .find(|(user, _)| user.username == username)
            .map(|(_, hash)| hash.clone())
    }

    /// Makes `invoice` look generated by a template with these recipients.
    /// Adds a mail template; the account's first one is its default.
    pub fn add_template(&self, owner: i64, name: &str, subject: &str, body: &str) -> i64 {
        let mut state = self.state.lock().unwrap();
        let id = state.id();
        let is_default = !state.mail_templates.iter().any(|(o, _)| *o == owner);
        state.mail_templates.push((
            owner,
            MailTemplate {
                id,
                name: name.into(),
                subject: subject.into(),
                body: body.into(),
                is_default,
            },
        ));
        id
    }

    /// Makes `template` the mail template of the invoice's recurring template.
    pub fn link_template(&self, owner: i64, invoice: i64, template: i64) {
        self.state
            .lock()
            .unwrap()
            .template_links
            .insert((owner, invoice), template);
    }

    pub fn set_template_recipients(&self, owner: i64, invoice: i64, cc: &[&str], bcc: &[&str]) {
        let own = |list: &[&str]| list.iter().map(|item| (*item).to_string()).collect();
        self.state
            .lock()
            .unwrap()
            .template_recipients
            .insert((owner, invoice), (own(cc), own(bcc)));
    }

    pub fn mails(&self) -> Vec<EmailMessage> {
        self.state.lock().unwrap().mails.clone()
    }

    pub fn last_code(&self) -> String {
        let mails = self.mails();
        let body = &mails.last().expect("a mail was sent").body;
        body.split(|c: char| !c.is_ascii_digit())
            .find(|run| run.len() == 6)
            .unwrap_or_default()
            .to_string()
    }

    /// How many messages asked for the session check
    /// (`Mailer::send_with_known_outcome`).
    pub fn checked_mails(&self) -> usize {
        self.state.lock().unwrap().checked_mails
    }

    pub fn fail_next_mails(&self, failures: Vec<Failure>) {
        self.state.lock().unwrap().mail_failures = failures;
    }

    /// Makes the next `count` stores of an email outcome fail.
    pub fn fail_next_record_email(&self, count: usize) {
        self.state.lock().unwrap().record_email_failures = count;
    }

    /// Lets the claim of a send lapse (the process that held it is gone):
    /// the attempt marker stays.
    pub fn lapse_email_claim(&self, owner: i64, id: i64) {
        self.state.lock().unwrap().claims.remove(&(owner, id));
    }

    pub fn invoice_email(&self, owner: i64, id: i64) -> InvoiceEmail {
        let state = self.state.lock().unwrap();
        state.emails.get(&(owner, id)).cloned().unwrap_or_default()
    }

    pub fn turn_mailer_off(&self) {
        self.state.lock().unwrap().mailer_off = true;
    }

    pub fn file_count(&self) -> usize {
        self.state.lock().unwrap().files.len()
    }

    pub fn attachment_count(&self) -> usize {
        self.state.lock().unwrap().attachments.len()
    }

    pub fn archive(&self, export_id: i64) -> Option<ExportBundle> {
        self.state.lock().unwrap().archives.get(&export_id).cloned()
    }

    /// How many times `repository.method` ran since the last reset.
    pub fn calls(&self, name: &str) -> usize {
        self.state
            .lock()
            .unwrap()
            .calls
            .get(name)
            .copied()
            .unwrap_or(0)
    }

    pub fn reset_calls(&self) {
        self.state.lock().unwrap().calls.clear();
    }

    fn record(&self, name: &'static str) {
        *self.state.lock().unwrap().calls.entry(name).or_default() += 1;
    }

    pub fn movement_page_queries(&self) -> Vec<(i64, i64)> {
        self.state.lock().unwrap().movement_page_queries.clone()
    }

    pub fn fail_next_archives(&self, failures: Vec<Failure>) {
        self.state.lock().unwrap().archive_failures = failures;
    }

    /// Moves an export's `finished_at` back in time.
    pub fn age_export(&self, export_id: i64, by: chrono::Duration) {
        let mut state = self.state.lock().unwrap();
        for (export, _) in &mut state.exports {
            if export.id == export_id {
                export.finished_at = export.finished_at.map(|at| at - by);
            }
        }
    }

    pub fn wakes(&self) -> usize {
        self.state.lock().unwrap().wakes
    }

    pub fn export_count(&self) -> usize {
        self.state.lock().unwrap().exports.len()
    }

    /// Simulates a worker that crashed mid-job: the lease is already over.
    pub fn expire_leases(&self) {
        let mut state = self.state.lock().unwrap();
        for (export, lease) in &mut state.exports {
            if export.state == ExportState::Running {
                lease.clear();
                lease.push_str("expired");
            }
        }
    }
}

const LEASE_ACTIVE: &str = "active";
const LEASE_EXPIRED: &str = "expired";

#[async_trait]
impl ExportRepository for Memory {
    async fn enqueue(&self, request: &NewExport) -> DomainResult<Export> {
        let mut state = self.state.lock().unwrap();
        let key = request.dedupe_key.clone();
        if let Some((existing, _)) = state.exports.iter().find(|(e, _)| {
            let existing_key = e.movement_filter.as_ref().map_or_else(
                || {
                    dedupe_key_for(
                        e.kind,
                        if e.kind == ExportKind::MovementCsv {
                            &e.movement_ids
                        } else {
                            &e.invoice_ids
                        },
                        e.direction,
                    )
                },
                dedupe_key_for_movement_filter,
            );
            e.owner_id == request.owner_id
                && e.requested_by == request.requested_by
                && e.status() == facturas_backend::domain::export::ExportStatus::Processing
                && existing_key == key
        }) {
            return Ok(existing.clone());
        }
        let export = Export {
            id: state.id(),
            owner_id: request.owner_id,
            requested_by: request.requested_by,
            kind: request.kind,
            direction: request.direction,
            state: ExportState::Queued,
            invoice_ids: request.invoice_ids.clone(),
            movement_ids: request.movement_ids.clone(),
            movement_filter: request.movement_filter.clone(),
            record_count: i64::try_from(if request.kind == ExportKind::MovementCsv {
                request.movement_ids.len()
            } else {
                request.invoice_ids.len()
            })
            .unwrap(),
            file_name: request.file_name.clone(),
            stamp: request.stamp,
            size_bytes: None,
            error_code: None,
            attempts: 0,
            created_at: Utc::now(),
            finished_at: None,
        };
        state.exports.push((export.clone(), String::new()));
        Ok(export)
    }

    async fn list(&self, owner_id: i64, requested_by: i64) -> DomainResult<Vec<Export>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .exports
            .iter()
            .rev()
            .filter(|(e, _)| e.owner_id == owner_id && e.requested_by == requested_by)
            .map(|(e, _)| e.clone())
            .collect())
    }

    async fn find(
        &self,
        owner_id: i64,
        requested_by: i64,
        id: i64,
    ) -> DomainResult<Option<Export>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .exports
            .iter()
            .find(|(e, _)| e.owner_id == owner_id && e.requested_by == requested_by && e.id == id)
            .map(|(e, _)| e.clone()))
    }

    async fn delete(&self, owner_id: i64, requested_by: i64, id: i64) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let before = state.exports.len();
        state.exports.retain(|(e, _)| {
            !(e.owner_id == owner_id && e.requested_by == requested_by && e.id == id)
        });
        Ok(state.exports.len() < before)
    }

    async fn claim(&self, _lease_seconds: i64) -> DomainResult<Option<Export>> {
        let mut state = self.state.lock().unwrap();
        for (export, lease) in &mut state.exports {
            if export.state == ExportState::Running
                && lease == LEASE_EXPIRED
                && export.attempts >= MAX_EXPORT_ATTEMPTS
            {
                export.state = ExportState::Failed;
                export.error_code = Some(ErrorCode::ExportAttemptsExhausted.as_str().into());
            }
        }
        let next = state.exports.iter_mut().find(|(e, lease)| {
            e.state == ExportState::Queued
                || (e.state == ExportState::Running && lease == LEASE_EXPIRED)
        });
        Ok(next.map(|(export, lease)| {
            export.state = ExportState::Running;
            export.attempts += 1;
            lease.clear();
            lease.push_str(LEASE_ACTIVE);
            export.clone()
        }))
    }

    async fn complete(
        &self,
        id: i64,
        attempt: i32,
        size_bytes: i64,
        record_count: i64,
    ) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        match state
            .exports
            .iter_mut()
            .find(|(e, _)| e.id == id && e.state == ExportState::Running && e.attempts == attempt)
        {
            Some((export, _)) => {
                export.state = ExportState::Finished;
                export.size_bytes = Some(size_bytes);
                export.record_count = record_count;
                export.error_code = None;
                export.finished_at = Some(Utc::now());
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn expire(&self, finished_before: DateTime<Utc>) -> DomainResult<Vec<i64>> {
        let mut state = self.state.lock().unwrap();
        let mut expired = Vec::new();
        for (export, _) in &mut state.exports {
            if export.state == ExportState::Finished
                && export.finished_at.is_some_and(|at| at < finished_before)
            {
                export.state = ExportState::Expired;
                expired.push(export.id);
            }
        }
        Ok(expired)
    }

    async fn fail(
        &self,
        id: i64,
        attempt: i32,
        code: ErrorCode,
        retry: bool,
    ) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        match state
            .exports
            .iter_mut()
            .find(|(e, _)| e.id == id && e.state == ExportState::Running && e.attempts == attempt)
        {
            Some((export, _)) => {
                export.error_code = Some(code.as_str().into());
                if retry && export.attempts < MAX_EXPORT_ATTEMPTS {
                    export.state = ExportState::Queued;
                } else {
                    export.state = ExportState::Failed;
                    export.finished_at = Some(Utc::now());
                }
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

#[async_trait]
impl ExportArchiver for Memory {
    async fn write(&self, bundle: ExportBundle) -> DomainResult<i64> {
        let mut state = self.state.lock().unwrap();
        if !state.archive_failures.is_empty() {
            return Err(state.archive_failures.remove(0));
        }
        let size = i64::try_from(bundle.invoices.len() + bundle.movements.len()).unwrap() * 100;
        state.archives.insert(bundle.export_id, bundle);
        Ok(size)
    }

    async fn begin_movement_csv(
        &self,
        bundle: ExportBundle,
    ) -> DomainResult<Box<dyn MovementExportWriter>> {
        let mut state = self.state.lock().unwrap();
        if !state.archive_failures.is_empty() {
            return Err(state.archive_failures.remove(0));
        }
        Ok(Box::new(MemoryMovementWriter {
            memory: self.clone(),
            bundle: Some(bundle),
        }))
    }

    async fn remove_attempt(&self, export_id: i64, attempt: i32) -> DomainResult<()> {
        let mut state = self.state.lock().unwrap();
        if state
            .archives
            .get(&export_id)
            .is_some_and(|bundle| bundle.attempt == attempt)
        {
            state.archives.remove(&export_id);
        }
        Ok(())
    }

    async fn remove(&self, export_id: i64) -> DomainResult<()> {
        self.state.lock().unwrap().archives.remove(&export_id);
        Ok(())
    }

    async fn sweep_partials(&self) -> DomainResult<usize> {
        Ok(0)
    }
}

struct MemoryMovementWriter {
    memory: Memory,
    bundle: Option<ExportBundle>,
}

#[async_trait]
impl MovementExportWriter for MemoryMovementWriter {
    async fn write_page(
        &mut self,
        movements: &[BankMovement],
        bank_accounts: &[BankAccount],
    ) -> DomainResult<()> {
        let bundle = self.bundle.as_mut().expect("movement writer is active");
        bundle.movements.extend_from_slice(movements);
        for account in bank_accounts {
            if !bundle
                .bank_accounts
                .iter()
                .any(|existing| existing.id == account.id)
            {
                bundle.bank_accounts.push(account.clone());
            }
        }
        Ok(())
    }

    async fn finish(self: Box<Self>) -> DomainResult<i64> {
        let bundle = self.bundle.expect("movement writer is active");
        let size = i64::try_from(bundle.movements.len()).unwrap() * 100;
        self.memory
            .state
            .lock()
            .unwrap()
            .archives
            .insert(bundle.export_id, bundle);
        Ok(size)
    }

    async fn abort(self: Box<Self>) -> DomainResult<()> {
        Ok(())
    }
}

impl ExportQueue for Memory {
    fn wake(&self) {
        self.state.lock().unwrap().wakes += 1;
    }
}

fn client_with_count(state: &State, owner: i64, client: &Client) -> Client {
    let count = state
        .invoices
        .iter()
        .filter(|(o, invoice)| *o == owner && invoice.client_id == client.id)
        .count();
    Client {
        invoice_count: i64::try_from(count).unwrap(),
        ..client.clone()
    }
}

fn view(state: &State, owner: i64, invoice: &Invoice) -> InvoiceView {
    let client = state
        .clients
        .iter()
        .find(|(o, c)| *o == owner && c.id == invoice.client_id)
        .map(|(_, c)| c.clone())
        .expect("client of invoice");
    let attachments = state
        .attachments
        .iter()
        .filter(|(o, a)| *o == owner && a.attachment.invoice_id == invoice.id)
        .count();
    InvoiceView {
        invoice: invoice.clone(),
        client_name: client.name,
        client_document_type: client.document_type,
        client_document_number: client.document_number,
        attachment_count: i64::try_from(attachments).unwrap(),
        payment: state.payments.get(&(owner, invoice.id)).cloned(),
        recurring_invoice_id: None,
        email_sender_id: None,
        emailed_via: None,
        email_template_id: state.template_links.get(&(owner, invoice.id)).copied(),
        emailed_template: state
            .emails
            .get(&(owner, invoice.id))
            .and_then(|email| email.template_id)
            .and_then(|id| {
                state
                    .mail_templates
                    .iter()
                    .find(|(_, template)| template.id == id)
                    .map(|(_, template)| template.name.clone())
            }),
        email_cc: state
            .template_recipients
            .get(&(owner, invoice.id))
            .map(|(cc, _)| cc.clone())
            .unwrap_or_default(),
        email_bcc: state
            .template_recipients
            .get(&(owner, invoice.id))
            .map(|(_, bcc)| bcc.clone())
            .unwrap_or_default(),
        email: InvoiceEmail {
            attempt_started_at: state.attempts.get(&(owner, invoice.id)).copied(),
            claim_until: state.claims.get(&(owner, invoice.id)).copied(),
            ..state
                .emails
                .get(&(owner, invoice.id))
                .cloned()
                .unwrap_or_default()
        },
    }
}

fn invoice_from(id: i64, draft: &InvoiceDraft) -> Invoice {
    Invoice {
        id,
        direction: draft.direction,
        invoice_number: draft.invoice_number.clone(),
        supplier_reference: draft.supplier_reference.clone(),
        fiscal: draft.fiscal,
        date: draft.date,
        client_id: draft.client_id,
        notes: draft.notes.clone(),
        currency_code: draft.currency_code.clone(),
        currency_symbol: draft.currency_symbol.clone(),
        exchange_rate: draft.exchange_rate,
        exchange_rate_source: draft.exchange_rate_source.clone(),
        rate_currency_code: draft.rate_currency_code.clone(),
        rate_currency_symbol: draft.rate_currency_symbol.clone(),
        amounts_in: draft.amounts_in,
        attach_pdf: draft.attach_pdf,
        amounts_version: draft.amounts_version,
        status: InvoiceStatus::default(),
        items: draft.items.clone(),
        taxes: draft.taxes.clone(),
        withholdings: draft.withholdings.clone(),
    }
}

#[async_trait]
impl UserRepository for Memory {
    async fn find_by_id(&self, id: i64) -> DomainResult<Option<User>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .users
            .iter()
            .find(|(u, _)| u.id == id)
            .map(|(u, _)| u.clone()))
    }

    async fn find_by_username(&self, username: &str) -> DomainResult<Option<User>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .users
            .iter()
            .find(|(u, _)| u.username == username)
            .map(|(u, _)| u.clone()))
    }

    async fn find_credentials(&self, username: &str) -> DomainResult<Option<UserCredentials>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .users
            .iter()
            .find(|(u, _)| u.username == username)
            .map(|(user, hash)| UserCredentials {
                user: user.clone(),
                password_hash: hash.clone(),
            }))
    }

    async fn list(&self) -> DomainResult<Vec<User>> {
        let state = self.state.lock().unwrap();
        let mut users: Vec<User> = state.users.iter().map(|(u, _)| u.clone()).collect();
        users.sort_by(|a, b| a.username.cmp(&b.username));
        Ok(users)
    }

    async fn create(&self, record: NewUserRecord) -> DomainResult<User> {
        let mut state = self.state.lock().unwrap();
        if state
            .users
            .iter()
            .any(|(u, _)| u.username == record.username)
        {
            return Err(ErrorCode::UserUsernameTaken.into());
        }
        let user = User {
            id: state.id(),
            username: record.username,
            display_name: record.display_name,
            role: record.role,
            admin_granted: false,
            disabled_at: None,
            must_change_password: false,
            created_at: Utc::now(),
            email: None,
            email_verified: false,
            mfa_enabled: false,
            has_passkeys: false,
        };
        state.users.push((user.clone(), record.password_hash));
        Ok(user)
    }

    async fn admin_exists(&self) -> DomainResult<bool> {
        let state = self.state.lock().unwrap();
        Ok(state
            .users
            .iter()
            .any(|(u, _)| u.can_admin() && !u.is_disabled()))
    }

    async fn create_first_admin(&self, record: NewUserRecord) -> DomainResult<Option<User>> {
        let mut state = self.state.lock().unwrap();
        if state
            .users
            .iter()
            .any(|(u, _)| u.can_admin() && !u.is_disabled())
        {
            return Ok(None);
        }
        let user = User {
            id: state.id(),
            username: record.username,
            display_name: record.display_name,
            role: record.role,
            admin_granted: false,
            disabled_at: None,
            must_change_password: false,
            created_at: Utc::now(),
            email: None,
            email_verified: false,
            mfa_enabled: false,
            has_passkeys: false,
        };
        state.users.push((user.clone(), record.password_hash));
        Ok(Some(user))
    }

    async fn apply_admin_change(
        &self,
        actor_id: i64,
        target_id: i64,
        change: &AdminChange,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<User>> {
        let mut state = self.state.lock().unwrap();
        let Some(target) = state
            .users
            .iter()
            .find(|(u, _)| u.id == target_id)
            .map(|(u, _)| u.clone())
        else {
            return Ok(None);
        };
        let others = state
            .users
            .iter()
            .filter(|(u, _)| u.id != target_id && u.is_active_admin())
            .count() as i64;
        change.check(actor_id, &target, others)?;
        let (stored, hash) = state
            .users
            .iter_mut()
            .find(|(u, _)| u.id == target_id)
            .unwrap();
        match change {
            AdminChange::SetDisabled(true) => stored.disabled_at = Some(now),
            AdminChange::SetDisabled(false) => stored.disabled_at = None,
            AdminChange::SetAdminGranted(granted) => stored.admin_granted = *granted,
            AdminChange::ResetPassword { password_hash } => {
                *hash = password_hash.clone();
                stored.must_change_password = true;
            }
        }
        let updated = stored.clone();
        if change.revokes_sessions() {
            for session in &mut state.sessions {
                if session.user_id == target_id && session.revoked_at.is_none() {
                    session.revoked_at = Some(now);
                }
            }
        }
        Ok(Some(updated))
    }

    async fn change_own_password(&self, user_id: i64, password_hash: &str) -> DomainResult<()> {
        let mut state = self.state.lock().unwrap();
        if let Some((user, hash)) = state.users.iter_mut().find(|(u, _)| u.id == user_id) {
            *hash = password_hash.to_string();
            user.must_change_password = false;
        }
        Ok(())
    }
}

#[async_trait]
impl GrantRepository for Memory {
    async fn readers_of(&self, owner_id: i64) -> DomainResult<Vec<Grant>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .grants
            .iter()
            .filter(|(owner, _, _, _)| *owner == owner_id)
            .filter_map(|(_, reader, level, created_at)| {
                state
                    .users
                    .iter()
                    .find(|(u, _)| u.id == *reader)
                    .map(|(u, _)| Grant {
                        reader: u.summary(),
                        level: *level,
                        created_at: *created_at,
                    })
            })
            .collect())
    }

    async fn owners_shared_with(
        &self,
        reader_id: i64,
    ) -> DomainResult<Vec<(UserSummary, GrantLevel)>> {
        let state = self.state.lock().unwrap();
        let mut owners: Vec<(UserSummary, GrantLevel)> = state
            .grants
            .iter()
            .filter(|(_, reader, _, _)| *reader == reader_id)
            .filter_map(|(owner, _, level, _)| {
                state
                    .users
                    .iter()
                    .find(|(u, _)| u.id == *owner)
                    .map(|(u, _)| (u.summary(), *level))
            })
            .collect();
        owners.sort_by(|a, b| a.0.username.cmp(&b.0.username));
        Ok(owners)
    }

    async fn level_of(&self, owner_id: i64, reader_id: i64) -> DomainResult<Option<GrantLevel>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .grants
            .iter()
            .find(|(owner, reader, _, _)| *owner == owner_id && *reader == reader_id)
            .map(|(_, _, level, _)| *level))
    }

    async fn create(
        &self,
        owner_id: i64,
        reader: &UserSummary,
        level: GrantLevel,
    ) -> DomainResult<Grant> {
        let mut state = self.state.lock().unwrap();
        if state
            .grants
            .iter()
            .any(|(owner, r, _, _)| *owner == owner_id && *r == reader.id)
        {
            return Err(ErrorCode::GrantDuplicated.into());
        }
        let created_at = Utc::now();
        state.grants.push((owner_id, reader.id, level, created_at));
        Ok(Grant {
            reader: reader.clone(),
            level,
            created_at,
        })
    }

    async fn set_level(
        &self,
        owner_id: i64,
        reader_id: i64,
        level: GrantLevel,
    ) -> DomainResult<Option<Grant>> {
        let mut state = self.state.lock().unwrap();
        let Some(entry) = state
            .grants
            .iter_mut()
            .find(|(owner, reader, _, _)| *owner == owner_id && *reader == reader_id)
        else {
            return Ok(None);
        };
        entry.2 = level;
        let created_at = entry.3;
        Ok(state
            .users
            .iter()
            .find(|(u, _)| u.id == reader_id)
            .map(|(u, _)| Grant {
                reader: u.summary(),
                level,
                created_at,
            }))
    }

    async fn delete(&self, owner_id: i64, reader_id: i64) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let before = state.grants.len();
        state
            .grants
            .retain(|(owner, reader, _, _)| !(*owner == owner_id && *reader == reader_id));
        Ok(state.grants.len() < before)
    }
}

#[async_trait]
impl ClientRepository for Memory {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<Client>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .clients
            .iter()
            .filter(|(o, _)| *o == owner_id)
            .map(|(_, c)| client_with_count(&state, owner_id, c))
            .collect())
    }

    async fn find_many(&self, owner_id: i64, ids: &[i64]) -> DomainResult<Vec<Client>> {
        self.record("clients.find_many");
        let state = self.state.lock().unwrap();
        Ok(state
            .clients
            .iter()
            .filter(|(o, c)| *o == owner_id && ids.contains(&c.id))
            .map(|(_, c)| client_with_count(&state, owner_id, c))
            .collect())
    }

    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<Client>> {
        self.record("clients.find");
        let state = self.state.lock().unwrap();
        Ok(state
            .clients
            .iter()
            .find(|(o, c)| *o == owner_id && c.id == id)
            .map(|(_, c)| client_with_count(&state, owner_id, c)))
    }

    async fn document_exists(
        &self,
        owner_id: i64,
        document_type: &str,
        document_number: &str,
        exclude_id: Option<i64>,
    ) -> DomainResult<bool> {
        let state = self.state.lock().unwrap();
        Ok(state.clients.iter().any(|(o, c)| {
            *o == owner_id
                && c.document_type == document_type
                && c.document_number == document_number
                && Some(c.id) != exclude_id
        }))
    }

    async fn create(&self, owner_id: i64, draft: &ClientDraft) -> DomainResult<Client> {
        let mut state = self.state.lock().unwrap();
        let client = Client {
            id: state.id(),
            name: draft.name.clone(),
            document_type: draft.document_type.clone(),
            document_number: draft.document_number.clone(),
            email: draft.email.clone(),
            billing_email: draft.billing_email.clone(),
            phone: draft.phone.clone(),
            address: draft.address.clone(),
            city: draft.city.clone(),
            invoice_count: 0,
        };
        state.clients.push((owner_id, client.clone()));
        Ok(client)
    }

    async fn update(
        &self,
        owner_id: i64,
        id: i64,
        draft: &ClientDraft,
    ) -> DomainResult<Option<Client>> {
        let mut state = self.state.lock().unwrap();
        let Some(position) = state
            .clients
            .iter()
            .position(|(o, c)| *o == owner_id && c.id == id)
        else {
            return Ok(None);
        };
        let client = Client {
            id,
            name: draft.name.clone(),
            document_type: draft.document_type.clone(),
            document_number: draft.document_number.clone(),
            email: draft.email.clone(),
            billing_email: draft.billing_email.clone(),
            phone: draft.phone.clone(),
            address: draft.address.clone(),
            city: draft.city.clone(),
            invoice_count: 0,
        };
        state.clients[position] = (owner_id, client.clone());
        Ok(Some(client_with_count(&state, owner_id, &client)))
    }

    async fn invoice_count(&self, owner_id: i64, id: i64) -> DomainResult<i64> {
        let state = self.state.lock().unwrap();
        Ok(i64::try_from(
            state
                .invoices
                .iter()
                .filter(|(o, invoice)| *o == owner_id && invoice.client_id == id)
                .count(),
        )
        .unwrap())
    }

    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let before = state.clients.len();
        state
            .clients
            .retain(|(o, c)| !(*o == owner_id && c.id == id));
        Ok(state.clients.len() < before)
    }
}

#[async_trait]
impl TaxRepository for Memory {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<Tax>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .taxes
            .iter()
            .filter(|(o, _)| *o == owner_id)
            .map(|(_, t)| t.clone())
            .collect())
    }

    async fn exists(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        let state = self.state.lock().unwrap();
        Ok(state
            .taxes
            .iter()
            .any(|(o, t)| *o == owner_id && t.id == id))
    }

    async fn name_exists(
        &self,
        owner_id: i64,
        name: &str,
        exclude_id: Option<i64>,
    ) -> DomainResult<bool> {
        let state = self.state.lock().unwrap();
        Ok(state.taxes.iter().any(|(o, t)| {
            *o == owner_id
                && t.name.to_lowercase() == name.to_lowercase()
                && Some(t.id) != exclude_id
        }))
    }

    async fn create(&self, owner_id: i64, draft: &TaxDraft) -> DomainResult<Tax> {
        let mut state = self.state.lock().unwrap();
        let tax = Tax {
            id: state.id(),
            name: draft.name.clone(),
            rate: draft.rate,
            is_default: draft.is_default,
            active: draft.active,
            invoice_count: 0,
        };
        state.taxes.push((owner_id, tax.clone()));
        Ok(tax)
    }

    async fn update(&self, owner_id: i64, id: i64, draft: &TaxDraft) -> DomainResult<Option<Tax>> {
        let mut state = self.state.lock().unwrap();
        let Some(position) = state
            .taxes
            .iter()
            .position(|(o, t)| *o == owner_id && t.id == id)
        else {
            return Ok(None);
        };
        let tax = Tax {
            id,
            name: draft.name.clone(),
            rate: draft.rate,
            is_default: draft.is_default,
            active: draft.active,
            invoice_count: 0,
        };
        state.taxes[position] = (owner_id, tax.clone());
        Ok(Some(tax))
    }

    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let before = state.taxes.len();
        state.taxes.retain(|(o, t)| !(*o == owner_id && t.id == id));
        Ok(state.taxes.len() < before)
    }
}

#[async_trait]
impl WithholdingRepository for Memory {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<Withholding>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .withholdings
            .iter()
            .filter(|(o, _)| *o == owner_id)
            .map(|(_, t)| t.clone())
            .collect())
    }

    async fn exists(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        let state = self.state.lock().unwrap();
        Ok(state
            .withholdings
            .iter()
            .any(|(o, t)| *o == owner_id && t.id == id))
    }

    async fn name_exists(
        &self,
        owner_id: i64,
        name: &str,
        exclude_id: Option<i64>,
    ) -> DomainResult<bool> {
        let state = self.state.lock().unwrap();
        Ok(state.withholdings.iter().any(|(o, t)| {
            *o == owner_id
                && t.name.to_lowercase() == name.to_lowercase()
                && Some(t.id) != exclude_id
        }))
    }

    async fn create(&self, owner_id: i64, draft: &WithholdingDraft) -> DomainResult<Withholding> {
        let mut state = self.state.lock().unwrap();
        let withholding = Withholding {
            id: state.id(),
            name: draft.name.clone(),
            rate: draft.rate,
            base: draft.base,
            base_tax_id: draft.base_tax_id,
            subtrahend: draft.subtrahend,
            subtrahend_currency_code: draft.subtrahend_currency_code.clone(),
            subtrahend_currency_symbol: draft.subtrahend_currency_symbol.clone(),
            subtrahend_kind: draft.subtrahend_kind,
            subtrahend_factor: draft.subtrahend_factor,
            is_default: draft.is_default,
            active: draft.active,
            invoice_count: 0,
        };
        state.withholdings.push((owner_id, withholding.clone()));
        Ok(withholding)
    }

    async fn update(
        &self,
        owner_id: i64,
        id: i64,
        draft: &WithholdingDraft,
    ) -> DomainResult<Option<Withholding>> {
        let mut state = self.state.lock().unwrap();
        let Some(position) = state
            .withholdings
            .iter()
            .position(|(o, t)| *o == owner_id && t.id == id)
        else {
            return Ok(None);
        };
        let withholding = Withholding {
            id,
            name: draft.name.clone(),
            rate: draft.rate,
            base: draft.base,
            base_tax_id: draft.base_tax_id,
            subtrahend: draft.subtrahend,
            subtrahend_currency_code: draft.subtrahend_currency_code.clone(),
            subtrahend_currency_symbol: draft.subtrahend_currency_symbol.clone(),
            subtrahend_kind: draft.subtrahend_kind,
            subtrahend_factor: draft.subtrahend_factor,
            is_default: draft.is_default,
            active: draft.active,
            invoice_count: 0,
        };
        state.withholdings[position] = (owner_id, withholding.clone());
        Ok(Some(withholding))
    }

    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let before = state.withholdings.len();
        state
            .withholdings
            .retain(|(o, t)| !(*o == owner_id && t.id == id));
        Ok(state.withholdings.len() < before)
    }
}

#[async_trait]
impl InvoiceRepository for Memory {
    async fn record_email(
        &self,
        owner_id: i64,
        id: i64,
        email: &InvoiceEmail,
        message_may_have_left: bool,
    ) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        if state.record_email_failures > 0 {
            state.record_email_failures -= 1;
            return Err(Failure::internal("the outcome could not be stored"));
        }
        if !state
            .invoices
            .iter()
            .any(|(o, i)| *o == owner_id && i.id == id)
        {
            return Ok(false);
        }
        if state
            .emails
            .get(&(owner_id, id))
            .is_some_and(|stored| stored.emailed_at.is_some())
        {
            return Ok(false);
        }
        state.emails.insert((owner_id, id), email.clone());
        state.claims.remove(&(owner_id, id));
        if !message_may_have_left {
            state.attempts.remove(&(owner_id, id));
        }
        Ok(true)
    }

    async fn claim_email(
        &self,
        owner_id: i64,
        id: i64,
        now: DateTime<Utc>,
        until: DateTime<Utc>,
        confirm_resend: bool,
    ) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        if !state
            .invoices
            .iter()
            .any(|(o, i)| *o == owner_id && i.id == id)
            || state
                .emails
                .get(&(owner_id, id))
                .is_some_and(|stored| stored.emailed_at.is_some())
            || state
                .claims
                .get(&(owner_id, id))
                .is_some_and(|lapses| *lapses >= now)
            || (!confirm_resend && state.attempts.contains_key(&(owner_id, id)))
        {
            return Ok(false);
        }
        state.claims.insert((owner_id, id), until);
        state.attempts.insert((owner_id, id), now);
        Ok(true)
    }

    async fn release_email_claim(&self, owner_id: i64, id: i64) -> DomainResult<()> {
        let mut state = self.state.lock().unwrap();
        state.claims.remove(&(owner_id, id));
        state.attempts.remove(&(owner_id, id));
        Ok(())
    }

    async fn list(&self, owner_id: i64, filter: &InvoiceFilter) -> DomainResult<Vec<InvoiceView>> {
        let state = self.state.lock().unwrap();
        let mut found: Vec<InvoiceView> = state
            .invoices
            .iter()
            .filter(|(o, _)| *o == owner_id)
            .filter(|(_, invoice)| invoice.direction == filter.direction)
            .filter(|(_, invoice)| {
                filter.number.as_ref().is_none_or(|number| {
                    invoice.invoice_number.contains(number.as_str())
                        || invoice
                            .supplier_reference
                            .as_ref()
                            .is_some_and(|reference| reference.contains(number.as_str()))
                })
            })
            .map(|(_, invoice)| view(&state, owner_id, invoice))
            .collect();
        found.sort_by_key(|view| std::cmp::Reverse((view.invoice.date, view.invoice.id)));
        Ok(found)
    }

    async fn list_entries(
        &self,
        owner_id: i64,
        filter: &InvoiceFilter,
    ) -> DomainResult<Vec<InvoiceEntry>> {
        self.record("invoices.list_entries");
        Ok(InvoiceRepository::list(self, owner_id, filter)
            .await?
            .into_iter()
            .map(|view| InvoiceEntry {
                client_name: view.client_name,
                invoice: view.invoice,
            })
            .collect())
    }

    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<InvoiceView>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .invoices
            .iter()
            .find(|(o, invoice)| *o == owner_id && invoice.id == id)
            .map(|(_, invoice)| view(&state, owner_id, invoice)))
    }

    async fn directions_of(
        &self,
        owner_id: i64,
        ids: &[i64],
    ) -> DomainResult<HashMap<i64, InvoiceDirection>> {
        self.record("invoices.directions_of");
        let state = self.state.lock().unwrap();
        Ok(state
            .invoices
            .iter()
            .filter(|(o, invoice)| *o == owner_id && ids.contains(&invoice.id))
            .map(|(_, invoice)| (invoice.id, invoice.direction))
            .collect())
    }

    async fn find_many(&self, owner_id: i64, ids: &[i64]) -> DomainResult<Vec<InvoiceView>> {
        self.record("invoices.find_many");
        let state = self.state.lock().unwrap();
        Ok(state
            .invoices
            .iter()
            .filter(|(o, invoice)| *o == owner_id && ids.contains(&invoice.id))
            .map(|(_, invoice)| view(&state, owner_id, invoice))
            .collect())
    }

    async fn exists(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        let state = self.state.lock().unwrap();
        Ok(state
            .invoices
            .iter()
            .any(|(o, invoice)| *o == owner_id && invoice.id == id))
    }

    async fn next_sequence_value(
        &self,
        owner_id: i64,
        direction: InvoiceDirection,
        fiscal: bool,
    ) -> DomainResult<i64> {
        let state = self.state.lock().unwrap();
        Ok(state.sequence_peek(owner_id, direction, fiscal) + 1)
    }

    async fn last_exchange_rate(
        &self,
        owner_id: i64,
        direction: InvoiceDirection,
        currency_code: &str,
        rate_currency_code: &str,
    ) -> DomainResult<Option<f64>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .invoices
            .iter()
            .filter(|(o, invoice)| {
                *o == owner_id
                    && invoice.direction == direction
                    && invoice.currency_code.eq_ignore_ascii_case(currency_code)
                    && invoice
                        .rate_currency_code
                        .eq_ignore_ascii_case(rate_currency_code)
            })
            .max_by_key(|(_, invoice)| (invoice.date, invoice.id))
            .map(|(_, invoice)| invoice.exchange_rate))
    }

    async fn supplier_reference_exists(
        &self,
        owner_id: i64,
        client_id: i64,
        reference: &str,
        exclude_id: Option<i64>,
    ) -> DomainResult<bool> {
        let state = self.state.lock().unwrap();
        Ok(state.invoices.iter().any(|(o, invoice)| {
            *o == owner_id
                && invoice.direction == InvoiceDirection::Received
                && invoice.client_id == client_id
                && invoice.supplier_reference.as_deref() == Some(reference)
                && Some(invoice.id) != exclude_id
        }))
    }

    async fn create(&self, owner_id: i64, draft: &InvoiceDraft) -> DomainResult<i64> {
        let mut state = self.state.lock().unwrap();
        let id = state.id();
        let mut invoice = invoice_from(id, draft);
        let value = state.sequence_peek(owner_id, draft.direction, draft.fiscal) + 1;
        state
            .sequences
            .insert((owner_id, draft.direction, draft.fiscal), value);
        invoice.invoice_number = format_invoice_number(draft.fiscal, value);
        state.invoices.push((owner_id, invoice));
        Ok(id)
    }

    async fn update(&self, owner_id: i64, id: i64, draft: &InvoiceDraft) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let Some(position) = state
            .invoices
            .iter()
            .position(|(o, i)| *o == owner_id && i.id == id)
        else {
            return Ok(false);
        };
        let status = state.invoices[position].1.status;
        let direction = state.invoices[position].1.direction;
        let fiscal = state.invoices[position].1.fiscal;
        let invoice_number = state.invoices[position].1.invoice_number.clone();
        state.invoices[position] = (
            owner_id,
            Invoice {
                status,
                direction,
                fiscal,
                invoice_number,
                ..invoice_from(id, draft)
            },
        );
        Ok(true)
    }

    async fn set_status(
        &self,
        owner_id: i64,
        id: i64,
        status: InvoiceStatus,
    ) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        match state
            .invoices
            .iter_mut()
            .find(|(o, i)| *o == owner_id && i.id == id)
        {
            Some((_, invoice)) => {
                invoice.status = status;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<Option<Vec<String>>> {
        let mut state = self.state.lock().unwrap();
        let before = state.invoices.len();
        state
            .invoices
            .retain(|(o, i)| !(*o == owner_id && i.id == id));
        if state.invoices.len() == before {
            return Ok(None);
        }
        let names: Vec<String> = state
            .attachments
            .iter()
            .filter(|(o, a)| *o == owner_id && a.attachment.invoice_id == id)
            .map(|(_, a)| a.stored_name.clone())
            .collect();
        state
            .attachments
            .retain(|(o, a)| !(*o == owner_id && a.attachment.invoice_id == id));
        Ok(Some(names))
    }
}

#[async_trait]
impl AttachmentRepository for Memory {
    async fn list_stored_many(
        &self,
        owner_id: i64,
        invoice_ids: &[i64],
    ) -> DomainResult<HashMap<i64, Vec<StoredAttachment>>> {
        self.record("attachments.list_stored_many");
        let state = self.state.lock().unwrap();
        let mut grouped: HashMap<i64, Vec<StoredAttachment>> = HashMap::new();
        for (_, stored) in state
            .attachments
            .iter()
            .filter(|(o, a)| *o == owner_id && invoice_ids.contains(&a.attachment.invoice_id))
        {
            grouped
                .entry(stored.attachment.invoice_id)
                .or_default()
                .push(stored.clone());
        }
        Ok(grouped)
    }

    async fn list_stored(
        &self,
        owner_id: i64,
        invoice_id: i64,
    ) -> DomainResult<Vec<StoredAttachment>> {
        self.record("attachments.list_stored");
        let state = self.state.lock().unwrap();
        Ok(state
            .attachments
            .iter()
            .filter(|(o, a)| *o == owner_id && a.attachment.invoice_id == invoice_id)
            .map(|(_, a)| a.clone())
            .collect())
    }

    async fn list(&self, owner_id: i64, invoice_id: i64) -> DomainResult<Vec<Attachment>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .attachments
            .iter()
            .filter(|(o, a)| *o == owner_id && a.attachment.invoice_id == invoice_id)
            .map(|(_, a)| a.attachment.clone())
            .collect())
    }

    async fn find(
        &self,
        owner_id: i64,
        invoice_id: i64,
        id: i64,
    ) -> DomainResult<Option<StoredAttachment>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .attachments
            .iter()
            .find(|(o, a)| {
                *o == owner_id && a.attachment.invoice_id == invoice_id && a.attachment.id == id
            })
            .map(|(_, a)| a.clone()))
    }

    async fn create(
        &self,
        owner_id: i64,
        invoice_id: i64,
        attachment: &NewAttachment,
    ) -> DomainResult<Attachment> {
        let mut state = self.state.lock().unwrap();
        let created = Attachment {
            id: state.id(),
            invoice_id,
            file_name: attachment.file_name.clone(),
            content_type: attachment.content_type.clone(),
            size_bytes: attachment.size_bytes,
            send_by_email: false,
            created_at: Utc::now(),
        };
        state.attachments.push((
            owner_id,
            StoredAttachment {
                attachment: created.clone(),
                stored_name: attachment.stored_name.clone(),
            },
        ));
        Ok(created)
    }

    async fn set_send_by_email(
        &self,
        owner_id: i64,
        invoice_id: i64,
        id: i64,
        send_by_email: bool,
    ) -> DomainResult<Option<Attachment>> {
        let mut state = self.state.lock().unwrap();
        Ok(state
            .attachments
            .iter_mut()
            .find(|(o, a)| {
                *o == owner_id && a.attachment.invoice_id == invoice_id && a.attachment.id == id
            })
            .map(|(_, a)| {
                a.attachment.send_by_email = send_by_email;
                a.attachment.clone()
            }))
    }

    async fn delete(
        &self,
        owner_id: i64,
        invoice_id: i64,
        id: i64,
    ) -> DomainResult<Option<String>> {
        let mut state = self.state.lock().unwrap();
        let Some(position) = state.attachments.iter().position(|(o, a)| {
            *o == owner_id && a.attachment.invoice_id == invoice_id && a.attachment.id == id
        }) else {
            return Ok(None);
        };
        let (_, removed) = state.attachments.remove(position);
        Ok(Some(removed.stored_name))
    }
}

#[async_trait]
impl SettingsRepository for Memory {
    async fn find(&self, owner_id: i64) -> DomainResult<Option<Settings>> {
        Ok(self.state.lock().unwrap().settings.get(&owner_id).cloned())
    }

    async fn save(&self, owner_id: i64, settings: &Settings) -> DomainResult<Settings> {
        self.state
            .lock()
            .unwrap()
            .settings
            .insert(owner_id, settings.clone());
        Ok(settings.clone())
    }
}

#[async_trait]
impl FileStorage for Memory {
    async fn save(&self, bytes: &[u8]) -> DomainResult<String> {
        let mut state = self.state.lock().unwrap();
        let name = format!("{STORED_PREFIX}{}", state.id());
        state.files.insert(name.clone(), bytes.to_vec());
        Ok(name)
    }

    async fn read(&self, stored_name: &str) -> DomainResult<Vec<u8>> {
        self.state
            .lock()
            .unwrap()
            .files
            .get(stored_name)
            .cloned()
            .ok_or(Failure::new(ErrorCode::AttachmentNotFound))
    }

    async fn delete(&self, stored_name: &str) -> DomainResult<()> {
        self.state.lock().unwrap().files.remove(stored_name);
        Ok(())
    }
}

impl PasswordHasher for Memory {
    fn hash(&self, password: &str) -> DomainResult<String> {
        Ok(format!("{HASH_PREFIX}{password}"))
    }

    fn verify(&self, password: &str, hash: &str) -> bool {
        hash == format!("{HASH_PREFIX}{password}")
    }
}

impl TokenService for Memory {
    fn issue(&self, user_id: i64, session_id: i64) -> DomainResult<IssuedToken> {
        Ok(IssuedToken {
            token: format!("{TOKEN_PREFIX}{user_id}-{session_id}"),
            expires_at: Utc::now(),
        })
    }

    fn verify(&self, token: &str) -> DomainResult<TokenClaims> {
        token
            .strip_prefix(TOKEN_PREFIX)
            .and_then(|rest| rest.split_once('-'))
            .and_then(|(user, session)| {
                Some(TokenClaims {
                    user_id: user.parse().ok()?,
                    session_id: session.parse().ok()?,
                })
            })
            .ok_or(Failure::new(ErrorCode::AuthTokenInvalid))
    }

    fn verify_ignoring_expiry(&self, token: &str) -> DomainResult<TokenClaims> {
        TokenService::verify(self, token)
    }

    fn issue_mfa(&self, user_id: i64) -> DomainResult<IssuedToken> {
        Ok(IssuedToken {
            token: format!("mfa-{user_id}"),
            expires_at: Utc::now() + chrono::Duration::minutes(5),
        })
    }

    fn verify_mfa(&self, token: &str) -> DomainResult<MfaTokenClaims> {
        token
            .strip_prefix("mfa-")
            .and_then(|id| id.parse().ok())
            .map(|user_id| MfaTokenClaims {
                user_id,
                token_id: token.to_string(),
            })
            .ok_or(Failure::new(ErrorCode::MfaTokenInvalid))
    }

    fn new_email_code(&self) -> DomainResult<String> {
        let mut state = self.state.lock().unwrap();
        state.refresh_counter += 1;
        Ok(format!("{:06}", 100_000 + state.refresh_counter))
    }

    fn hash_email_code(&self, user_id: i64, purpose: EmailPurpose, code: &str) -> String {
        format!("code:{user_id}:{}:{code}", purpose.as_str())
    }

    fn new_refresh_token(&self) -> DomainResult<String> {
        let mut state = self.state.lock().unwrap();
        state.refresh_counter += 1;
        Ok(format!("refresh-{}", state.refresh_counter))
    }

    fn hash_refresh_token(&self, token: &str) -> String {
        format!("sha:{token}")
    }
}

#[async_trait]
impl SessionRepository for Memory {
    async fn create(&self, session: NewSession) -> DomainResult<StoredSession> {
        let mut state = self.state.lock().unwrap();
        let stored = StoredSession {
            id: state.id(),
            user_id: session.user_id,
            refresh_token_hash: session.refresh_token_hash,
            expires_at: session.expires_at,
            revoked_at: None,
        };
        state.sessions.push(stored.clone());
        Ok(stored)
    }

    async fn find(&self, id: i64) -> DomainResult<Option<StoredSession>> {
        let state = self.state.lock().unwrap();
        Ok(state.sessions.iter().find(|s| s.id == id).cloned())
    }

    async fn find_active_user(
        &self,
        id: i64,
        user_id: i64,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<User>> {
        let state = self.state.lock().unwrap();
        let active = state
            .sessions
            .iter()
            .any(|s| s.id == id && s.user_id == user_id && s.is_active(now));
        Ok(state
            .users
            .iter()
            .find(|(user, _)| active && user.id == user_id)
            .map(|(user, _)| user.clone()))
    }

    async fn rotate(
        &self,
        id: i64,
        current_hash: &str,
        new_hash: &str,
        now: DateTime<Utc>,
    ) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        match state
            .sessions
            .iter_mut()
            .find(|s| s.id == id && s.refresh_token_hash == current_hash && s.is_active(now))
        {
            Some(session) => {
                session.refresh_token_hash = new_hash.to_string();
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn revoke(&self, id: i64, user_id: i64, now: DateTime<Utc>) -> DomainResult<()> {
        let mut state = self.state.lock().unwrap();
        for session in &mut state.sessions {
            if session.id == id && session.user_id == user_id && session.revoked_at.is_none() {
                session.revoked_at = Some(now);
            }
        }
        Ok(())
    }

    async fn revoke_all(
        &self,
        user_id: i64,
        keep: Option<i64>,
        now: DateTime<Utc>,
    ) -> DomainResult<()> {
        let mut state = self.state.lock().unwrap();
        for session in &mut state.sessions {
            if session.user_id == user_id
                && session.revoked_at.is_none()
                && Some(session.id) != keep
            {
                session.revoked_at = Some(now);
            }
        }
        Ok(())
    }
}

impl Memory {
    /// Records the bank movement that settled an invoice, as the view reports it.
    #[allow(dead_code)]
    pub fn set_payment(&self, owner_id: i64, invoice_id: i64, payment: InvoicePayment) {
        self.state
            .lock()
            .unwrap()
            .payments
            .insert((owner_id, invoice_id), payment);
    }

    pub fn active_sessions_of(&self, user_id: i64) -> usize {
        let state = self.state.lock().unwrap();
        state
            .sessions
            .iter()
            .filter(|s| s.user_id == user_id && s.revoked_at.is_none())
            .count()
    }
}

pub struct FakeUpload {
    files: Vec<DomainResult<UploadedFile>>,
}

impl FakeUpload {
    pub fn new(files: Vec<DomainResult<UploadedFile>>) -> Self {
        Self { files }
    }
}

#[async_trait]
impl UploadSource for FakeUpload {
    async fn next_file(&mut self) -> DomainResult<Option<UploadedFile>> {
        if self.files.is_empty() {
            return Ok(None);
        }
        self.files.remove(0).map(Some)
    }
}

#[async_trait]
impl SecurityRepository for Memory {
    async fn find(&self, user_id: i64) -> DomainResult<SecurityRecord> {
        let state = self.state.lock().unwrap();
        Ok(state.security.get(&user_id).cloned().unwrap_or_default())
    }

    async fn set_email(&self, user_id: i64, email: &str) -> DomainResult<()> {
        let mut state = self.state.lock().unwrap();
        let record = state.security.entry(user_id).or_default();
        record.email = Some(email.to_string());
        record.email_verified = false;
        record.mfa_pending_secret = None;
        sync_user(&mut state, user_id);
        Ok(())
    }

    async fn mark_email_verified(
        &self,
        user_id: i64,
        email: &str,
        _now: DateTime<Utc>,
    ) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        if state.security.iter().any(|(id, record)| {
            *id != user_id && record.email_verified && record.email.as_deref() == Some(email)
        }) {
            return Err(ErrorCode::EmailTaken.into());
        }
        let record = state.security.entry(user_id).or_default();
        if record.email.as_deref() != Some(email) {
            return Ok(false);
        }
        record.email_verified = true;
        sync_user(&mut state, user_id);
        Ok(true)
    }

    async fn set_pending_secret(&self, user_id: i64, sealed: &[u8]) -> DomainResult<()> {
        let mut state = self.state.lock().unwrap();
        state
            .security
            .entry(user_id)
            .or_default()
            .mfa_pending_secret = Some(sealed.to_vec());
        Ok(())
    }

    async fn enable_mfa(&self, user_id: i64, step: i64, _now: DateTime<Utc>) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let record = state.security.entry(user_id).or_default();
        let Some(pending) = record.mfa_pending_secret.take() else {
            return Ok(false);
        };
        record.mfa_secret = Some(pending);
        record.mfa_enabled = true;
        record.mfa_last_step = Some(step);
        sync_user(&mut state, user_id);
        Ok(true)
    }

    async fn disable_mfa(&self, user_id: i64) -> DomainResult<()> {
        let mut state = self.state.lock().unwrap();
        let record = state.security.entry(user_id).or_default();
        record.mfa_secret = None;
        record.mfa_pending_secret = None;
        record.mfa_enabled = false;
        record.mfa_last_step = None;
        sync_user(&mut state, user_id);
        Ok(())
    }

    async fn claim_step(&self, user_id: i64, step: i64) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let record = state.security.entry(user_id).or_default();
        if record.mfa_last_step.is_some_and(|last| last >= step) {
            return Ok(false);
        }
        record.mfa_last_step = Some(step);
        Ok(true)
    }
}

fn sync_user(state: &mut State, user_id: i64) {
    let record = state.security.get(&user_id).cloned().unwrap_or_default();
    if let Some((user, _)) = state.users.iter_mut().find(|(user, _)| user.id == user_id) {
        user.email = record.email;
        user.email_verified = record.email_verified;
        user.mfa_enabled = record.mfa_enabled;
    }
}

#[async_trait]
impl EmailCodeRepository for Memory {
    async fn issue(&self, code: NewEmailCode) -> DomainResult<()> {
        let mut state = self.state.lock().unwrap();
        for (_, stored, _, used) in &mut state.codes {
            if stored.user_id == code.user_id && stored.purpose == code.purpose {
                *used = true;
            }
        }
        let id = state.id();
        state.codes.push((id, code, 0, false));
        Ok(())
    }

    async fn take_attempt(
        &self,
        user_id: i64,
        purpose: EmailPurpose,
        now: DateTime<Utc>,
        max_attempts: i32,
    ) -> DomainResult<Option<StoredEmailCode>> {
        let mut state = self.state.lock().unwrap();
        Ok(state
            .codes
            .iter_mut()
            .rev()
            .find(|(_, code, attempts, used)| {
                code.user_id == user_id
                    && code.purpose == purpose
                    && !*used
                    && code.expires_at > now
                    && *attempts < max_attempts
            })
            .map(|(id, code, attempts, _)| {
                *attempts += 1;
                StoredEmailCode {
                    id: *id,
                    code_hash: code.code_hash.clone(),
                    target_email: code.target_email.clone(),
                }
            }))
    }

    async fn consume(&self, id: i64, _now: DateTime<Utc>) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        match state.codes.iter_mut().find(|(code_id, ..)| *code_id == id) {
            Some((_, _, _, used)) if !*used => {
                *used = true;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

#[async_trait]
impl Mailer for Memory {
    fn available(&self) -> bool {
        !self.state.lock().unwrap().mailer_off
    }

    async fn send(&self, message: EmailMessage) -> DomainResult<()> {
        let mut state = self.state.lock().unwrap();
        if !state.mail_failures.is_empty() {
            return Err(state.mail_failures.remove(0));
        }
        state.mails.push(message);
        Ok(())
    }

    async fn send_with_known_outcome(&self, message: EmailMessage) -> DomainResult<()> {
        self.state.lock().unwrap().checked_mails += 1;
        self.send(message).await
    }
}

/// In-memory backup repository, archiver, file store and queue in one.
#[derive(Clone, Default)]
pub struct FakeBackups {
    state: Arc<Mutex<BackupState>>,
}

#[derive(Default)]
struct BackupState {
    next_id: i64,
    settings: BackupSettings,
    backups: Vec<Backup>,
    leases: HashMap<i64, DateTime<Utc>>,
    /// Final files on "disk".
    files: std::collections::HashSet<String>,
    /// Ids that have a temporary file on "disk".
    temps: std::collections::HashSet<i64>,
    archive_failure: Option<Failure>,
    disable_while_archiving: bool,
    archive_calls: usize,
    wakes: usize,
    archive_delay: Option<std::time::Duration>,
    lease_renewals: Vec<DateTime<Utc>>,
    /// Final files whose removal fails.
    stuck_files: std::collections::HashSet<String>,
}

impl FakeBackups {
    pub fn repository(&self) -> Arc<dyn BackupRepository> {
        Arc::new(self.clone())
    }

    pub fn files(&self) -> Arc<dyn BackupFiles> {
        Arc::new(self.clone())
    }

    pub fn archiver(&self) -> Arc<dyn BackupArchiver> {
        Arc::new(self.clone())
    }

    pub fn queue(&self) -> Arc<dyn BackupQueue> {
        Arc::new(self.clone())
    }

    pub fn set_settings(&self, schedule: BackupSchedule, next_run_at: Option<DateTime<Utc>>) {
        self.state.lock().unwrap().settings = BackupSettings {
            schedule,
            next_run_at,
        };
    }

    /// Makes the archiver take this long, to exercise the lease heartbeat.
    pub fn set_archive_delay(&self, delay: std::time::Duration) {
        self.state.lock().unwrap().archive_delay = Some(delay);
    }

    /// Makes removing this final file fail.
    pub fn fail_removing(&self, file_name: &str) {
        self.state
            .lock()
            .unwrap()
            .stuck_files
            .insert(file_name.to_string());
    }

    /// Every lease end the heartbeat stored, in order.
    pub fn lease_renewals(&self) -> Vec<DateTime<Utc>> {
        self.state.lock().unwrap().lease_renewals.clone()
    }

    pub fn current_settings(&self) -> BackupSettings {
        self.state.lock().unwrap().settings
    }

    /// Adds a finished (or any-status) backup and, when it has a file, the
    /// file.
    pub fn seed(
        &self,
        kind: BackupKind,
        status: BackupStatus,
        created_at: DateTime<Utc>,
    ) -> Backup {
        let mut state = self.state.lock().unwrap();
        state.next_id += 1;
        let id = state.next_id;
        let file_name = (status == BackupStatus::Succeeded).then(|| format!("seed-{id}.tar.gz"));
        if let Some(name) = &file_name {
            state.files.insert(name.clone());
        }
        let backup = Backup {
            id,
            kind,
            status,
            file_name,
            size_bytes: None,
            sha256: None,
            error: None,
            created_by: None,
            created_at,
            started_at: None,
            finished_at: None,
        };
        state.backups.push(backup.clone());
        backup
    }

    /// Makes a running backup's lease end at `until`.
    pub fn set_lease(&self, id: i64, until: DateTime<Utc>) {
        self.state.lock().unwrap().leases.insert(id, until);
        self.state.lock().unwrap().temps.insert(id);
    }

    pub fn fail_next_archive(&self, failure: Failure) {
        self.state.lock().unwrap().archive_failure = Some(failure);
    }

    pub fn disable_while_archiving(&self) {
        self.state.lock().unwrap().disable_while_archiving = true;
    }

    pub fn backups(&self) -> Vec<Backup> {
        self.state.lock().unwrap().backups.clone()
    }

    pub fn backup(&self, id: i64) -> Option<Backup> {
        self.backups().into_iter().find(|backup| backup.id == id)
    }

    pub fn has_file(&self, name: &str) -> bool {
        self.state.lock().unwrap().files.contains(name)
    }

    pub fn file_count(&self) -> usize {
        self.state.lock().unwrap().files.len()
    }

    pub fn temp_count(&self) -> usize {
        self.state.lock().unwrap().temps.len()
    }

    pub fn archive_calls(&self) -> usize {
        self.state.lock().unwrap().archive_calls
    }

    pub fn wakes(&self) -> usize {
        self.state.lock().unwrap().wakes
    }
}

fn running(
    state: &mut BackupState,
    kind: BackupKind,
    now: DateTime<Utc>,
    lease: DateTime<Utc>,
) -> Backup {
    state.next_id += 1;
    let backup = Backup {
        id: state.next_id,
        kind,
        status: BackupStatus::Running,
        file_name: None,
        size_bytes: None,
        sha256: None,
        error: None,
        created_by: None,
        created_at: now,
        started_at: Some(now),
        finished_at: None,
    };
    state.leases.insert(backup.id, lease);
    state.backups.push(backup.clone());
    backup
}

#[async_trait]
impl BackupRepository for FakeBackups {
    async fn settings(&self) -> DomainResult<BackupSettings> {
        Ok(self.state.lock().unwrap().settings)
    }

    async fn save_settings(
        &self,
        schedule: &BackupSchedule,
        next_run_at: Option<DateTime<Utc>>,
    ) -> DomainResult<BackupSettings> {
        let mut state = self.state.lock().unwrap();
        state.settings = BackupSettings {
            schedule: *schedule,
            next_run_at,
        };
        Ok(state.settings)
    }

    async fn update_schedule(
        &self,
        schedule: &BackupSchedule,
        now: DateTime<Utc>,
    ) -> DomainResult<BackupSettings> {
        let mut state = self.state.lock().unwrap();
        let next_run_at = schedule.next_run_when_saved(&state.settings, now);
        state.settings = BackupSettings {
            schedule: *schedule,
            next_run_at,
        };
        Ok(state.settings)
    }

    async fn claim_scheduled(
        &self,
        now: DateTime<Utc>,
        lease_until: DateTime<Utc>,
    ) -> DomainResult<Option<Backup>> {
        let mut state = self.state.lock().unwrap();
        let due = state.settings.schedule.enabled
            && state.settings.next_run_at.is_some_and(|at| at <= now);
        if !due || state.backups.iter().any(|backup| backup.status.is_active()) {
            return Ok(None);
        }
        state.settings.next_run_at = state.settings.schedule.next_run_after(now);
        Ok(Some(running(
            &mut state,
            BackupKind::Scheduled,
            now,
            lease_until,
        )))
    }

    async fn enqueue_manual(&self, created_by: i64) -> DomainResult<Backup> {
        let mut state = self.state.lock().unwrap();
        if state.backups.iter().any(|backup| backup.status.is_active()) {
            return Err(ErrorCode::BackupAlreadyRunning.into());
        }
        state.next_id += 1;
        let backup = Backup {
            id: state.next_id,
            kind: BackupKind::Manual,
            status: BackupStatus::Pending,
            file_name: None,
            size_bytes: None,
            sha256: None,
            error: None,
            created_by: Some(created_by),
            created_at: Utc::now(),
            started_at: None,
            finished_at: None,
        };
        state.backups.push(backup.clone());
        Ok(backup)
    }

    async fn claim_manual(
        &self,
        now: DateTime<Utc>,
        lease_until: DateTime<Utc>,
    ) -> DomainResult<Option<Backup>> {
        let mut state = self.state.lock().unwrap();
        let Some(index) = state
            .backups
            .iter()
            .position(|backup| backup.status == BackupStatus::Pending)
        else {
            return Ok(None);
        };
        state.backups[index].status = BackupStatus::Running;
        state.backups[index].started_at = Some(now);
        let claimed = state.backups[index].clone();
        state.leases.insert(claimed.id, lease_until);
        Ok(Some(claimed))
    }

    async fn mark_succeeded(
        &self,
        id: i64,
        file_name: &str,
        size_bytes: i64,
        sha256: &str,
        now: DateTime<Utc>,
    ) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let Some(backup) = state
            .backups
            .iter_mut()
            .find(|backup| backup.id == id && backup.status == BackupStatus::Running)
        else {
            return Ok(false);
        };
        backup.status = BackupStatus::Succeeded;
        backup.file_name = Some(file_name.to_string());
        backup.size_bytes = Some(size_bytes);
        backup.sha256 = Some(sha256.to_string());
        backup.finished_at = Some(now);
        state.leases.remove(&id);
        Ok(true)
    }

    async fn mark_failed(&self, id: i64, error: &str, now: DateTime<Utc>) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let Some(backup) = state
            .backups
            .iter_mut()
            .find(|backup| backup.id == id && matches!(backup.status, BackupStatus::Running))
        else {
            return Ok(false);
        };
        backup.status = BackupStatus::Failed;
        backup.error = Some(error.to_string());
        backup.finished_at = Some(now);
        state.leases.remove(&id);
        Ok(true)
    }

    async fn renew_lease(&self, id: i64, lease_until: DateTime<Utc>) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let running = state
            .backups
            .iter()
            .any(|backup| backup.id == id && backup.status == BackupStatus::Running);
        if running {
            state.leases.insert(id, lease_until);
            state.lease_renewals.push(lease_until);
        }
        Ok(running)
    }

    async fn expire_stale(&self, now: DateTime<Utc>) -> DomainResult<Vec<i64>> {
        let mut state = self.state.lock().unwrap();
        let leases = state.leases.clone();
        let mut expired = Vec::new();
        for backup in state.backups.iter_mut() {
            if backup.status == BackupStatus::Running
                && leases.get(&backup.id).is_some_and(|until| *until < now)
            {
                backup.status = BackupStatus::Failed;
                backup.error = Some("lease expired".into());
                backup.finished_at = Some(now);
                expired.push(backup.id);
            }
        }
        for id in &expired {
            state.leases.remove(id);
        }
        Ok(expired)
    }

    async fn list(&self) -> DomainResult<Vec<Backup>> {
        let mut backups = self.state.lock().unwrap().backups.clone();
        backups.sort_by_key(|backup| std::cmp::Reverse((backup.created_at, backup.id)));
        Ok(backups)
    }

    async fn find(&self, id: i64) -> DomainResult<Option<Backup>> {
        Ok(self.backup(id))
    }

    async fn delete(&self, id: i64) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let before = state.backups.len();
        state
            .backups
            .retain(|backup| !(backup.id == id && !backup.status.is_active()));
        Ok(state.backups.len() < before)
    }
}

#[async_trait]
impl BackupArchiver for FakeBackups {
    async fn create(&self, destination: &std::path::Path) -> DomainResult<ArchiveSummary> {
        let id: i64 = destination
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.parse().ok())
            .expect("temp path named after the id");
        let delay = {
            let mut state = self.state.lock().unwrap();
            state.archive_calls += 1;
            state.temps.insert(id);
            state.archive_delay
        };
        if let Some(delay) = delay {
            tokio::time::sleep(delay).await;
        }
        let mut state = self.state.lock().unwrap();
        if state.disable_while_archiving {
            state.settings.schedule.enabled = false;
        }
        if let Some(failure) = state.archive_failure.take() {
            return Err(failure);
        }
        Ok(ArchiveSummary {
            size_bytes: 1234,
            sha256: "ab".repeat(32),
        })
    }
}

#[async_trait]
impl BackupFiles for FakeBackups {
    fn temp_path(&self, id: i64) -> std::path::PathBuf {
        std::path::PathBuf::from(format!("/backups/{id}.tmp"))
    }

    async fn promote(&self, id: i64, file_name: &str) -> DomainResult<()> {
        let mut state = self.state.lock().unwrap();
        if !state.temps.remove(&id) {
            return Err(Failure::internal("no temporary file to promote"));
        }
        state.files.insert(file_name.to_string());
        Ok(())
    }

    async fn remove_temp(&self, id: i64) -> DomainResult<()> {
        self.state.lock().unwrap().temps.remove(&id);
        Ok(())
    }

    async fn remove(&self, file_name: &str) -> DomainResult<()> {
        let mut state = self.state.lock().unwrap();
        if state.stuck_files.contains(file_name) {
            return Err(Failure::internal("cannot remove file"));
        }
        state.files.remove(file_name);
        Ok(())
    }

    async fn open(&self, file_name: &str) -> DomainResult<tokio::fs::File> {
        Err(Failure::internal(format!("fake cannot open {file_name}")))
    }
}

impl BackupQueue for FakeBackups {
    fn wake(&self) {
        self.state.lock().unwrap().wakes += 1;
    }
}

#[async_trait]
impl MailTemplateRepository for Memory {
    async fn list(&self, account_id: i64) -> DomainResult<Vec<MailTemplate>> {
        let state = self.state.lock().unwrap();
        let mut found: Vec<_> = state
            .mail_templates
            .iter()
            .filter(|(owner, _)| *owner == account_id)
            .map(|(_, template)| template.clone())
            .collect();
        found.sort_by(|a, b| {
            b.is_default
                .cmp(&a.is_default)
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(found)
    }

    async fn find(&self, account_id: i64, id: i64) -> DomainResult<Option<MailTemplate>> {
        Ok(self
            .state
            .lock()
            .unwrap()
            .mail_templates
            .iter()
            .find(|(owner, template)| *owner == account_id && template.id == id)
            .map(|(_, template)| template.clone()))
    }

    async fn find_default(&self, account_id: i64) -> DomainResult<Option<MailTemplate>> {
        Ok(self
            .state
            .lock()
            .unwrap()
            .mail_templates
            .iter()
            .find(|(owner, template)| *owner == account_id && template.is_default)
            .map(|(_, template)| template.clone()))
    }

    async fn create(
        &self,
        account_id: i64,
        draft: &MailTemplateDraft,
    ) -> DomainResult<MailTemplate> {
        let id = self.add_template(account_id, &draft.name, &draft.subject, &draft.body);
        Ok(MailTemplateRepository::find(self, account_id, id)
            .await?
            .unwrap())
    }

    async fn update(
        &self,
        account_id: i64,
        id: i64,
        draft: &MailTemplateDraft,
    ) -> DomainResult<Option<MailTemplate>> {
        let mut state = self.state.lock().unwrap();
        let Some((_, template)) = state
            .mail_templates
            .iter_mut()
            .find(|(owner, template)| *owner == account_id && template.id == id)
        else {
            return Ok(None);
        };
        template.name = draft.name.clone();
        template.subject = draft.subject.clone();
        template.body = draft.body.clone();
        Ok(Some(template.clone()))
    }

    async fn delete(&self, account_id: i64, id: i64) -> DomainResult<TemplateDeletion> {
        let mut state = self.state.lock().unwrap();
        let before = state.mail_templates.len();
        state
            .mail_templates
            .retain(|(owner, template)| !(*owner == account_id && template.id == id));
        Ok(if state.mail_templates.len() < before {
            TemplateDeletion::Deleted
        } else {
            TemplateDeletion::NotFound
        })
    }

    async fn set_default(&self, account_id: i64, id: i64) -> DomainResult<Option<MailTemplate>> {
        let mut state = self.state.lock().unwrap();
        if !state
            .mail_templates
            .iter()
            .any(|(owner, template)| *owner == account_id && template.id == id)
        {
            return Ok(None);
        }
        for (_, template) in state
            .mail_templates
            .iter_mut()
            .filter(|(owner, _)| *owner == account_id)
        {
            template.is_default = template.id == id;
        }
        Ok(state
            .mail_templates
            .iter()
            .find(|(_, template)| template.id == id)
            .map(|(_, template)| template.clone()))
    }
}

/// In-memory bank-sync repositories with the semantics of the Postgres ones:
/// one active cycle, guarded result application, idempotent run creation.
#[derive(Clone, Default)]
pub struct FakeBankSync {
    state: Arc<Mutex<BankSyncState>>,
}

#[derive(Default)]
struct BankSyncState {
    settings: BankSyncSettings,
    cycles: Vec<BankSyncCycle>,
    configs: Vec<StoredBankSyncConfig>,
    runs: Vec<BankSyncRun>,
    attempts: Vec<BankSyncAttempt>,
    /// Attempt reads issued (single or batched), to prove how many queries ran.
    attempt_queries: usize,
    next_cycle_id: i64,
    next_config_id: i64,
}

impl FakeBankSync {
    pub fn attempt_queries(&self) -> usize {
        self.state.lock().unwrap().attempt_queries
    }

    pub fn settings_repository(&self) -> Arc<dyn BankSyncSettingsRepository> {
        Arc::new(self.clone())
    }

    pub fn cycles_repository(&self) -> Arc<dyn BankSyncCycleRepository> {
        Arc::new(self.clone())
    }

    pub fn configs_repository(&self) -> Arc<dyn BankSyncConfigRepository> {
        Arc::new(self.clone())
    }

    pub fn runs_repository(&self) -> Arc<dyn BankSyncRunRepository> {
        Arc::new(self.clone())
    }
}

impl BankSyncState {
    fn active(&self) -> bool {
        self.cycles
            .iter()
            .any(|cycle| matches!(cycle.status, CycleStatus::Queued | CycleStatus::Running))
    }

    fn new_cycle(
        &mut self,
        trigger: CycleTrigger,
        triggered_by: Option<i64>,
        now: DateTime<Utc>,
    ) -> BankSyncCycle {
        self.next_cycle_id += 1;
        let cycle = BankSyncCycle {
            id: self.next_cycle_id,
            trigger,
            triggered_by,
            status: CycleStatus::Queued,
            created_at: now,
            started_at: None,
            finished_at: None,
            runs_total: 0,
            runs_succeeded: 0,
            runs_failed: 0,
        };
        self.cycles.push(cycle.clone());
        cycle
    }

    fn cycle_mut(&mut self, id: i64) -> Option<&mut BankSyncCycle> {
        self.cycles.iter_mut().find(|cycle| cycle.id == id)
    }

    fn config_mut(&mut self, id: i64) -> Option<&mut BankSyncConfig> {
        self.configs
            .iter_mut()
            .map(|stored| &mut stored.config)
            .find(|config| config.id == id)
    }

    fn append_attempt(
        &mut self,
        run: &BankSyncRun,
        now: DateTime<Utc>,
        status: AttemptStatus,
        code: Option<&str>,
        detail: Option<&str>,
    ) {
        self.attempts.push(BankSyncAttempt {
            run_id: run.id,
            cycle_id: run.cycle_id,
            attempt: run.attempt,
            status,
            error_code: code.map(str::to_string),
            error_detail: detail.map(str::to_string),
            started_at: run.attempt_started_at.unwrap_or(now),
            finished_at: now,
            period_from: run.period_from,
            period_to: run.period_to,
            rows_total: 0,
            rows_inserted: 0,
            rows_duplicated: 0,
            statement_import_id: None,
        });
    }

    /// An attempt as listed: counters only for a succeeded one, read from its run.
    fn listed_attempt(&self, attempt: &BankSyncAttempt) -> BankSyncAttempt {
        let mut listed = attempt.clone();
        if attempt.status == AttemptStatus::Succeeded
            && let Some(run) = self.runs.iter().find(|run| run.id == attempt.run_id)
        {
            listed.rows_total = run.rows_total;
            listed.rows_inserted = run.rows_inserted;
            listed.rows_duplicated = run.rows_duplicated;
            listed.statement_import_id = run.statement_import_id;
        }
        listed
    }
}

fn page<T: Clone>(items: &[T], limit: i64, offset: i64) -> (Vec<T>, i64) {
    let total = items.len() as i64;
    let slice = items
        .iter()
        .skip(usize::try_from(offset).unwrap_or(0))
        .take(usize::try_from(limit).unwrap_or(0))
        .cloned()
        .collect();
    (slice, total)
}

#[async_trait]
impl BankSyncSettingsRepository for FakeBankSync {
    async fn settings(&self) -> DomainResult<BankSyncSettings> {
        Ok(self.state.lock().unwrap().settings)
    }

    async fn update_settings(
        &self,
        schedule: &BankSyncSchedule,
        updated_by: i64,
        now: DateTime<Utc>,
    ) -> DomainResult<BankSyncSettings> {
        let mut state = self.state.lock().unwrap();
        let next_run_at = schedule.next_run_when_saved(&state.settings, now);
        state.settings = BankSyncSettings {
            schedule: *schedule,
            next_run_at,
            updated_at: Some(now),
            updated_by: Some(updated_by),
        };
        Ok(state.settings)
    }
}

#[async_trait]
impl BankSyncCycleRepository for FakeBankSync {
    async fn create_cycle(
        &self,
        trigger: CycleTrigger,
        triggered_by: Option<i64>,
        now: DateTime<Utc>,
    ) -> DomainResult<BankSyncCycle> {
        let mut state = self.state.lock().unwrap();
        if state.active() {
            return Err(ErrorCode::BankSyncAlreadyRunning.into());
        }
        Ok(state.new_cycle(trigger, triggered_by, now))
    }

    async fn claim_scheduled_cycle(
        &self,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<BankSyncCycle>> {
        let mut state = self.state.lock().unwrap();
        let settings = state.settings;
        if !settings.schedule.enabled() || settings.next_run_at.is_none_or(|at| at > now) {
            return Ok(None);
        }
        if state.active() {
            return Ok(None);
        }
        state.settings.next_run_at = settings.schedule.next_run_after(now);
        Ok(Some(state.new_cycle(CycleTrigger::Scheduled, None, now)))
    }

    async fn claim_queued_cycle(&self, now: DateTime<Utc>) -> DomainResult<Option<BankSyncCycle>> {
        let mut state = self.state.lock().unwrap();
        let Some(cycle) = state
            .cycles
            .iter_mut()
            .find(|cycle| cycle.status == CycleStatus::Queued)
        else {
            return Ok(None);
        };
        cycle.status = CycleStatus::Running;
        cycle.started_at = Some(now);
        Ok(Some(cycle.clone()))
    }

    async fn start_cycle_runs(
        &self,
        cycle_id: i64,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<(BankSyncCycle, Vec<BankSyncRun>)>> {
        let mut state = self.state.lock().unwrap();
        if !state
            .cycles
            .iter()
            .any(|cycle| cycle.id == cycle_id && cycle.status == CycleStatus::Running)
        {
            return Ok(None);
        }
        let enabled: Vec<BankSyncConfig> = state
            .configs
            .iter()
            .map(|stored| stored.config.clone())
            .filter(|config| config.enabled)
            .collect();
        for config in enabled {
            if state
                .runs
                .iter()
                .any(|run| run.cycle_id == cycle_id && run.config_id == config.id)
            {
                continue;
            }
            state.runs.push(BankSyncRun {
                id: uuid::Uuid::new_v4(),
                cycle_id,
                config_id: config.id,
                owner_id: config.owner_id,
                bank_account_id: config.bank_account_id,
                attempt: 1,
                status: RunStatus::Queued,
                attempt_started_at: None,
                next_attempt_at: None,
                period_from: None,
                period_to: None,
                rows_total: 0,
                rows_inserted: 0,
                rows_duplicated: 0,
                statement_import_id: None,
                error_code: None,
                error_detail: None,
                created_at: now,
                finished_at: None,
            });
        }
        let runs: Vec<BankSyncRun> = state
            .runs
            .iter()
            .filter(|run| run.cycle_id == cycle_id)
            .cloned()
            .collect();
        let cycle = state.cycle_mut(cycle_id).expect("cycle exists");
        cycle.runs_total = runs.len() as i32;
        if runs.is_empty() {
            cycle.status = CycleStatus::Completed;
            cycle.finished_at = Some(now);
        }
        Ok(Some((cycle.clone(), runs)))
    }

    async fn complete_cycle_if_finished(
        &self,
        cycle_id: i64,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<BankSyncCycle>> {
        let mut state = self.state.lock().unwrap();
        let runs: Vec<RunStatus> = state
            .runs
            .iter()
            .filter(|run| run.cycle_id == cycle_id)
            .map(|run| run.status)
            .collect();
        let succeeded = runs.iter().filter(|s| **s == RunStatus::Succeeded).count() as i32;
        let failed = runs.iter().filter(|s| **s == RunStatus::Failed).count() as i32;
        let all_terminal = runs.iter().all(|status| status.is_terminal());
        let Some(cycle) = state.cycle_mut(cycle_id) else {
            return Ok(None);
        };
        if cycle.status != CycleStatus::Running || cycle.runs_total == 0 || !all_terminal {
            return Ok(None);
        }
        cycle.status = CycleStatus::Completed;
        cycle.finished_at = Some(now);
        cycle.runs_succeeded = succeeded;
        cycle.runs_failed = failed;
        Ok(Some(cycle.clone()))
    }

    async fn find_cycle(&self, id: i64) -> DomainResult<Option<BankSyncCycle>> {
        let state = self.state.lock().unwrap();
        Ok(state.cycles.iter().find(|cycle| cycle.id == id).cloned())
    }

    async fn active_cycle(&self) -> DomainResult<Option<BankSyncCycle>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .cycles
            .iter()
            .find(|cycle| matches!(cycle.status, CycleStatus::Queued | CycleStatus::Running))
            .cloned())
    }

    async fn running_cycles(&self) -> DomainResult<Vec<BankSyncCycle>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .cycles
            .iter()
            .filter(|cycle| cycle.status == CycleStatus::Running)
            .cloned()
            .collect())
    }

    async fn list_cycles(
        &self,
        limit: i64,
        offset: i64,
    ) -> DomainResult<(Vec<BankSyncCycle>, i64)> {
        let state = self.state.lock().unwrap();
        let mut cycles = state.cycles.clone();
        cycles.sort_by_key(|cycle| std::cmp::Reverse((cycle.created_at, cycle.id)));
        Ok(page(&cycles, limit, offset))
    }
}

#[async_trait]
impl BankSyncConfigRepository for FakeBankSync {
    async fn upsert_config(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        config: &NewBankSyncConfig,
        now: DateTime<Utc>,
    ) -> DomainResult<BankSyncConfig> {
        let mut state = self.state.lock().unwrap();
        if let Some(stored) = state
            .configs
            .iter_mut()
            .find(|stored| stored.config.bank_account_id == bank_account_id)
        {
            if stored.config.owner_id != owner_id {
                return Err(ErrorCode::BankAccountNotFound.into());
            }
            let existing = &mut stored.config;
            existing.provider = config.provider.clone();
            existing.account_suffix = config.account_suffix.clone();
            existing.enabled = config.enabled;
            if config.enabled {
                existing.consecutive_failures = 0;
                existing.disabled_reason = None;
                existing.disabled_at = None;
            }
            existing.updated_at = now;
            stored.credentials_sealed = config.credentials_sealed.clone();
            return Ok(stored.config.clone());
        }
        state.next_config_id += 1;
        let created = BankSyncConfig {
            id: state.next_config_id,
            owner_id,
            bank_account_id,
            provider: config.provider.clone(),
            account_suffix: config.account_suffix.clone(),
            enabled: config.enabled,
            consecutive_failures: 0,
            disabled_reason: None,
            disabled_at: None,
            created_at: now,
            updated_at: now,
        };
        state.configs.push(StoredBankSyncConfig {
            config: created.clone(),
            credentials_sealed: config.credentials_sealed.clone(),
        });
        Ok(created)
    }

    async fn find_config(
        &self,
        owner_id: i64,
        bank_account_id: i64,
    ) -> DomainResult<Option<BankSyncConfig>> {
        Ok(self
            .find_stored_config(owner_id, bank_account_id)
            .await?
            .map(|stored| stored.config))
    }

    async fn find_stored_config(
        &self,
        owner_id: i64,
        bank_account_id: i64,
    ) -> DomainResult<Option<StoredBankSyncConfig>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .configs
            .iter()
            .find(|stored| {
                stored.config.owner_id == owner_id
                    && stored.config.bank_account_id == bank_account_id
            })
            .cloned())
    }

    async fn find_stored_config_by_id(
        &self,
        config_id: i64,
    ) -> DomainResult<Option<StoredBankSyncConfig>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .configs
            .iter()
            .find(|stored| stored.config.id == config_id)
            .cloned())
    }

    async fn list_configs(&self, owner_id: i64) -> DomainResult<Vec<BankSyncConfig>> {
        let state = self.state.lock().unwrap();
        let mut configs: Vec<BankSyncConfig> = state
            .configs
            .iter()
            .map(|stored| stored.config.clone())
            .filter(|config| config.owner_id == owner_id)
            .collect();
        configs.sort_by_key(|config| config.bank_account_id);
        Ok(configs)
    }

    async fn list_enabled_configs(&self) -> DomainResult<Vec<BankSyncConfig>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .configs
            .iter()
            .map(|stored| stored.config.clone())
            .filter(|config| config.enabled)
            .collect())
    }

    async fn set_config_enabled(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        enabled: bool,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<BankSyncConfig>> {
        let mut state = self.state.lock().unwrap();
        let Some(stored) = state.configs.iter_mut().find(|stored| {
            stored.config.owner_id == owner_id && stored.config.bank_account_id == bank_account_id
        }) else {
            return Ok(None);
        };
        let config = &mut stored.config;
        config.enabled = enabled;
        if enabled {
            config.consecutive_failures = 0;
            config.disabled_reason = None;
            config.disabled_at = None;
        }
        config.updated_at = now;
        Ok(Some(config.clone()))
    }

    async fn disable_config(
        &self,
        config_id: i64,
        reason: DisableReason,
        now: DateTime<Utc>,
    ) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let Some(config) = state.config_mut(config_id) else {
            return Ok(false);
        };
        config.enabled = false;
        config.disabled_reason = Some(reason);
        config.disabled_at = Some(now);
        config.updated_at = now;
        Ok(true)
    }

    async fn reset_failures(&self, config_id: i64, now: DateTime<Utc>) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let Some(config) = state.config_mut(config_id) else {
            return Ok(false);
        };
        config.consecutive_failures = 0;
        config.updated_at = now;
        Ok(true)
    }
}

#[async_trait]
impl BankSyncRunRepository for FakeBankSync {
    async fn begin_attempt(
        &self,
        run_id: uuid::Uuid,
        now: DateTime<Utc>,
        period_from: NaiveDate,
        period_to: NaiveDate,
    ) -> DomainResult<Option<BankSyncRun>> {
        let mut state = self.state.lock().unwrap();
        let Some(run) = state.runs.iter_mut().find(|run| {
            run.id == run_id && matches!(run.status, RunStatus::Queued | RunStatus::RetryScheduled)
        }) else {
            return Ok(None);
        };
        if run.status == RunStatus::RetryScheduled {
            run.attempt += 1;
        }
        run.status = RunStatus::Running;
        run.attempt_started_at = Some(now);
        run.next_attempt_at = None;
        run.period_from = Some(period_from);
        run.period_to = Some(period_to);
        Ok(Some(run.clone()))
    }

    async fn apply_success(
        &self,
        run_id: uuid::Uuid,
        attempt: i32,
        now: DateTime<Utc>,
        import: &RunImport,
    ) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let Some(index) = state.runs.iter().position(|run| {
            run.id == run_id && run.attempt == attempt && run.status == RunStatus::Running
        }) else {
            return Ok(false);
        };
        let run = &mut state.runs[index];
        run.status = RunStatus::Succeeded;
        run.rows_total = import.rows_total;
        run.rows_inserted = import.rows_inserted;
        run.rows_duplicated = import.rows_duplicated;
        run.statement_import_id = import.statement_import_id;
        if let Some((from, to)) = import.imported_period {
            run.period_from = Some(from);
            run.period_to = Some(to);
        }
        run.error_code = None;
        run.error_detail = None;
        run.next_attempt_at = None;
        run.finished_at = Some(now);
        let (run, config_id) = (run.clone(), run.config_id);
        state.append_attempt(&run, now, AttemptStatus::Succeeded, None, None);
        if let Some(config) = state.config_mut(config_id) {
            config.consecutive_failures = 0;
            config.updated_at = now;
        }
        Ok(true)
    }

    async fn apply_failure(
        &self,
        run_id: uuid::Uuid,
        attempt: i32,
        now: DateTime<Utc>,
        code: SyncFailureCode,
        detail: Option<&str>,
        outcome: &RunOutcome,
    ) -> DomainResult<bool> {
        let mut state = self.state.lock().unwrap();
        let Some(index) = state.runs.iter().position(|run| {
            run.id == run_id && run.attempt == attempt && run.status == RunStatus::Running
        }) else {
            return Ok(false);
        };
        let run = &mut state.runs[index];
        match outcome {
            RunOutcome::RetryAt(at) => {
                run.status = RunStatus::RetryScheduled;
                run.next_attempt_at = Some(*at);
            }
            RunOutcome::Failed { .. } => {
                run.status = RunStatus::Failed;
                run.next_attempt_at = None;
                run.finished_at = Some(now);
            }
        }
        run.error_code = Some(code.as_str().to_string());
        run.error_detail = detail.map(str::to_string);
        let (run, config_id) = (run.clone(), run.config_id);
        state.append_attempt(
            &run,
            now,
            AttemptStatus::Failed,
            Some(code.as_str()),
            detail,
        );
        if let RunOutcome::Failed { disable } = outcome
            && let Some(config) = state.config_mut(config_id)
        {
            config.consecutive_failures += 1;
            if let Some(reason) = disable {
                config.enabled = false;
                config.disabled_reason = Some(*reason);
                config.disabled_at = Some(now);
            }
            config.updated_at = now;
        }
        Ok(true)
    }

    async fn list_due_retries(
        &self,
        now: DateTime<Utc>,
        limit: i64,
    ) -> DomainResult<Vec<BankSyncRun>> {
        let state = self.state.lock().unwrap();
        let mut due: Vec<BankSyncRun> = state
            .runs
            .iter()
            .filter(|run| {
                run.status == RunStatus::RetryScheduled
                    && run.next_attempt_at.is_some_and(|at| at <= now)
            })
            .cloned()
            .collect();
        due.sort_by_key(|run| (run.next_attempt_at, run.id));
        due.truncate(usize::try_from(limit).unwrap_or(0));
        Ok(due)
    }

    async fn list_stale_running(
        &self,
        started_before: DateTime<Utc>,
    ) -> DomainResult<Vec<BankSyncRun>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .runs
            .iter()
            .filter(|run| {
                run.status == RunStatus::Running
                    && run.attempt_started_at.is_some_and(|at| at < started_before)
            })
            .cloned()
            .collect())
    }

    async fn find_run(&self, run_id: uuid::Uuid) -> DomainResult<Option<BankSyncRun>> {
        let state = self.state.lock().unwrap();
        Ok(state.runs.iter().find(|run| run.id == run_id).cloned())
    }

    async fn list_run_labels_for_cycle(
        &self,
        cycle_id: i64,
    ) -> DomainResult<Vec<facturas_backend::application::ports::RunLabel>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .runs
            .iter()
            .filter(|run| run.cycle_id == cycle_id)
            .map(|run| facturas_backend::application::ports::RunLabel {
                run_id: run.id,
                alias: format!("account {}", run.bank_account_id),
                bank_code: "0134".to_string(),
            })
            .collect())
    }

    async fn list_runs_for_cycle(&self, cycle_id: i64) -> DomainResult<Vec<BankSyncRun>> {
        let state = self.state.lock().unwrap();
        Ok(state
            .runs
            .iter()
            .filter(|run| run.cycle_id == cycle_id)
            .cloned()
            .collect())
    }

    async fn list_runs_for_account(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        limit: i64,
        offset: i64,
    ) -> DomainResult<(Vec<BankSyncRun>, i64)> {
        let state = self.state.lock().unwrap();
        let mut runs: Vec<BankSyncRun> = state
            .runs
            .iter()
            .filter(|run| run.owner_id == owner_id && run.bank_account_id == bank_account_id)
            .cloned()
            .collect();
        runs.sort_by_key(|run| std::cmp::Reverse(run.created_at));
        Ok(page(&runs, limit, offset))
    }

    async fn list_attempts_for_account(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        limit: i64,
        offset: i64,
    ) -> DomainResult<(Vec<BankSyncAttempt>, i64)> {
        let state = self.state.lock().unwrap();
        let mut attempts: Vec<BankSyncAttempt> = state
            .attempts
            .iter()
            .filter(|attempt| {
                state.runs.iter().any(|run| {
                    run.id == attempt.run_id
                        && run.owner_id == owner_id
                        && run.bank_account_id == bank_account_id
                })
            })
            .map(|attempt| state.listed_attempt(attempt))
            .collect();
        attempts.sort_by_key(|attempt| std::cmp::Reverse((attempt.finished_at, attempt.attempt)));
        Ok(page(&attempts, limit, offset))
    }

    async fn list_attempts_for_runs(
        &self,
        owner_id: i64,
        run_ids: &[uuid::Uuid],
    ) -> DomainResult<HashMap<uuid::Uuid, Vec<BankSyncAttempt>>> {
        let mut state = self.state.lock().unwrap();
        state.attempt_queries += 1;
        let mut grouped: HashMap<uuid::Uuid, Vec<BankSyncAttempt>> = HashMap::new();
        for attempt in state.attempts.iter().filter(|attempt| {
            run_ids.contains(&attempt.run_id)
                && state
                    .runs
                    .iter()
                    .any(|run| run.id == attempt.run_id && run.owner_id == owner_id)
        }) {
            grouped
                .entry(attempt.run_id)
                .or_default()
                .push(state.listed_attempt(attempt));
        }
        for attempts in grouped.values_mut() {
            attempts.sort_by_key(|attempt| attempt.attempt);
        }
        Ok(grouped)
    }

    async fn list_run_attempts(&self, run_id: uuid::Uuid) -> DomainResult<Vec<BankSyncAttempt>> {
        let mut state = self.state.lock().unwrap();
        state.attempt_queries += 1;
        let mut attempts: Vec<BankSyncAttempt> = state
            .attempts
            .iter()
            .filter(|attempt| attempt.run_id == run_id)
            .map(|attempt| state.listed_attempt(attempt))
            .collect();
        attempts.sort_by_key(|attempt| attempt.attempt);
        Ok(attempts)
    }
}

/// The server's mail settings; empty (nothing configured) by default.
#[derive(Default)]
pub struct FakeSystemMail {
    row: Mutex<Option<StoredSystemMail>>,
}

#[async_trait]
impl SystemMailSettingsRepository for FakeSystemMail {
    async fn get(&self) -> DomainResult<Option<StoredSystemMail>> {
        Ok(self.row.lock().unwrap().clone())
    }

    async fn save(
        &self,
        stored: &StoredAccountSmtp,
        updated_by: Option<i64>,
    ) -> DomainResult<StoredSystemMail> {
        let row = StoredSystemMail {
            stored: stored.clone(),
            updated_at: Utc::now(),
            updated_by,
        };
        *self.row.lock().unwrap() = Some(row.clone());
        Ok(row)
    }

    async fn seed(&self, stored: &StoredAccountSmtp) -> DomainResult<bool> {
        let mut row = self.row.lock().unwrap();
        if row.is_some() {
            return Ok(false);
        }
        *row = Some(StoredSystemMail {
            stored: stored.clone(),
            updated_at: Utc::now(),
            updated_by: None,
        });
        Ok(true)
    }
}
