use std::path::{Path, PathBuf};

use super::AppError;
use crate::domain::bank::{
    BankAccount, BankMovement, ImportPreview, InvoiceLinks, LinkRequest, MovementFilter,
    StatementImport,
};
use crate::domain::{
    AccountAccess, AppSettings, Attachment, Backup, BackupSettings, Client, Export, Grant, Invoice,
    InvoiceDirection, InvoiceFilter, InvoiceStatus, Locale, NewUser, RateSuggestion, Tax, TaxUnit,
    User, Withholding,
};

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Clone, PartialEq)]
pub struct LoginResult {
    pub token: String,
    pub expires_at: String,
    pub refresh_token: String,
    pub user: User,
}

/// The second step the server asks for before it issues a session.
#[derive(Debug, Clone, PartialEq)]
pub struct MfaChallenge {
    pub mfa_token: String,
    pub expires_at: String,
}

/// The recovery email was sent; the address is masked by the server.
#[derive(Debug, Clone, PartialEq)]
pub struct EmailCodeSent {
    pub email_hint: String,
    pub expires_at: String,
}

/// A login completed with the email recovery code.
#[derive(Debug, Clone, PartialEq)]
pub struct RecoveredLogin {
    pub login: LoginResult,
    /// The server turned the second factor off.
    pub mfa_reset: bool,
}

/// What the user needs to add the account to an authenticator app.
#[derive(Debug, Clone, PartialEq)]
pub struct MfaSetup {
    pub secret: String,
    pub otpauth_url: String,
    pub qr_png_base64: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LoginOutcome {
    Authenticated(LoginResult),
    MfaRequired(MfaChallenge),
}

/// What is kept between runs so the session survives closing the app.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct StoredSession {
    pub server_url: String,
    /// Empty when only the server address is remembered.
    pub token: String,
    pub expires_at: String,
    pub refresh_token: String,
}

impl StoredSession {
    pub fn has_tokens(&self) -> bool {
        !self.token.is_empty()
    }
}

/// The credential store could not be read or written.
#[derive(Debug, Clone, PartialEq)]
pub struct StoreError(pub String);

/// Secure storage for the session (the OS keyring in production).
pub trait SessionStore {
    fn load(&self) -> Result<Option<StoredSession>, StoreError>;
    fn save(&self, session: &StoredSession) -> Result<(), StoreError>;
    fn clear(&self) -> Result<(), StoreError>;
}

pub trait ConnectionPort {
    fn set_server(&self, base_url: &str);
    fn set_token(&self, token: Option<String>);
    fn set_locale(&self, locale: Locale);
}

pub trait AuthPort {
    fn login(&self, username: &str, password: &str) -> AppResult<LoginOutcome>;
    /// Trades the refresh token (and the still valid bearer token of the
    /// connection) for a new token pair.
    fn refresh(&self, refresh_token: &str) -> AppResult<LoginResult>;
    /// Revokes the session of the connection's token on the server.
    fn logout(&self) -> AppResult<()>;
    /// The user the connection's token belongs to.
    fn current_user(&self) -> AppResult<User>;
    /// Second step of a login: the authenticator code.
    fn login_mfa(&self, mfa_token: &str, code: &str) -> AppResult<LoginResult>;
    /// Sends the recovery code to the account's verified email.
    fn send_mfa_email(&self, mfa_token: &str) -> AppResult<EmailCodeSent>;
    /// Second step of a login with the email code; turns the second factor off.
    fn recover_mfa(&self, mfa_token: &str, code: &str) -> AppResult<RecoveredLogin>;
}

/// Email verification and two-step verification of the signed-in user. Every
/// call answers the updated user.
pub trait SecurityPort {
    fn set_email(&self, email: &str) -> AppResult<User>;
    fn verify_email(&self, code: &str) -> AppResult<User>;
    fn mfa_setup(&self) -> AppResult<MfaSetup>;
    fn mfa_enable(&self, password: &str, code: &str) -> AppResult<User>;
    /// Sends the code that confirms turning the second factor off.
    fn mfa_send_disable_email(&self) -> AppResult<EmailCodeSent>;
    fn mfa_disable(&self, password: &str, email_code: &str) -> AppResult<User>;
}

pub trait UserPort {
    fn list_users(&self) -> AppResult<Vec<User>>;
    fn create_user(&self, user: &NewUser) -> AppResult<User>;
}

pub trait AccountPort {
    fn accounts(&self) -> AppResult<Vec<AccountAccess>>;
    fn grants(&self) -> AppResult<Vec<Grant>>;
    fn grant(&self, username: &str) -> AppResult<Grant>;
    fn revoke(&self, reader_id: i64) -> AppResult<()>;
}

pub trait ClientPort {
    fn list_clients(&self, account_id: i64) -> AppResult<Vec<Client>>;
    fn create_client(&self, account_id: i64, client: &Client) -> AppResult<Client>;
    fn update_client(&self, account_id: i64, client: &Client) -> AppResult<Client>;
    fn delete_client(&self, account_id: i64, client_id: i64) -> AppResult<()>;
}

pub trait WithholdingPort {
    fn list_withholdings(&self, account_id: i64) -> AppResult<Vec<Withholding>>;
    fn create_withholding(&self, account_id: i64, w: &Withholding) -> AppResult<Withholding>;
    fn update_withholding(&self, account_id: i64, w: &Withholding) -> AppResult<Withholding>;
    fn delete_withholding(&self, account_id: i64, withholding_id: i64) -> AppResult<()>;
}

pub trait TaxPort {
    fn list_taxes(&self, account_id: i64) -> AppResult<Vec<Tax>>;
    fn create_tax(&self, account_id: i64, tax: &Tax) -> AppResult<Tax>;
    fn update_tax(&self, account_id: i64, tax: &Tax) -> AppResult<Tax>;
    fn delete_tax(&self, account_id: i64, tax_id: i64) -> AppResult<()>;
}

pub trait InvoicePort {
    fn search_invoices(&self, account_id: i64, filter: &InvoiceFilter) -> AppResult<Vec<Invoice>>;
    fn get_invoice(&self, account_id: i64, invoice_id: i64) -> AppResult<Invoice>;
    /// Read-only preview of the next number of the fiscal or non-fiscal
    /// sequence of the account. Issued invoices only.
    fn next_invoice_number(
        &self,
        account_id: i64,
        direction: InvoiceDirection,
        fiscal: bool,
    ) -> AppResult<String>;
    /// Suggested rate of 1 `rate_currency_code` in `currency_code`. Any
    /// failure (network, server, unsupported pair) is `None`: the user then
    /// enters the rate manually.
    fn suggest_exchange_rate(
        &self,
        rate_currency_code: &str,
        currency_code: &str,
    ) -> Option<RateSuggestion>;
    /// Tax unit (U.T.) in force on `date` (`YYYY-MM-DD`). Any failure,
    /// including `tax_unit.unavailable`, is `None`: the editor warns and
    /// the server resolves it on save.
    fn tax_unit_on(&self, date: &str) -> Option<TaxUnit>;
    fn create_invoice(&self, account_id: i64, invoice: &Invoice) -> AppResult<Invoice>;
    fn update_invoice(&self, account_id: i64, invoice: &Invoice) -> AppResult<Invoice>;
    fn delete_invoice(&self, account_id: i64, invoice_id: i64) -> AppResult<()>;
    /// The invoice rendered by the server as a PDF file.
    fn download_invoice_pdf(&self, account_id: i64, invoice_id: i64) -> AppResult<Vec<u8>>;
    /// Changes the payment status and returns the invoice as stored.
    fn update_invoice_status(
        &self,
        account_id: i64,
        invoice_id: i64,
        status: InvoiceStatus,
    ) -> AppResult<Invoice>;
}

/// Queued invoice ZIP exports. Each export belongs to the user who asked for
/// it; the server answers 404 for anybody else's.
pub trait ExportPort {
    /// Queues a ZIP export of the invoices and returns it right away (still
    /// processing). `local_timestamp` is the local wall clock
    /// (`YYYY-MM-DDTHH:MM:SS`) used to name the files.
    fn request_export(
        &self,
        account_id: i64,
        direction: InvoiceDirection,
        invoice_ids: &[i64],
        local_timestamp: &str,
    ) -> AppResult<Export>;
    /// The user's exports on the account, newest first.
    fn list_exports(&self, account_id: i64) -> AppResult<Vec<Export>>;
    fn get_export(&self, account_id: i64, export_id: i64) -> AppResult<Export>;
    /// The ZIP file of a finished export.
    fn download_export(&self, account_id: i64, export_id: i64) -> AppResult<Vec<u8>>;
    /// Removes the export and its file; a processing export is cancelled.
    fn delete_export(&self, account_id: i64, export_id: i64) -> AppResult<()>;
}

/// Server backups; every call needs an admin and answers 403 otherwise.
pub trait BackupPort {
    fn get_backup_settings(&self) -> AppResult<BackupSettings>;
    fn put_backup_settings(&self, settings: &BackupSettings) -> AppResult<BackupSettings>;
    /// The backup history, newest first.
    fn list_backups(&self) -> AppResult<Vec<Backup>>;
    /// Queues a manual backup; 409 while another one is pending or running.
    fn create_backup(&self) -> AppResult<Backup>;
    /// The `.tar.gz` of a succeeded backup.
    fn download_backup(&self, backup_id: i64) -> AppResult<Vec<u8>>;
    fn delete_backup(&self, backup_id: i64) -> AppResult<()>;
}

/// Bank accounts, statement imports, movements and invoice reconciliation.
/// Reads are open to readers; writes are owner only on the server.
pub trait BankPort {
    fn list_bank_accounts(&self, account_id: i64) -> AppResult<Vec<BankAccount>>;
    fn create_bank_account(&self, account_id: i64, bank: &BankAccount) -> AppResult<BankAccount>;
    fn update_bank_account(&self, account_id: i64, bank: &BankAccount) -> AppResult<BankAccount>;
    fn delete_bank_account(&self, account_id: i64, bank_account_id: i64) -> AppResult<()>;
    /// The import history of a bank account, newest first.
    fn list_statements(
        &self,
        account_id: i64,
        bank_account_id: i64,
    ) -> AppResult<Vec<StatementImport>>;
    /// Parses the file and reports what an import would do (`dry_run=true`);
    /// nothing is stored.
    fn preview_statement(
        &self,
        account_id: i64,
        bank_account_id: i64,
        file: &Path,
    ) -> AppResult<ImportPreview>;
    fn import_statement(
        &self,
        account_id: i64,
        bank_account_id: i64,
        file: &Path,
    ) -> AppResult<StatementImport>;
    fn list_movements(
        &self,
        account_id: i64,
        filter: &MovementFilter,
    ) -> AppResult<Vec<BankMovement>>;
    fn invoice_links(&self, account_id: i64, invoice_id: i64) -> AppResult<InvoiceLinks>;
    /// Links a movement and answers the invoice's links after it.
    fn link_movement(
        &self,
        account_id: i64,
        invoice_id: i64,
        request: &LinkRequest,
    ) -> AppResult<InvoiceLinks>;
    fn unlink_movement(&self, account_id: i64, invoice_id: i64, movement_id: i64) -> AppResult<()>;
}

pub trait AttachmentPort {
    fn list_attachments(&self, account_id: i64, invoice_id: i64) -> AppResult<Vec<Attachment>>;
    fn upload_attachments(
        &self,
        account_id: i64,
        invoice_id: i64,
        files: &[PathBuf],
    ) -> AppResult<Vec<Attachment>>;
    fn download_attachment(
        &self,
        account_id: i64,
        invoice_id: i64,
        attachment_id: i64,
    ) -> AppResult<Vec<u8>>;
    fn delete_attachment(
        &self,
        account_id: i64,
        invoice_id: i64,
        attachment_id: i64,
    ) -> AppResult<()>;
}

pub trait SettingsPort {
    fn get_settings(&self, account_id: i64) -> AppResult<AppSettings>;
    fn put_settings(&self, account_id: i64, settings: &AppSettings) -> AppResult<AppSettings>;
}

pub trait DocumentPort {
    fn export_csv(
        &self,
        path: &Path,
        direction: InvoiceDirection,
        invoices: &[Invoice],
        clients: &[Client],
        display_code: &str,
    ) -> AppResult<usize>;
    fn save_file(&self, path: &Path, bytes: &[u8]) -> AppResult<()>;
    fn open_path(&self, path: &Path) -> AppResult<()>;
    fn open_bytes(&self, attachment: &Attachment, bytes: &[u8]) -> AppResult<PathBuf>;
}
