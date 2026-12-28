use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use uuid::Uuid;

use crate::domain::access::{Grant, GrantLevel};
use crate::domain::attachment::{Attachment, NewAttachment, StoredAttachment, UploadedFile};
use crate::domain::backup::{Backup, BackupSchedule, BackupSettings};
use crate::domain::bank::{BankAccount, BankAccountDraft};
use crate::domain::bank_sync::{
    BankSyncAttempt, BankSyncConfig, BankSyncCycle, BankSyncRun, BankSyncSchedule,
    BankSyncSettings, CycleTrigger, DisableReason, NewBankSyncConfig, RunImport, RunOutcome,
    StoredBankSyncConfig, SyncFailureCode,
};
use crate::domain::binance::{BinanceError, BinanceKey, BinanceMovement, BinanceRestrictions};
use crate::domain::client::{Client, ClientDraft};
use crate::domain::error::{DomainResult, ErrorCode};
use crate::domain::exchange_rate::{CurrencyPair, RateError, RateQuote, RateSource};
use crate::domain::export::{Export, ExportKind, NewExport};
use crate::domain::invoice::{
    Invoice, InvoiceDirection, InvoiceDraft, InvoiceEmail, InvoiceFilter, InvoicePayment,
    InvoiceStatus,
};
use crate::domain::invoice_page::InvoiceEntry;
use crate::domain::mail_template::{MailTemplate, MailTemplateDraft};
use crate::domain::mfa::EmailPurpose;
use crate::domain::passkey::ChallengeKind;
use crate::domain::pocket::{
    Pocket, PocketAttachment, PocketDraft, PocketMovement, PocketMovementDraft,
    StoredPocketAttachment,
};
use crate::domain::reconciliation::{InvoiceBankLink, LinkContext};
use crate::domain::recurring::{NewRun, RecurringDraft, RecurringInvoice, RecurringRun};
use crate::domain::settings::Settings;
use crate::domain::smtp::{
    AccountSmtp, MailSender, OauthStatus, StoredAccountSmtp, StoredMailSender,
};
use crate::domain::statement::{
    BankMovement, MovementCursor, MovementFilter, NewImport, NewMovement, StatementImport,
};
use crate::domain::system_mail::StoredSystemMail;
use crate::domain::tax::{Tax, TaxDraft};
use crate::domain::tax_unit::{TaxUnit, TaxUnitDraft};
use crate::domain::user::{AdminChange, Role, User, UserSummary};
use crate::domain::withholding::{Withholding, WithholdingDraft};

#[derive(Debug, Clone, PartialEq)]
pub struct UserCredentials {
    pub user: User,
    pub password_hash: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewUserRecord {
    pub username: String,
    pub display_name: String,
    pub password_hash: String,
    pub role: Role,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceView {
    pub invoice: Invoice,
    pub client_name: String,
    pub client_document_type: String,
    pub client_document_number: String,
    pub attachment_count: i64,
    /// Latest linked bank movement; `None` when the invoice has no link.
    pub payment: Option<InvoicePayment>,
    pub email: InvoiceEmail,
    /// The recurring template that generated the invoice, if any.
    pub recurring_invoice_id: Option<i64>,
    /// CC of the template that generated the invoice, as stored; empty when
    /// the invoice is not from a (still existing) template.
    pub email_cc: Vec<String>,
    /// BCC of that template, as stored.
    pub email_bcc: Vec<String>,
    /// The mail sender of the generating template, if it has one: the one
    /// the invoice's next email defaults to (`None`: the account's default).
    pub email_sender_id: Option<i64>,
    /// Name of the sender the invoice was emailed through; `None` when not
    /// sent, sent by the server, or the sender was deleted.
    pub emailed_via: Option<String>,
    /// The mail template of the generating recurring template, if it has
    /// one: the one the invoice's next email defaults to (`None`: the
    /// account's default template, else the generic text).
    pub email_template_id: Option<i64>,
    /// Name of the template the invoice was emailed with; `None` when not
    /// sent, sent with the generic text, or the template was deleted.
    pub emailed_template: Option<String>,
}

/// One invoice of an export job, with the attachments to copy from storage.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportedInvoice {
    pub document: super::invoices::InvoiceDocument,
    pub attachments: Vec<StoredAttachment>,
}

/// Everything the archiver needs to write one export to disk.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportBundle {
    pub export_id: i64,
    /// Attempt that writes it; each attempt writes its own file.
    pub attempt: i32,
    pub kind: ExportKind,
    pub direction: InvoiceDirection,
    pub settings: Settings,
    pub stamp: NaiveDateTime,
    pub invoices: Vec<ExportedInvoice>,
    pub movements: Vec<BankMovement>,
    pub bank_accounts: Vec<BankAccount>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IssuedToken {
    pub token: String,
    pub expires_at: DateTime<Utc>,
}

#[async_trait]
pub trait UserRepository: Send + Sync {
    async fn find_by_id(&self, id: i64) -> DomainResult<Option<User>>;
    async fn find_by_username(&self, username: &str) -> DomainResult<Option<User>>;
    async fn find_credentials(&self, username: &str) -> DomainResult<Option<UserCredentials>>;
    async fn list(&self) -> DomainResult<Vec<User>>;
    async fn create(&self, record: NewUserRecord) -> DomainResult<User>;
    /// An active user with role admin or admin rights exists.
    async fn admin_exists(&self) -> DomainResult<bool>;
    /// Creates `record` only while no admin exists, atomically: `None` when
    /// one already does, so two concurrent calls create at most one.
    async fn create_first_admin(&self, record: NewUserRecord) -> DomainResult<Option<User>>;
    /// Applies an administrator change to `target_id` atomically: the rules of
    /// `AdminChange::check` are evaluated under a lock together with the
    /// update, and sessions are revoked in the same transaction when the
    /// change requires it. `None` when the user does not exist.
    async fn apply_admin_change(
        &self,
        actor_id: i64,
        target_id: i64,
        change: &AdminChange,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<User>>;
    /// Stores the user's own new password and clears `must_change_password`.
    async fn change_own_password(&self, user_id: i64, password_hash: &str) -> DomainResult<()>;
}

#[async_trait]
pub trait GrantRepository: Send + Sync {
    async fn readers_of(&self, owner_id: i64) -> DomainResult<Vec<Grant>>;
    async fn owners_shared_with(
        &self,
        reader_id: i64,
    ) -> DomainResult<Vec<(UserSummary, GrantLevel)>>;
    async fn level_of(&self, owner_id: i64, reader_id: i64) -> DomainResult<Option<GrantLevel>>;
    async fn create(
        &self,
        owner_id: i64,
        reader: &UserSummary,
        level: GrantLevel,
    ) -> DomainResult<Grant>;
    /// Changes an existing grant's level; `None` when there is no such grant.
    async fn set_level(
        &self,
        owner_id: i64,
        reader_id: i64,
        level: GrantLevel,
    ) -> DomainResult<Option<Grant>>;
    async fn delete(&self, owner_id: i64, reader_id: i64) -> DomainResult<bool>;
}

#[async_trait]
pub trait ClientRepository: Send + Sync {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<Client>>;
    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<Client>>;
    /// The account's clients among `ids` in one query, in no particular
    /// order; unknown or foreign ids are simply absent.
    async fn find_many(&self, owner_id: i64, ids: &[i64]) -> DomainResult<Vec<Client>>;
    async fn document_exists(
        &self,
        owner_id: i64,
        document_type: &str,
        document_number: &str,
        exclude_id: Option<i64>,
    ) -> DomainResult<bool>;
    async fn create(&self, owner_id: i64, draft: &ClientDraft) -> DomainResult<Client>;
    async fn update(
        &self,
        owner_id: i64,
        id: i64,
        draft: &ClientDraft,
    ) -> DomainResult<Option<Client>>;
    async fn invoice_count(&self, owner_id: i64, id: i64) -> DomainResult<i64>;
    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool>;
}

#[async_trait]
pub trait TaxRepository: Send + Sync {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<Tax>>;
    async fn exists(&self, owner_id: i64, id: i64) -> DomainResult<bool>;
    async fn name_exists(
        &self,
        owner_id: i64,
        name: &str,
        exclude_id: Option<i64>,
    ) -> DomainResult<bool>;
    async fn create(&self, owner_id: i64, draft: &TaxDraft) -> DomainResult<Tax>;
    async fn update(&self, owner_id: i64, id: i64, draft: &TaxDraft) -> DomainResult<Option<Tax>>;
    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool>;
}

#[async_trait]
pub trait WithholdingRepository: Send + Sync {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<Withholding>>;
    async fn exists(&self, owner_id: i64, id: i64) -> DomainResult<bool>;
    async fn name_exists(
        &self,
        owner_id: i64,
        name: &str,
        exclude_id: Option<i64>,
    ) -> DomainResult<bool>;
    async fn create(&self, owner_id: i64, draft: &WithholdingDraft) -> DomainResult<Withholding>;
    async fn update(
        &self,
        owner_id: i64,
        id: i64,
        draft: &WithholdingDraft,
    ) -> DomainResult<Option<Withholding>>;
    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool>;
}

#[async_trait]
pub trait InvoiceRepository: Send + Sync {
    async fn list(&self, owner_id: i64, filter: &InvoiceFilter) -> DomainResult<Vec<InvoiceView>>;
    /// Every note the filter matches, in the order of `list`, with its lines
    /// and its client's name but none of the view's per-row subqueries: what
    /// a page, a count and a total are computed from. A fixed number of
    /// statements whatever the number of notes.
    async fn list_entries(
        &self,
        owner_id: i64,
        filter: &InvoiceFilter,
    ) -> DomainResult<Vec<InvoiceEntry>>;
    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<InvoiceView>>;
    /// Invoices of the account among `ids`, in no particular order; unknown
    /// or foreign ids are simply absent.
    async fn find_many(&self, owner_id: i64, ids: &[i64]) -> DomainResult<Vec<InvoiceView>>;
    /// Direction of each account invoice among `ids` (one narrow query, no
    /// views); unknown or foreign ids are simply absent.
    async fn directions_of(
        &self,
        owner_id: i64,
        ids: &[i64],
    ) -> DomainResult<HashMap<i64, InvoiceDirection>>;
    async fn exists(&self, owner_id: i64, id: i64) -> DomainResult<bool>;
    /// The sequence value the next note of the given direction and kind
    /// would get (read-only: nothing is consumed). Payment notes only have
    /// the fiscal sequence.
    async fn next_sequence_value(
        &self,
        owner_id: i64,
        direction: InvoiceDirection,
        fiscal: bool,
    ) -> DomainResult<i64>;
    async fn last_exchange_rate(
        &self,
        owner_id: i64,
        direction: InvoiceDirection,
        currency_code: &str,
        rate_currency_code: &str,
    ) -> DomainResult<Option<f64>>;
    /// Whether a payment note of the supplier (`client_id`) already carries
    /// `reference` (supplier references are unique per account and supplier).
    async fn supplier_reference_exists(
        &self,
        owner_id: i64,
        client_id: i64,
        reference: &str,
        exclude_id: Option<i64>,
    ) -> DomainResult<bool>;
    /// Stores the invoice; it gets the next number of its direction's
    /// sequence in the same transaction, whatever `draft.invoice_number`
    /// says.
    async fn create(&self, owner_id: i64, draft: &InvoiceDraft) -> DomainResult<i64>;
    async fn update(&self, owner_id: i64, id: i64, draft: &InvoiceDraft) -> DomainResult<bool>;
    async fn set_status(&self, owner_id: i64, id: i64, status: InvoiceStatus)
    -> DomainResult<bool>;
    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<Option<Vec<String>>>;
    /// Stores the outcome of an email attempt; false when nothing changed
    /// (the invoice is gone, or it was already emailed: that outcome is final).
    /// The outcome is definite, so the attempt marker is cleared with it,
    /// unless `message_may_have_left` (the delivery timed out): then the
    /// marker stays and the invoice is left unconfirmed.
    async fn record_email(
        &self,
        owner_id: i64,
        id: i64,
        email: &InvoiceEmail,
        message_may_have_left: bool,
    ) -> DomainResult<bool>;
    /// Atomically claims the right to email the invoice until `until` and
    /// marks the attempt as started at `now`; false when it was already
    /// emailed, another send holds a claim still valid at `now`, or an
    /// earlier attempt is unconfirmed (an attempt marker with no claim) and
    /// `confirm_resend` is not set. `record_email` and `release_email_claim`
    /// free the claim.
    async fn claim_email(
        &self,
        owner_id: i64,
        id: i64,
        now: DateTime<Utc>,
        until: DateTime<Utc>,
        confirm_resend: bool,
    ) -> DomainResult<bool>;
    /// Frees the claim and the attempt marker of a send that never reached
    /// the mail server.
    async fn release_email_claim(&self, owner_id: i64, id: i64) -> DomainResult<()>;
}

#[async_trait]
pub trait AttachmentRepository: Send + Sync {
    async fn list(&self, owner_id: i64, invoice_id: i64) -> DomainResult<Vec<Attachment>>;
    /// Attachments, with their storage names and in upload order, of the
    /// account's invoices among `invoice_ids`, in one query. Invoices without
    /// attachments (or foreign ones) have no entry.
    async fn list_stored_many(
        &self,
        owner_id: i64,
        invoice_ids: &[i64],
    ) -> DomainResult<HashMap<i64, Vec<StoredAttachment>>>;
    /// Attachments of an invoice with their storage names, in upload order.
    async fn list_stored(
        &self,
        owner_id: i64,
        invoice_id: i64,
    ) -> DomainResult<Vec<StoredAttachment>>;
    async fn find(
        &self,
        owner_id: i64,
        invoice_id: i64,
        id: i64,
    ) -> DomainResult<Option<StoredAttachment>>;
    async fn create(
        &self,
        owner_id: i64,
        invoice_id: i64,
        attachment: &NewAttachment,
    ) -> DomainResult<Attachment>;
    /// Turns the email flag of one attachment on or off; `None` when it is
    /// not an attachment of that invoice.
    async fn set_send_by_email(
        &self,
        owner_id: i64,
        invoice_id: i64,
        id: i64,
        send_by_email: bool,
    ) -> DomainResult<Option<Attachment>>;
    async fn delete(&self, owner_id: i64, invoice_id: i64, id: i64)
    -> DomainResult<Option<String>>;
}

/// Durable export queue. Every method that changes a job after it was
/// claimed is fenced by the attempt number returned by `claim`.
#[async_trait]
pub trait ExportRepository: Send + Sync {
    /// Queues a job, or returns the job with the same owner, requester and
    /// selection that is still queued or running.
    async fn enqueue(&self, request: &NewExport) -> DomainResult<Export>;
    /// Newest first.
    async fn list(&self, owner_id: i64, requested_by: i64) -> DomainResult<Vec<Export>>;
    async fn find(&self, owner_id: i64, requested_by: i64, id: i64)
    -> DomainResult<Option<Export>>;
    async fn delete(&self, owner_id: i64, requested_by: i64, id: i64) -> DomainResult<bool>;
    /// Takes the oldest queued job (or a running one whose lease expired),
    /// marks it running for `lease_seconds` and counts the attempt. Jobs whose
    /// lease expired after the last allowed attempt are failed instead.
    async fn claim(&self, lease_seconds: i64) -> DomainResult<Option<Export>>;
    async fn complete(
        &self,
        id: i64,
        attempt: i32,
        size_bytes: i64,
        record_count: i64,
    ) -> DomainResult<bool>;
    /// Back to the queue when `retry` and attempts remain, otherwise failed.
    async fn fail(&self, id: i64, attempt: i32, code: ErrorCode, retry: bool)
    -> DomainResult<bool>;
    /// Marks expired every finished export that finished before
    /// `finished_before`; returns their ids.
    async fn expire(&self, finished_before: DateTime<Utc>) -> DomainResult<Vec<i64>>;
}

/// Writes export archives to their permanent place and removes them. Each
/// attempt has its own file, so a late attempt never replaces the file of
/// the attempt that completed the job.
#[async_trait]
pub trait ExportArchiver: Send + Sync {
    /// Writes the file of `bundle.attempt` atomically; returns its size.
    async fn write(&self, bundle: ExportBundle) -> DomainResult<i64>;
    /// Starts a movement CSV so a worker can append bounded pages as it reads them.
    async fn begin_movement_csv(
        &self,
        bundle: ExportBundle,
    ) -> DomainResult<Box<dyn MovementExportWriter>>;
    /// Removes the file of one attempt.
    async fn remove_attempt(&self, export_id: i64, attempt: i32) -> DomainResult<()>;
    /// Removes every file of the export.
    async fn remove(&self, export_id: i64) -> DomainResult<()>;
    /// Removes unfinished files left by attempts that died; returns how many.
    async fn sweep_partials(&self) -> DomainResult<usize>;
}

#[async_trait]
pub trait MovementExportWriter: Send {
    async fn write_page(
        &mut self,
        movements: &[BankMovement],
        bank_accounts: &[BankAccount],
    ) -> DomainResult<()>;
    async fn finish(self: Box<Self>) -> DomainResult<i64>;
    async fn abort(self: Box<Self>) -> DomainResult<()>;
}

/// Wakes the export worker after a job was queued.
pub trait ExportQueue: Send + Sync {
    fn wake(&self);
}

#[async_trait]
pub trait SettingsRepository: Send + Sync {
    async fn find(&self, owner_id: i64) -> DomainResult<Option<Settings>>;
    async fn save(&self, owner_id: i64, settings: &Settings) -> DomainResult<Settings>;
}

#[async_trait]
pub trait FileStorage: Send + Sync {
    async fn save(&self, bytes: &[u8]) -> DomainResult<String>;
    async fn read(&self, stored_name: &str) -> DomainResult<Vec<u8>>;
    async fn delete(&self, stored_name: &str) -> DomainResult<()>;
}

#[async_trait]
pub trait UploadSource: Send {
    async fn next_file(&mut self) -> DomainResult<Option<UploadedFile>>;
}

pub trait PasswordHasher: Send + Sync {
    fn hash(&self, password: &str) -> DomainResult<String>;
    fn verify(&self, password: &str, hash: &str) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenClaims {
    pub user_id: i64,
    pub session_id: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MfaTokenClaims {
    pub user_id: i64,
    pub token_id: String,
}

pub trait TokenService: Send + Sync {
    fn issue(&self, user_id: i64, session_id: i64) -> DomainResult<IssuedToken>;
    /// Short-lived token that only proves the password step of a login.
    fn issue_mfa(&self, user_id: i64) -> DomainResult<IssuedToken>;
    /// Claims of a valid, unexpired MFA token; anything else is invalid.
    fn verify_mfa(&self, token: &str) -> DomainResult<MfaTokenClaims>;
    /// Random numeric one-time code.
    fn new_email_code(&self) -> DomainResult<String>;
    fn hash_email_code(&self, user_id: i64, purpose: EmailPurpose, code: &str) -> String;
    fn verify(&self, token: &str) -> DomainResult<TokenClaims>;
    fn verify_ignoring_expiry(&self, token: &str) -> DomainResult<TokenClaims>;
    fn new_refresh_token(&self) -> DomainResult<String>;
    fn hash_refresh_token(&self, token: &str) -> String;
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewSession {
    pub user_id: i64,
    pub refresh_token_hash: String,
    pub expires_at: DateTime<Utc>,
    pub client_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredSession {
    pub id: i64,
    pub user_id: i64,
    pub refresh_token_hash: String,
    pub expires_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

impl StoredSession {
    pub fn is_active(&self, now: DateTime<Utc>) -> bool {
        self.revoked_at.is_none() && self.expires_at > now
    }
}

/// Removal of rows that can never be used again. Every method deletes at
/// most `limit` rows per call and returns how many it removed, so a first run
/// over a large table never holds a long lock; callers repeat until a call
/// removes fewer than `limit`. Safe to run from two replicas at once.
#[async_trait]
pub trait MaintenanceStore: Send + Sync {
    /// Deletes sessions that were revoked, or whose absolute lifetime ended,
    /// before `cutoff`. A session that can still be refreshed is never touched.
    async fn purge_sessions(&self, cutoff: DateTime<Utc>, limit: i64) -> DomainResult<u64>;
    /// Deletes WebAuthn challenges that expired before `cutoff`.
    async fn purge_challenges(&self, cutoff: DateTime<Utc>, limit: i64) -> DomainResult<u64>;
}

#[async_trait]
pub trait SessionRepository: Send + Sync {
    async fn create(&self, session: NewSession) -> DomainResult<StoredSession>;
    async fn find(&self, id: i64) -> DomainResult<Option<StoredSession>>;
    /// Loads the owner of a session that is neither revoked nor expired.
    async fn find_active_user(
        &self,
        id: i64,
        user_id: i64,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<User>>;
    /// Swaps the refresh hash only while the session is active and still
    /// holds `current_hash`; returns whether this call performed the swap.
    async fn rotate(
        &self,
        id: i64,
        current_hash: &str,
        new_hash: &str,
        now: DateTime<Utc>,
    ) -> DomainResult<bool>;
    async fn revoke(&self, id: i64, user_id: i64, now: DateTime<Utc>) -> DomainResult<()>;
    /// Revokes every active session of the user except `keep`, when given.
    async fn revoke_all(
        &self,
        user_id: i64,
        keep: Option<i64>,
        now: DateTime<Utc>,
    ) -> DomainResult<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateScope {
    Login,
    LoginUser,
    Refresh,
    MfaVerify,
    MfaToken,
    MfaUser,
    EmailSend,
    EmailVerify,
    SmtpTest,
    SmtpOAuth,
    PasskeyLogin,
    /// Counts uses, not failures: every start of a usernameless sign-in
    /// stores a challenge row, so this is an abuse bound on usage. It is
    /// reset together with `PasskeyLogin` by a successful sign-in.
    PasskeyLoginStart,
    Setup,
    PasswordChange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RatePolicy {
    pub max_failures: u32,
    pub window: std::time::Duration,
}

const RATE_WINDOW: std::time::Duration = std::time::Duration::from_secs(15 * 60);
const SMTP_TEST_WINDOW: std::time::Duration = std::time::Duration::from_secs(10 * 60);

impl RateScope {
    pub const ALL: [RateScope; 14] = [
        Self::Login,
        Self::LoginUser,
        Self::Refresh,
        Self::MfaVerify,
        Self::MfaToken,
        Self::MfaUser,
        Self::EmailSend,
        Self::EmailVerify,
        Self::SmtpTest,
        Self::SmtpOAuth,
        Self::PasskeyLogin,
        Self::PasskeyLoginStart,
        Self::Setup,
        Self::PasswordChange,
    ];

    pub fn default_policy(self) -> RatePolicy {
        let max_failures = match self {
            Self::Login
            | Self::Refresh
            | Self::MfaVerify
            | Self::MfaToken
            | Self::PasskeyLogin
            | Self::Setup
            | Self::PasswordChange => 5,
            Self::LoginUser | Self::MfaUser => 20,
            Self::EmailSend => 3,
            Self::EmailVerify => 10,
            // Usage budget (see the variant): sized so that about 20 active
            // users behind one shared address stay under it.
            Self::PasskeyLoginStart => 300,
            Self::SmtpTest | Self::SmtpOAuth => 5,
        };
        let window = match self {
            Self::SmtpTest | Self::SmtpOAuth => SMTP_TEST_WINDOW,
            _ => RATE_WINDOW,
        };
        RatePolicy {
            max_failures,
            window,
        }
    }
}

/// Counts failed attempts per scope and key inside a fixed window.
pub trait RateLimiter: Send + Sync {
    /// `Err(retry_after)` while the key has used up its failures.
    fn check(&self, scope: RateScope, key: &str) -> Result<(), std::time::Duration>;
    fn record_failure(&self, scope: RateScope, key: &str);
    fn reset(&self, scope: RateScope, key: &str);
}

/// Everything stored about an account's email and second factor.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SecurityRecord {
    pub email: Option<String>,
    pub email_verified: bool,
    pub mfa_secret: Option<Vec<u8>>,
    pub mfa_pending_secret: Option<Vec<u8>>,
    pub mfa_enabled: bool,
    pub mfa_last_step: Option<i64>,
}

#[async_trait]
pub trait SecurityRepository: Send + Sync {
    async fn find(&self, user_id: i64) -> DomainResult<SecurityRecord>;
    /// Stores an unverified email; any number of accounts may hold the same one.
    async fn set_email(&self, user_id: i64, email: &str) -> DomainResult<()>;
    /// Verifies `email` only while it is still the account's email;
    /// `EmailTaken` when another account already verified it.
    async fn mark_email_verified(
        &self,
        user_id: i64,
        email: &str,
        now: DateTime<Utc>,
    ) -> DomainResult<bool>;
    async fn set_pending_secret(&self, user_id: i64, sealed: &[u8]) -> DomainResult<()>;
    /// Moves the pending secret to active and records the consumed step.
    async fn enable_mfa(&self, user_id: i64, step: i64, now: DateTime<Utc>) -> DomainResult<bool>;
    async fn disable_mfa(&self, user_id: i64) -> DomainResult<()>;
    /// Records `step` only when it is newer than the last accepted one.
    async fn claim_step(&self, user_id: i64, step: i64) -> DomainResult<bool>;
}

/// A passkey to store: the credential id is what the browser presents at sign-in.
#[derive(Debug, Clone, PartialEq)]
pub struct NewPasskey {
    pub user_id: i64,
    pub credential_id: Vec<u8>,
    /// The serialized credential (public key, counter, flags).
    pub credential: serde_json::Value,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredPasskey {
    pub id: i64,
    pub user_id: i64,
    pub credential_id: Vec<u8>,
    pub credential: serde_json::Value,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

#[async_trait]
pub trait PasskeyRepository: Send + Sync {
    /// `PasskeyAlreadyRegistered` when the credential id is already stored.
    async fn insert(&self, passkey: NewPasskey) -> DomainResult<StoredPasskey>;
    /// The account's passkeys, oldest first.
    async fn list(&self, user_id: i64) -> DomainResult<Vec<StoredPasskey>>;
    /// Removes the passkey only when it belongs to `user_id`; false when it does not.
    async fn delete(&self, user_id: i64, id: i64) -> DomainResult<bool>;
    /// The passkey a browser presented at sign-in, whoever owns it.
    async fn find_by_credential_id(
        &self,
        credential_id: &[u8],
    ) -> DomainResult<Option<StoredPasskey>>;
    /// Stores the credential as updated by a sign-in (counter, backup state)
    /// and stamps `last_used_at` with `used_at`.
    async fn record_use(
        &self,
        id: i64,
        credential: &serde_json::Value,
        used_at: DateTime<Utc>,
    ) -> DomainResult<()>;
}

/// The server-side state of a started WebAuthn ceremony.
#[derive(Debug, Clone, PartialEq)]
pub struct NewChallenge {
    pub id: Uuid,
    /// `None` for the usernameless sign-in, where the account is not known yet.
    pub user_id: Option<i64>,
    pub kind: ChallengeKind,
    pub state: serde_json::Value,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredChallenge {
    pub user_id: Option<i64>,
    pub state: serde_json::Value,
}

#[async_trait]
pub trait WebauthnChallengeStore: Send + Sync {
    async fn issue(&self, challenge: NewChallenge) -> DomainResult<()>;
    /// Removes the challenge and returns it, so it works exactly once; `None`
    /// when it does not exist, is of another kind, or expired before `now`.
    async fn consume(
        &self,
        id: Uuid,
        kind: ChallengeKind,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<StoredChallenge>>;
}

/// A registration ceremony the browser has to answer.
#[derive(Debug, Clone, PartialEq)]
pub struct PasskeyRegistrationStart {
    /// The WebAuthn `publicKey` creation options, as the browser expects them.
    pub options: serde_json::Value,
    /// Opaque state to keep server-side until the browser answers.
    pub state: serde_json::Value,
}

/// A usernameless sign-in ceremony the browser has to answer.
#[derive(Debug, Clone, PartialEq)]
pub struct PasskeyAuthenticationStart {
    /// The WebAuthn `publicKey` request options, as the browser expects them.
    pub options: serde_json::Value,
    /// Opaque state to keep server-side until the browser answers.
    pub state: serde_json::Value,
}

/// Who a sign-in answer claims to be, before it is verified.
#[derive(Debug, Clone, PartialEq)]
pub struct PresentedCredential {
    pub user_handle: Uuid,
    pub credential_id: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VerifiedPasskey {
    pub credential_id: Vec<u8>,
    pub credential: serde_json::Value,
}

/// The WebAuthn relying party: builds ceremonies and verifies the browser's answers.
pub trait PasskeyEngine: Send + Sync {
    /// Starts a registration asking for a discoverable credential with user
    /// verification; `exclude` lists the credential ids already registered.
    fn start_registration(
        &self,
        user_handle: Uuid,
        username: &str,
        display_name: &str,
        exclude: &[Vec<u8>],
    ) -> DomainResult<PasskeyRegistrationStart>;
    /// `PasskeyRegistrationFailed` when the answer does not verify against `state`.
    fn finish_registration(
        &self,
        response: &serde_json::Value,
        state: &serde_json::Value,
    ) -> DomainResult<VerifiedPasskey>;
    /// Starts a usernameless sign-in: no allowed credentials, user verification required.
    fn start_authentication(&self) -> DomainResult<PasskeyAuthenticationStart>;
    /// Reads the credential id and user handle out of the browser's answer.
    /// `PasskeyAuthenticationFailed` when the answer is malformed.
    fn identify_authentication(
        &self,
        response: &serde_json::Value,
    ) -> DomainResult<PresentedCredential>;
    /// Verifies the answer against `state` and the `stored` credential and
    /// returns the credential with its counter and backup state brought up to
    /// date. `PasskeyAuthenticationFailed` when it does not verify.
    fn finish_authentication(
        &self,
        response: &serde_json::Value,
        state: &serde_json::Value,
        stored: &serde_json::Value,
    ) -> DomainResult<serde_json::Value>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewEmailCode {
    pub user_id: i64,
    pub purpose: EmailPurpose,
    pub code_hash: String,
    pub target_email: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredEmailCode {
    pub id: i64,
    pub code_hash: String,
    pub target_email: String,
}

#[async_trait]
pub trait EmailCodeRepository: Send + Sync {
    /// Stores the code and invalidates every earlier one of the same user and purpose.
    async fn issue(&self, code: NewEmailCode) -> DomainResult<()>;
    /// Counts one attempt against the newest usable code and returns it;
    /// `None` when there is none, it expired, or its attempts are used up.
    async fn take_attempt(
        &self,
        user_id: i64,
        purpose: EmailPurpose,
        now: DateTime<Utc>,
        max_attempts: i32,
    ) -> DomainResult<Option<StoredEmailCode>>;
    /// Marks the code used; false when it already was.
    async fn consume(&self, id: i64, now: DateTime<Utc>) -> DomainResult<bool>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailMessage {
    pub to: String,
    /// Copied in: listed in the message headers, every one can see them.
    pub cc: Vec<String>,
    /// Blind copied in: receive the message but are not in its headers.
    pub bcc: Vec<String>,
    pub subject: String,
    pub body: String,
    /// Files sent along with the message, in order.
    pub attachments: Vec<EmailAttachment>,
}

/// One file sent along with an email.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailAttachment {
    pub file_name: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// An invoice rendered as a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedInvoice {
    pub file_name: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Renders an invoice document (the PDF the download endpoint serves).
pub trait InvoiceRenderer: Send + Sync {
    fn render(&self, document: &super::invoices::InvoiceDocument) -> RenderedInvoice;
}

#[async_trait]
pub trait Mailer: Send + Sync {
    /// False when no SMTP server is configured.
    fn available(&self) -> bool;
    /// Sends one message. A failure is `email.send_failed`; whether the
    /// message may nevertheless have been accepted is in
    /// `Failure::outcome_unknown` for the errors of the send itself.
    async fn send(&self, message: EmailMessage) -> DomainResult<()>;
    /// Sends one message after establishing and checking a session first, so
    /// that every failure to reach, enter or authenticate at the server is a
    /// definite "not sent" and only a failure of the send itself can be an
    /// unknown outcome. It costs one more session per message, so only a
    /// delivery that acts on the distinction (the invoice email) asks for
    /// it. A mailer with no session to check just sends.
    async fn send_with_known_outcome(&self, message: EmailMessage) -> DomainResult<()> {
        self.send(message).await
    }
}

/// Seals secrets (such as an SMTP password) with the server's key.
pub trait SecretSealer: Send + Sync {
    /// False when no encryption key is configured.
    fn available(&self) -> bool;
    fn seal(&self, plain: &[u8]) -> DomainResult<Vec<u8>>;
    fn open(&self, sealed: &[u8]) -> DomainResult<Vec<u8>>;
}

/// Recurring invoice templates and their run history. Every method that takes
/// an `owner_id` is scoped to that account; the claim methods are for the
/// scheduler and work across accounts.
#[async_trait]
pub trait RecurringInvoiceRepository: Send + Sync {
    async fn list(
        &self,
        owner_id: i64,
        client_id: Option<i64>,
    ) -> DomainResult<Vec<RecurringInvoice>>;
    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<RecurringInvoice>>;
    async fn create(
        &self,
        owner_id: i64,
        draft: &RecurringDraft,
        next_run_at: Option<DateTime<Utc>>,
    ) -> DomainResult<RecurringInvoice>;
    async fn update(
        &self,
        owner_id: i64,
        id: i64,
        draft: &RecurringDraft,
        next_run_at: Option<DateTime<Utc>>,
    ) -> DomainResult<Option<RecurringInvoice>>;
    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool>;
    /// Pauses or resumes; `next_run_at` is the already computed next run.
    async fn set_active(
        &self,
        owner_id: i64,
        id: i64,
        active: bool,
        next_run_at: Option<DateTime<Utc>>,
    ) -> DomainResult<Option<RecurringInvoice>>;
    async fn set_auto_send(
        &self,
        owner_id: i64,
        id: i64,
        auto_send: bool,
    ) -> DomainResult<Option<RecurringInvoice>>;
    /// Newest first, at most `limit`.
    async fn list_runs(
        &self,
        owner_id: i64,
        id: i64,
        limit: i64,
    ) -> DomainResult<Vec<RecurringRun>>;
    /// Atomically takes one active template due at `now` that no live lease
    /// holds, leasing it until `lease_until`.
    async fn claim_due(
        &self,
        now: DateTime<Utc>,
        lease_until: DateTime<Utc>,
    ) -> DomainResult<Option<RecurringInvoice>>;
    /// Records the outcome of a period; `None` when that period of the
    /// template already has a run (nothing is written).
    async fn record_run(&self, run: &NewRun) -> DomainResult<Option<RecurringRun>>;
    /// The run of a period of the template, if it exists.
    async fn find_run(
        &self,
        recurring_id: i64,
        period_key: &str,
    ) -> DomainResult<Option<RecurringRun>>;
    /// Creates the invoice of a period and records its run (status
    /// `created`, linked to the invoice) in ONE transaction: both exist or
    /// neither. A period whose run is a `failed` one without an invoice is
    /// taken over by this attempt (the run becomes `created`); `None` when
    /// the period already has any other run, and nothing is written then. The run is inserted first, so a concurrent
    /// attempt for the same period waits on the unique key and then yields
    /// `None`.
    async fn record_run_with_invoice(
        &self,
        owner_id: i64,
        draft: &InvoiceDraft,
        run: &NewRun,
    ) -> DomainResult<Option<RecurringRun>>;
    /// Stores how the automatic email of a run's invoice went (`sent` or
    /// `failed`, with the reason of a failure).
    async fn set_run_email_status(
        &self,
        run_id: i64,
        email_status: &str,
        error: Option<&str>,
    ) -> DomainResult<()>;
    /// Sets the next run, stamps the last one and releases the lease.
    async fn advance(
        &self,
        id: i64,
        next_run_at: Option<DateTime<Utc>>,
        last_run_at: Option<DateTime<Utc>>,
    ) -> DomainResult<()>;
    /// Holds the template's lease until `until` without moving its schedule:
    /// the same period is claimed again only after that instant. Only the
    /// claim that still owns the lease (`held_until`, the value it was
    /// claimed with) moves it; false when the template moved on meanwhile.
    async fn postpone(
        &self,
        id: i64,
        held_until: DateTime<Utc>,
        until: DateTime<Utc>,
    ) -> DomainResult<bool>;
    /// Replaces the error shown on the period's run while it is still a
    /// failed run without an invoice; a run that has an invoice is never
    /// touched. False when nothing changed.
    async fn update_failed_run_error(
        &self,
        recurring_id: i64,
        period_key: &str,
        error: &str,
    ) -> DomainResult<bool>;
}

/// What deleting a mail template came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateDeletion {
    Deleted,
    NotFound,
    /// Recurring templates (by name) still use it: nothing was deleted.
    InUse(Vec<String>),
}

/// An account's email templates. Every method is keyed by the account, so a
/// template of another account is never reached.
#[async_trait]
pub trait MailTemplateRepository: Send + Sync {
    /// Default first, then by name.
    async fn list(&self, account_id: i64) -> DomainResult<Vec<MailTemplate>>;
    async fn find(&self, account_id: i64, id: i64) -> DomainResult<Option<MailTemplate>>;
    async fn find_default(&self, account_id: i64) -> DomainResult<Option<MailTemplate>>;
    /// Adds a template; the account's first one becomes its default.
    async fn create(
        &self,
        account_id: i64,
        draft: &MailTemplateDraft,
    ) -> DomainResult<MailTemplate>;
    /// Replaces a template's content (never its default flag); `None` when
    /// it does not exist.
    async fn update(
        &self,
        account_id: i64,
        id: i64,
        draft: &MailTemplateDraft,
    ) -> DomainResult<Option<MailTemplate>>;
    /// Deletes a template nobody uses; deleting the default promotes the
    /// oldest remaining one, in the same transaction.
    async fn delete(&self, account_id: i64, id: i64) -> DomainResult<TemplateDeletion>;
    /// Makes `id` the account's only default, atomically. `None` when the
    /// template does not exist.
    async fn set_default(&self, account_id: i64, id: i64) -> DomainResult<Option<MailTemplate>>;
}

/// What deleting a sender came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SenderDeletion {
    Deleted,
    NotFound,
    /// Recurring templates (by name) still use it: nothing was deleted.
    InUse(Vec<String>),
}

/// An account's outgoing mail senders. The password only travels sealed.
/// Every method is keyed by the account, so a sender of another account is
/// never reached.
#[async_trait]
pub trait MailSenderRepository: Send + Sync {
    /// Default first, then by name.
    async fn list(&self, account_id: i64) -> DomainResult<Vec<StoredMailSender>>;
    async fn find(&self, account_id: i64, id: i64) -> DomainResult<Option<StoredMailSender>>;
    async fn find_default(&self, account_id: i64) -> DomainResult<Option<StoredMailSender>>;
    /// Adds a sender; the account's first one becomes its default.
    async fn create(
        &self,
        account_id: i64,
        name: &str,
        stored: &StoredAccountSmtp,
    ) -> DomainResult<StoredMailSender>;
    /// Replaces a sender's name and settings (never its default flag or its
    /// auth method: a row of the other auth method is `SmtpMicrosoftFixed`).
    /// `None` when the sender does not exist.
    async fn update(
        &self,
        account_id: i64,
        id: i64,
        name: &str,
        stored: &StoredAccountSmtp,
    ) -> DomainResult<Option<StoredMailSender>>;
    /// Deletes a sender nobody uses; deleting the default promotes the
    /// oldest remaining one, in the same transaction.
    async fn delete(&self, account_id: i64, id: i64) -> DomainResult<SenderDeletion>;
    /// Makes `id` the account's only default, atomically. `None` when the
    /// sender does not exist.
    async fn set_default(&self, account_id: i64, id: i64)
    -> DomainResult<Option<StoredMailSender>>;
}

/// What Microsoft returns to start a device code authorization.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceCode {
    /// A secret: whoever holds it can redeem the user's grant.
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

impl std::fmt::Debug for DeviceCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceCode")
            .field("device_code", &"<redacted>")
            .field("user_code", &self.user_code)
            .field("verification_uri", &self.verification_uri)
            .field("expires_in", &self.expires_in)
            .field("interval", &self.interval)
            .finish()
    }
}

/// Tokens granted by Microsoft. `email` is the mailbox the id token names;
/// a refresh may not carry one.
#[derive(Clone, PartialEq, Eq)]
pub struct OAuthTokens {
    pub access: String,
    pub refresh: String,
    pub expires_in: i64,
    pub email: Option<String>,
}

impl std::fmt::Debug for OAuthTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthTokens")
            .field("access", &"<redacted>")
            .field("refresh", &"<redacted>")
            .field("expires_in", &self.expires_in)
            .field("email", &self.email)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DevicePoll {
    Pending,
    SlowDown,
    Declined,
    Expired,
    Granted(OAuthTokens),
    /// Microsoft refused for another reason; the text is safe to show.
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshOutcome {
    Granted(OAuthTokens),
    /// The refresh token was revoked or expired: the user must connect again.
    InvalidGrant,
}

/// Microsoft identity platform, device code flow (public client, no secret).
#[async_trait]
pub trait MicrosoftOAuth: Send + Sync {
    /// False when the server has no `MS_OAUTH_CLIENT_ID`.
    fn available(&self) -> bool;
    async fn start_device_code(&self) -> DomainResult<DeviceCode>;
    async fn poll(&self, device_code: &str) -> DomainResult<DevicePoll>;
    async fn refresh(&self, refresh_token: &str) -> DomainResult<RefreshOutcome>;
}

/// A device code authorization in progress.
#[derive(Clone, PartialEq, Eq)]
pub struct OAuthSession {
    pub id: String,
    pub account_id: i64,
    pub sender_id: i64,
    pub user_id: i64,
    pub device_code_sealed: Vec<u8>,
    pub expires_at: DateTime<Utc>,
    pub interval_seconds: i64,
    pub next_poll_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

impl std::fmt::Debug for OAuthSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthSession")
            .field("id", &self.id)
            .field("account_id", &self.account_id)
            .field("sender_id", &self.sender_id)
            .field("user_id", &self.user_id)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// The sealed tokens of a connected mailbox.
#[derive(Clone, PartialEq, Eq)]
pub struct StoredOAuth {
    pub refresh_sealed: Vec<u8>,
    pub access_sealed: Option<Vec<u8>>,
    pub access_expires_at: Option<DateTime<Utc>>,
    pub email: String,
    pub status: OauthStatus,
}

impl std::fmt::Debug for StoredOAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredOAuth")
            .field("email", &self.email)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

/// What a granted authorization stores: the fixed Outlook settings and the
/// sealed tokens. The sender's name and `from_name` are kept by the
/// repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicrosoftConnection {
    pub email: String,
    pub refresh_sealed: Vec<u8>,
    pub access_sealed: Vec<u8>,
    pub access_expires_at: DateTime<Utc>,
}

/// An exclusive hold on one sender's stored tokens (a database row lock
/// inside a transaction). Dropping it without storing rolls back.
#[async_trait]
pub trait OAuthTokenLock: Send {
    fn tokens(&self) -> &StoredOAuth;
    /// Stores the refreshed (rotated) tokens and releases the lock.
    async fn store(
        self: Box<Self>,
        refresh_sealed: Vec<u8>,
        access_sealed: Vec<u8>,
        access_expires_at: DateTime<Utc>,
    ) -> DomainResult<()>;
    /// Marks the connection `reconnect_required` and releases the lock.
    async fn require_reconnect(self: Box<Self>) -> DomainResult<()>;
}

/// Sessions and tokens of the Microsoft connection of a sender.
#[async_trait]
pub trait SmtpOAuthRepository: Send + Sync {
    /// Stores a session, dropping the sender's earlier ones and every
    /// expired one.
    async fn create_session(&self, session: &OAuthSession, now: DateTime<Utc>) -> DomainResult<()>;
    async fn find_session(&self, id: &str) -> DomainResult<Option<OAuthSession>>;
    /// Atomically takes the right to call Microsoft: true only when the
    /// session's `next_poll_at` has passed, moving it to `next_poll_at`.
    async fn claim_poll(
        &self,
        id: &str,
        now: DateTime<Utc>,
        next_poll_at: DateTime<Utc>,
    ) -> DomainResult<bool>;
    async fn reschedule_session(
        &self,
        id: &str,
        interval_seconds: i64,
        next_poll_at: DateTime<Utc>,
    ) -> DomainResult<()>;
    async fn delete_session(&self, id: &str) -> DomainResult<()>;
    /// Turns the sender into the connected mailbox (password cleared,
    /// enabled) and deletes the session, in one transaction.
    async fn connect(
        &self,
        account_id: i64,
        sender_id: i64,
        session_id: &str,
        connection: &MicrosoftConnection,
    ) -> DomainResult<MailSender>;
    /// Drops the tokens and disables the sender (password auth again).
    async fn disconnect(&self, account_id: i64, sender_id: i64) -> DomainResult<()>;
    /// Locks the sender's tokens; `None` when it has no Microsoft connection.
    async fn lock_tokens(
        &self,
        account_id: i64,
        sender_id: i64,
    ) -> DomainResult<Option<Box<dyn OAuthTokenLock>>>;
}

/// Resolves a host name to its IP addresses; empty when it cannot.
#[async_trait]
pub trait HostResolver: Send + Sync {
    async fn resolve(&self, host: &str) -> Vec<std::net::IpAddr>;
}

/// Builds a mailer that sends through one account's SMTP server.
pub trait MailerFactory: Send + Sync {
    fn build(&self, smtp: &AccountSmtp, password: Option<&str>) -> DomainResult<Arc<dyn Mailer>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotpEnrollment {
    pub secret: String,
    pub otpauth_url: String,
    pub qr_png_base64: String,
    pub sealed_secret: Vec<u8>,
}

pub trait TotpEngine: Send + Sync {
    /// False when no encryption key is configured.
    fn available(&self) -> bool;
    fn enroll(&self, username: &str) -> DomainResult<TotpEnrollment>;
    /// Step of the accepted code (skew of one step), or `None`.
    fn verify(
        &self,
        sealed_secret: &[u8],
        code: &str,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<i64>>;
}

/// Durable backup settings, history and queue. At most one backup is pending
/// or running at a time; every time-dependent method takes `now` so the
/// worker and its tests share one clock.
#[async_trait]
pub trait BackupRepository: Send + Sync {
    async fn settings(&self) -> DomainResult<BackupSettings>;
    /// Replaces the schedule and the persisted next run (`None` clears it).
    async fn save_settings(
        &self,
        schedule: &BackupSchedule,
        next_run_at: Option<DateTime<Utc>>,
    ) -> DomainResult<BackupSettings>;
    /// Saves the schedule and computes the next run in one transaction that
    /// locks the settings row (see `BackupSchedule::next_run_when_saved`), so
    /// a concurrent claim cannot be overwritten with a stale value.
    async fn update_schedule(
        &self,
        schedule: &BackupSchedule,
        now: DateTime<Utc>,
    ) -> DomainResult<BackupSettings>;
    /// Atomically, when scheduling is enabled and `next_run_at <= now` and
    /// no backup is pending or running: moves `next_run_at` to the schedule's
    /// next run after `now` (one catch-up run, whatever slots were missed)
    /// and inserts a running scheduled backup holding a lease until
    /// `lease_until`. `None` when nothing is due or another backup is active
    /// (the due run stays due).
    async fn claim_scheduled(
        &self,
        now: DateTime<Utc>,
        lease_until: DateTime<Utc>,
    ) -> DomainResult<Option<Backup>>;
    /// Queues a manual backup as pending; `backup.already_running` when one
    /// is already pending or running.
    async fn enqueue_manual(&self, created_by: i64) -> DomainResult<Backup>;
    /// Takes the oldest pending backup, marks it running with a lease.
    async fn claim_manual(
        &self,
        now: DateTime<Utc>,
        lease_until: DateTime<Utc>,
    ) -> DomainResult<Option<Backup>>;
    /// Fenced by the running status: `false` when the backup is no longer
    /// running (its lease expired and it was failed, or it was deleted).
    async fn mark_succeeded(
        &self,
        id: i64,
        file_name: &str,
        size_bytes: i64,
        sha256: &str,
        now: DateTime<Utc>,
    ) -> DomainResult<bool>;
    async fn mark_failed(&self, id: i64, error: &str, now: DateTime<Utc>) -> DomainResult<bool>;
    /// Extends the lease of a running backup (heartbeat while it is being
    /// written); `false` when the backup is no longer running.
    async fn renew_lease(&self, id: i64, lease_until: DateTime<Utc>) -> DomainResult<bool>;
    /// Fails every running backup whose lease ended before `now`; returns
    /// their ids (their temporary files are named after the id).
    async fn expire_stale(&self, now: DateTime<Utc>) -> DomainResult<Vec<i64>>;
    /// Newest first.
    async fn list(&self) -> DomainResult<Vec<Backup>>;
    async fn find(&self, id: i64) -> DomainResult<Option<Backup>>;
    /// Deletes a finished backup row; `false` when it does not exist or is
    /// still pending or running.
    async fn delete(&self, id: i64) -> DomainResult<bool>;
}

/// What an archive written by `BackupArchiver` amounts to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveSummary {
    pub size_bytes: i64,
    /// Lowercase hex sha256 of the archive file.
    pub sha256: String,
}

/// Produces one complete backup archive (`.tar.gz` with `database.dump`,
/// `attachments/` and `manifest.json`) at `destination`.
#[async_trait]
pub trait BackupArchiver: Send + Sync {
    async fn create(&self, destination: &Path) -> DomainResult<ArchiveSummary>;
}

/// Where backup files live on the server.
#[async_trait]
pub trait BackupFiles: Send + Sync {
    /// Temporary path the backup `id` is written to while running.
    fn temp_path(&self, id: i64) -> PathBuf;
    /// Renames the temporary file of `id` to its final `file_name`.
    async fn promote(&self, id: i64, file_name: &str) -> DomainResult<()>;
    /// Removes the temporary file of `id`; a missing file is not an error.
    async fn remove_temp(&self, id: i64) -> DomainResult<()>;
    /// Removes a finished file; a missing file is not an error.
    async fn remove(&self, file_name: &str) -> DomainResult<()>;
    /// Opens a finished file for download.
    async fn open(&self, file_name: &str) -> DomainResult<tokio::fs::File>;
}

/// Wakes the backup worker after a manual backup was queued.
pub trait BackupQueue: Send + Sync {
    fn wake(&self);
}

/// The current time, injectable so caches can be tested without sleeping.
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

/// One external source of exchange rates.
#[async_trait]
pub trait RateProvider: Send + Sync {
    /// The rate as units of `to` per 1 `from`. `from` and `to` are validated,
    /// uppercase and different.
    async fn fetch(&self, from: &str, to: &str) -> Result<RateQuote, RateError>;
}

/// The persisted exchange-rate history. Rows are global, not per owner.
#[async_trait]
pub trait ExchangeRateRepository: Send + Sync {
    /// Appends one quote (stamped with `quote.fetched_at`) for `source`.
    async fn insert(&self, source: RateSource, quote: &RateQuote) -> DomainResult<()>;
    /// The newest quote of the pair, whatever its source.
    async fn latest(&self, pair: &CurrencyPair) -> DomainResult<Option<RateQuote>>;
    /// Whether no rate has ever been stored.
    async fn is_empty(&self) -> DomainResult<bool>;
    /// Quotes of the pair fetched in `[from, to]`, oldest first.
    async fn history(
        &self,
        pair: &CurrencyPair,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> DomainResult<Vec<RateQuote>>;
}

/// The U.T. history. Rows are global (not per owner) and append-only: an
/// entry is added or, while nothing references it, deleted; never edited.
#[async_trait]
pub trait TaxUnitRepository: Send + Sync {
    /// Newest `valid_from` first.
    async fn list(&self) -> DomainResult<Vec<TaxUnit>>;
    /// `tax_unit.date_duplicated` when an entry already starts on that date.
    async fn insert(&self, draft: &TaxUnitDraft) -> DomainResult<TaxUnit>;
    /// The entry with the greatest `valid_from` not after `date`.
    async fn value_on(&self, date: NaiveDate) -> DomainResult<Option<TaxUnit>>;
    /// Whether an entry was deleted.
    async fn delete(&self, id: i64) -> DomainResult<bool>;
}

#[async_trait]
pub trait BankAccountRepository: Send + Sync {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<BankAccount>>;
    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<BankAccount>>;
    /// The account's bank accounts among `ids` in one query, in no
    /// particular order; unknown or foreign ids are simply absent.
    async fn find_many(&self, owner_id: i64, ids: &[i64]) -> DomainResult<Vec<BankAccount>>;
    async fn create(&self, owner_id: i64, draft: &BankAccountDraft) -> DomainResult<BankAccount>;
    async fn update(
        &self,
        owner_id: i64,
        id: i64,
        draft: &BankAccountDraft,
    ) -> DomainResult<Option<BankAccount>>;
    /// `false` when the account does not exist. An account with imports
    /// fails with `bank_account.in_use`.
    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool>;
}

#[async_trait]
pub trait StatementRepository: Send + Sync {
    /// Whether a completed import of these exact bytes exists for the account.
    async fn completed_import_exists(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        file_sha256: &str,
    ) -> DomainResult<bool>;
    /// The fingerprints, among `fingerprints`, already stored for the account.
    async fn existing_fingerprints(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        fingerprints: &[String],
    ) -> DomainResult<HashSet<String>>;
    /// Stores a FAILED attempt: no movements.
    async fn record_failed(
        &self,
        owner_id: i64,
        import: &NewImport,
    ) -> DomainResult<StatementImport>;
    /// One transaction: the import row and its movements, skipping the ones
    /// whose fingerprint the account already has. The returned row carries
    /// the inserted and duplicated counts. A concurrent import of the same
    /// bytes fails with `statement.already_imported`.
    async fn record_completed(
        &self,
        owner_id: i64,
        import: &NewImport,
        movements: &[NewMovement],
    ) -> DomainResult<StatementImport>;
    async fn list_imports(
        &self,
        owner_id: i64,
        bank_account_id: i64,
    ) -> DomainResult<Vec<StatementImport>>;
    async fn find_import(&self, owner_id: i64, id: i64) -> DomainResult<Option<StatementImport>>;
    async fn list_movements(
        &self,
        owner_id: i64,
        filter: &MovementFilter,
    ) -> DomainResult<Vec<BankMovement>>;
    /// Keyset page of the movements the filter matches, in the same order as
    /// `list_movements`: the `limit` movements that sort strictly after
    /// `after` (from the start when `None`). The filter's own limit and
    /// offset are ignored. Rows inserted while a caller walks the pages never
    /// shift a page, unlike an offset.
    async fn list_movements_after(
        &self,
        owner_id: i64,
        filter: &MovementFilter,
        after: Option<&MovementCursor>,
        limit: i64,
    ) -> DomainResult<Vec<BankMovement>>;
    async fn find_movement(&self, owner_id: i64, id: i64) -> DomainResult<Option<BankMovement>>;
    /// Reference of the account's newest stored movement that has one
    /// (latest booking date, then the last inserted), if any.
    async fn latest_movement_reference(
        &self,
        owner_id: i64,
        bank_account_id: i64,
    ) -> DomainResult<Option<String>>;
}

/// The rules a link must pass, evaluated by the repository under row locks.
pub type LinkCheck = dyn Fn(&LinkContext) -> DomainResult<()> + Send + Sync;

#[async_trait]
pub trait ReconciliationRepository: Send + Sync {
    /// Links of the invoice, oldest first.
    async fn list_links(
        &self,
        owner_id: i64,
        invoice_id: i64,
    ) -> DomainResult<Vec<InvoiceBankLink>>;
    /// One transaction: locks the invoice and the movement, reads the
    /// context, runs `check`, stores the link, marks the movement MATCHED
    /// and, with `mark_paid`, moves a PENDIENTE invoice to PAGADA. A missing
    /// invoice or movement fails with `invoice.not_found` /
    /// `bank_movement.not_found`; a concurrent link of the same movement
    /// fails with `reconciliation.movement_already_linked`.
    async fn link(
        &self,
        owner_id: i64,
        linked_by: i64,
        invoice_id: i64,
        movement_id: i64,
        mark_paid: bool,
        check: &LinkCheck,
    ) -> DomainResult<InvoiceBankLink>;
    /// Removes the link and puts the movement back to UNMATCHED; fails with
    /// `reconciliation.link_not_found` when the movement is not linked to the
    /// invoice.
    async fn unlink(&self, owner_id: i64, invoice_id: i64, movement_id: i64) -> DomainResult<()>;
}

/// Pockets and their movements. Every movement write is one transaction that
/// locks the pocket first and the bank movements after it, checks that the
/// balance stays at zero or more (`pocket.insufficient_funds`) and that a
/// bank movement is free (`reconciliation.movement_already_linked`) and
/// matches, unless confirmed (`pocket.bank_amount_mismatch`,
/// `pocket.bank_currency_mismatch`).
#[async_trait]
pub trait PocketRepository: Send + Sync {
    /// By name, with their totals.
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<Pocket>>;
    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<Pocket>>;
    async fn create(&self, owner_id: i64, draft: &PocketDraft) -> DomainResult<Pocket>;
    /// Another currency is refused (`pocket.currency_locked`) once the
    /// pocket has movements.
    async fn update(&self, owner_id: i64, id: i64, draft: &PocketDraft) -> DomainResult<Pocket>;
    /// `false` when it does not exist; one with movements is `pocket.in_use`.
    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool>;
    /// Newest first.
    async fn list_movements(
        &self,
        owner_id: i64,
        pocket_id: i64,
        limit: i64,
        offset: i64,
    ) -> DomainResult<Vec<PocketMovement>>;
    async fn create_movement(
        &self,
        owner_id: i64,
        created_by: i64,
        pocket_id: i64,
        draft: &PocketMovementDraft,
    ) -> DomainResult<PocketMovement>;
    /// Replaces the movement, its bank movement included.
    async fn update_movement(
        &self,
        owner_id: i64,
        pocket_id: i64,
        id: i64,
        draft: &PocketMovementDraft,
    ) -> DomainResult<PocketMovement>;
    /// Returns the stored names of its files, for the caller to remove.
    async fn delete_movement(
        &self,
        owner_id: i64,
        pocket_id: i64,
        id: i64,
    ) -> DomainResult<Vec<String>>;
}

/// Receipts of the pocket movements. `movement` is the pocket and the
/// movement: a movement of another pocket is not found.
#[async_trait]
pub trait PocketAttachmentRepository: Send + Sync {
    async fn movement_exists(&self, owner_id: i64, movement: (i64, i64)) -> DomainResult<bool>;
    async fn list(
        &self,
        owner_id: i64,
        movement: (i64, i64),
    ) -> DomainResult<Vec<PocketAttachment>>;
    async fn find(
        &self,
        owner_id: i64,
        movement: (i64, i64),
        id: i64,
    ) -> DomainResult<Option<StoredPocketAttachment>>;
    /// Fails with `pocket.movement_not_found` when the movement is gone.
    async fn create(
        &self,
        owner_id: i64,
        movement: (i64, i64),
        attachment: &NewAttachment,
    ) -> DomainResult<PocketAttachment>;
    /// Returns the stored name of the deleted file.
    async fn delete(
        &self,
        owner_id: i64,
        movement: (i64, i64),
        id: i64,
    ) -> DomainResult<Option<String>>;
}

/// Turns a PDF into its text layer, layout preserved.
#[async_trait]
pub trait PdfTextExtractor: Send + Sync {
    /// A file that is not a readable PDF fails with `statement.unreadable`.
    async fn extract(&self, pdf: &[u8]) -> DomainResult<String>;
}

/// Global bank-sync settings (a single row).
#[async_trait]
pub trait BankSyncSettingsRepository: Send + Sync {
    async fn settings(&self) -> DomainResult<BankSyncSettings>;
    /// Saves the schedule and computes the next run in one transaction that
    /// locks the settings row (see `BankSyncSchedule::next_run_when_saved`).
    async fn update_settings(
        &self,
        schedule: &BankSyncSchedule,
        updated_by: i64,
        now: DateTime<Utc>,
    ) -> DomainResult<BankSyncSettings>;
}

/// Sync cycles. At most one cycle is queued or running at a time (partial
/// unique index), so concurrent triggers cannot both start one.
#[async_trait]
pub trait BankSyncCycleRepository: Send + Sync {
    /// Inserts a queued cycle; `bank_sync.already_running` when one is
    /// already queued or running.
    async fn create_cycle(
        &self,
        trigger: CycleTrigger,
        triggered_by: Option<i64>,
        now: DateTime<Utc>,
    ) -> DomainResult<BankSyncCycle>;
    /// Atomically, when scheduling is enabled and `next_run_at <= now` and
    /// no cycle is active: moves `next_run_at` to the schedule's next run
    /// after `now` (one catch-up run, whatever slots were missed) and inserts
    /// a queued scheduled cycle. `None` when nothing is due or a cycle is
    /// active (the due run stays due).
    async fn claim_scheduled_cycle(
        &self,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<BankSyncCycle>>;
    /// Takes the oldest queued cycle (`FOR UPDATE SKIP LOCKED`) and marks it
    /// running.
    async fn claim_queued_cycle(&self, now: DateTime<Utc>) -> DomainResult<Option<BankSyncCycle>>;
    /// For a running cycle: creates one queued run per enabled configuration,
    /// idempotently (`UNIQUE (cycle_id, config_id)`), sets `runs_total` and
    /// returns every run of the cycle. A cycle without enabled
    /// configurations completes at once. `None` when the cycle is not
    /// running.
    async fn start_cycle_runs(
        &self,
        cycle_id: i64,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<(BankSyncCycle, Vec<BankSyncRun>)>>;
    /// Completes a running cycle whose runs are all terminal, writing the
    /// succeeded / failed counters. `Some` only on the call that completed
    /// it.
    async fn complete_cycle_if_finished(
        &self,
        cycle_id: i64,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<BankSyncCycle>>;
    async fn find_cycle(&self, id: i64) -> DomainResult<Option<BankSyncCycle>>;
    /// The queued or running cycle, if any.
    async fn active_cycle(&self) -> DomainResult<Option<BankSyncCycle>>;
    /// Running cycles (to resume their runs and detect completion).
    async fn running_cycles(&self) -> DomainResult<Vec<BankSyncCycle>>;
    /// Newest first, with the total count.
    async fn list_cycles(&self, limit: i64, offset: i64)
    -> DomainResult<(Vec<BankSyncCycle>, i64)>;
}

/// Per-bank-account sync configurations. Every method taking an `owner_id`
/// is scoped to that billing account.
#[async_trait]
pub trait BankSyncConfigRepository: Send + Sync {
    /// Creates or replaces the configuration of a bank account. Saving it
    /// enabled clears the disabled reason and the failure counter; saving it
    /// disabled by the client leaves them as they are (NULL reason on create).
    async fn upsert_config(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        config: &NewBankSyncConfig,
        now: DateTime<Utc>,
    ) -> DomainResult<BankSyncConfig>;
    async fn find_config(
        &self,
        owner_id: i64,
        bank_account_id: i64,
    ) -> DomainResult<Option<BankSyncConfig>>;
    /// With the sealed credentials, for the worker side only.
    async fn find_stored_config(
        &self,
        owner_id: i64,
        bank_account_id: i64,
    ) -> DomainResult<Option<StoredBankSyncConfig>>;
    async fn find_stored_config_by_id(
        &self,
        config_id: i64,
    ) -> DomainResult<Option<StoredBankSyncConfig>>;
    async fn list_configs(&self, owner_id: i64) -> DomainResult<Vec<BankSyncConfig>>;
    /// Every enabled configuration of every account.
    async fn list_enabled_configs(&self) -> DomainResult<Vec<BankSyncConfig>>;
    /// The client switches the automation on or off. Enabling clears the
    /// disabled reason and the failure counter; disabling leaves the reason
    /// as it is. `None` when the account has no configuration.
    async fn set_config_enabled(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        enabled: bool,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<BankSyncConfig>>;
    /// Switches the automation off automatically with a reason.
    async fn disable_config(
        &self,
        config_id: i64,
        reason: DisableReason,
        now: DateTime<Utc>,
    ) -> DomainResult<bool>;
    async fn reset_failures(&self, config_id: i64, now: DateTime<Utc>) -> DomainResult<bool>;
}

/// The bank account a run belongs to (alias and bank code).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunLabel {
    pub run_id: uuid::Uuid,
    pub alias: String,
    pub bank_code: String,
}

/// Runs (one per cycle and configuration) and their attempt history.
#[async_trait]
pub trait BankSyncRunRepository: Send + Sync {
    /// Starts the next attempt of a queued or retry-scheduled run: marks it
    /// running (incrementing `attempt` after a retry) with the period asked
    /// of the bank, and returns it. `None` when the run is not startable.
    async fn begin_attempt(
        &self,
        run_id: uuid::Uuid,
        now: DateTime<Utc>,
        period_from: NaiveDate,
        period_to: NaiveDate,
    ) -> DomainResult<Option<BankSyncRun>>;
    /// Applies a success in one transaction guarded by
    /// `id = run_id AND attempt = attempt AND status = 'running'`: marks the
    /// run succeeded, appends the attempt and resets the configuration's
    /// failure counter. `false` when the guard did not match (a duplicate or
    /// stale result): nothing was written.
    async fn apply_success(
        &self,
        run_id: uuid::Uuid,
        attempt: i32,
        now: DateTime<Utc>,
        import: &RunImport,
    ) -> DomainResult<bool>;
    /// Applies a failed attempt under the same guard as `apply_success`:
    /// appends the attempt; on `RetryAt` the run becomes `retry_scheduled`;
    /// on `Failed` it ends failed, the configuration's failure counter is
    /// incremented and, when the outcome says so, the automation is disabled.
    async fn apply_failure(
        &self,
        run_id: uuid::Uuid,
        attempt: i32,
        now: DateTime<Utc>,
        code: SyncFailureCode,
        detail: Option<&str>,
        outcome: &RunOutcome,
    ) -> DomainResult<bool>;
    /// Runs whose retry is due (`next_attempt_at <= now`), oldest first.
    async fn list_due_retries(
        &self,
        now: DateTime<Utc>,
        limit: i64,
    ) -> DomainResult<Vec<BankSyncRun>>;
    /// Running runs whose current attempt started before `started_before`.
    async fn list_stale_running(
        &self,
        started_before: DateTime<Utc>,
    ) -> DomainResult<Vec<BankSyncRun>>;
    async fn find_run(&self, run_id: uuid::Uuid) -> DomainResult<Option<BankSyncRun>>;
    async fn list_runs_for_cycle(&self, cycle_id: i64) -> DomainResult<Vec<BankSyncRun>>;
    /// The bank account each run of the cycle belongs to, for the admin view.
    async fn list_run_labels_for_cycle(&self, cycle_id: i64) -> DomainResult<Vec<RunLabel>>;
    /// A bank account's runs, newest first, with the total count.
    async fn list_runs_for_account(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        limit: i64,
        offset: i64,
    ) -> DomainResult<(Vec<BankSyncRun>, i64)>;
    /// A bank account's attempts (the append-only history), newest first,
    /// with the total count.
    async fn list_attempts_for_account(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        limit: i64,
        offset: i64,
    ) -> DomainResult<(Vec<BankSyncAttempt>, i64)>;
    /// The attempts of one run, oldest first.
    async fn list_run_attempts(&self, run_id: uuid::Uuid) -> DomainResult<Vec<BankSyncAttempt>>;
    /// The attempts of the owner's runs among `run_ids`, one query: each run
    /// maps to its own attempts, oldest first. Runs without attempts (or of
    /// another owner) have no entry.
    async fn list_attempts_for_runs(
        &self,
        owner_id: i64,
        run_ids: &[uuid::Uuid],
    ) -> DomainResult<HashMap<uuid::Uuid, Vec<BankSyncAttempt>>>;
}

/// Publishes sync jobs to the queue the bank-sync service consumes. The
/// adapter encrypts the plaintext job (contract C2) and never logs it.
#[async_trait]
pub trait BankSyncJobPublisher: Send + Sync {
    /// False when the queue or the payload key is not configured; the
    /// feature is then unavailable.
    fn available(&self) -> bool;
    /// Publishes the job of one (run, attempt).
    async fn publish(&self, run_id: uuid::Uuid, attempt: i32, job_json: &[u8]) -> DomainResult<()>;
}

/// Reads a Binance account with a read-only API key. Implementations sign
/// the requests and never log or return the key, the secret or a signature.
#[async_trait]
pub trait BinanceAccountClient: Send + Sync {
    /// What the key may do (`GET /sapi/v1/account/apiRestrictions`).
    async fn api_restrictions(&self, key: &BinanceKey)
    -> Result<BinanceRestrictions, BinanceError>;
    /// The account's USDT movements (deposits, withdrawals, Binance Pay and
    /// P2P orders) between the instants, paginated and merged.
    async fn usdt_movements(
        &self,
        key: &BinanceKey,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Result<Vec<BinanceMovement>, BinanceError>;
}

/// Wakes the bank-sync dispatcher when a cycle is queued.
pub trait BankSyncWake: Send + Sync {
    fn wake(&self);
}

/// The server's own outgoing mail settings (a single row).
#[async_trait]
pub trait SystemMailSettingsRepository: Send + Sync {
    async fn get(&self) -> DomainResult<Option<StoredSystemMail>>;
    /// Creates or replaces the row.
    async fn save(
        &self,
        stored: &StoredAccountSmtp,
        updated_by: Option<i64>,
    ) -> DomainResult<StoredSystemMail>;
    /// Creates the row only when there is none; true when it did.
    async fn seed(&self, stored: &StoredAccountSmtp) -> DomainResult<bool>;
}
