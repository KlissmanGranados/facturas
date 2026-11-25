use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, Utc};

use crate::domain::access::Grant;
use crate::domain::attachment::{Attachment, NewAttachment, StoredAttachment, UploadedFile};
use crate::domain::client::{Client, ClientDraft};
use crate::domain::error::{DomainResult, ErrorCode};
use crate::domain::export::{Export, NewExport};
use crate::domain::invoice::{
    Invoice, InvoiceDirection, InvoiceDraft, InvoiceFilter, InvoiceStatus,
};
use crate::domain::settings::Settings;
use crate::domain::tax::{Tax, TaxDraft};
use crate::domain::user::{Role, User, UserSummary};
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
    pub direction: InvoiceDirection,
    pub settings: Settings,
    pub stamp: NaiveDateTime,
    pub invoices: Vec<ExportedInvoice>,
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
    async fn admin_exists(&self) -> DomainResult<bool>;
}

#[async_trait]
pub trait GrantRepository: Send + Sync {
    async fn readers_of(&self, owner_id: i64) -> DomainResult<Vec<Grant>>;
    async fn owners_shared_with(&self, reader_id: i64) -> DomainResult<Vec<UserSummary>>;
    async fn exists(&self, owner_id: i64, reader_id: i64) -> DomainResult<bool>;
    async fn create(&self, owner_id: i64, reader: &UserSummary) -> DomainResult<Grant>;
    async fn delete(&self, owner_id: i64, reader_id: i64) -> DomainResult<bool>;
}

#[async_trait]
pub trait ClientRepository: Send + Sync {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<Client>>;
    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<Client>>;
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
    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<InvoiceView>>;
    /// Invoices of the account among `ids`, in no particular order; unknown
    /// or foreign ids are simply absent.
    async fn find_many(&self, owner_id: i64, ids: &[i64]) -> DomainResult<Vec<InvoiceView>>;
    async fn exists(&self, owner_id: i64, id: i64) -> DomainResult<bool>;
    async fn numbers(
        &self,
        owner_id: i64,
        direction: InvoiceDirection,
    ) -> DomainResult<Vec<String>>;
    async fn last_exchange_rate(
        &self,
        owner_id: i64,
        direction: InvoiceDirection,
        currency_code: &str,
        rate_currency_code: &str,
    ) -> DomainResult<Option<f64>>;
    /// Issued numbers are unique per account; received numbers are unique per
    /// supplier (`client_id`), and the two directions never clash.
    async fn number_exists(
        &self,
        owner_id: i64,
        direction: InvoiceDirection,
        client_id: i64,
        number: &str,
        exclude_id: Option<i64>,
    ) -> DomainResult<bool>;
    async fn create(&self, owner_id: i64, draft: &InvoiceDraft) -> DomainResult<i64>;
    async fn update(&self, owner_id: i64, id: i64, draft: &InvoiceDraft) -> DomainResult<bool>;
    async fn set_status(&self, owner_id: i64, id: i64, status: InvoiceStatus)
    -> DomainResult<bool>;
    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<Option<Vec<String>>>;
}

#[async_trait]
pub trait AttachmentRepository: Send + Sync {
    async fn list(&self, owner_id: i64, invoice_id: i64) -> DomainResult<Vec<Attachment>>;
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
    async fn complete(&self, id: i64, attempt: i32, size_bytes: i64) -> DomainResult<bool>;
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
    /// Removes the file of one attempt.
    async fn remove_attempt(&self, export_id: i64, attempt: i32) -> DomainResult<()>;
    /// Removes every file of the export.
    async fn remove(&self, export_id: i64) -> DomainResult<()>;
    /// Removes unfinished files left by attempts that died; returns how many.
    async fn sweep_partials(&self) -> DomainResult<usize>;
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

pub trait TokenService: Send + Sync {
    fn issue(&self, user_id: i64, session_id: i64) -> DomainResult<IssuedToken>;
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateScope {
    Login,
    Refresh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RatePolicy {
    pub max_failures: u32,
    pub window: std::time::Duration,
}

impl RateScope {
    pub fn default_policy(self) -> RatePolicy {
        match self {
            Self::Login | Self::Refresh => RatePolicy {
                max_failures: 5,
                window: std::time::Duration::from_secs(15 * 60),
            },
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
