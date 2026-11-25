use std::cell::RefCell;
use std::path::{Path, PathBuf};

use super::AppError;
use super::ports::{
    AccountPort, AppResult, AttachmentPort, AuthPort, BackupPort, BankPort, ClientPort,
    ConnectionPort, DocumentPort, EmailCodeSent, ExportPort, InvoicePort, LoginOutcome,
    LoginResult, MfaChallenge, MfaSetup, RecoveredLogin, SecurityPort, SessionStore, SettingsPort,
    StoreError, StoredSession, TaxPort, UserPort, WithholdingPort,
};
use crate::domain::bank::{
    BankAccount, BankMovement, ImportPreview, ImportStatus, InvoiceLinks, LinkRequest,
    MovementFilter, MovementStatus, StatementImport,
};
use crate::domain::{
    AccountAccess, AppSettings, Attachment, Backup, BackupSettings, Client, Export, ExportStatus,
    Grant, Invoice, InvoiceDirection, InvoiceFilter, InvoiceStatus, Locale, NewUser, Permission,
    RateSuggestion, Role, Tax, User, UserSummary, Withholding,
};

#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    SetServer(String),
    SetToken(Option<String>),
    SetLocale(Locale),
    Login(String),
    Refresh(String),
    Logout,
    CurrentUser,
    LoginMfa(String, String),
    SendMfaEmail(String),
    RecoverMfa(String, String),
    SetEmail(String),
    VerifyEmail(String),
    MfaSetup,
    MfaEnable(String, String),
    MfaSendDisableEmail,
    MfaDisable(String, String),
    ListUsers,
    CreateUser(String),
    Accounts,
    Grants,
    Grant(String),
    Revoke(i64),
    ListClients(i64),
    CreateClient(i64),
    UpdateClient(i64),
    DeleteClient(i64, i64),
    ListTaxes(i64),
    CreateTax(i64),
    UpdateTax(i64),
    DeleteTax(i64, i64),
    ListWithholdings(i64),
    CreateWithholding(i64),
    UpdateWithholding(i64),
    DeleteWithholding(i64, i64),
    SearchInvoices(i64, InvoiceFilter),
    GetInvoice(i64, i64),
    NextNumber(i64),
    SuggestRate(String, String),
    CreateInvoice(i64, Invoice),
    UpdateInvoice(i64, Invoice),
    DeleteInvoice(i64, i64),
    InvoicePdf(i64, i64),
    SetStatus(i64, i64, InvoiceStatus),
    RequestExport(i64, InvoiceDirection, Vec<i64>, String),
    ListExports(i64),
    GetExport(i64, i64),
    DownloadExport(i64, i64),
    DeleteExport(i64, i64),
    GetBackupSettings,
    PutBackupSettings(BackupSettings),
    ListBackups,
    CreateBackup,
    DownloadBackup(i64),
    DeleteBackup(i64),
    ListBankAccounts(i64),
    CreateBankAccount(i64, BankAccount),
    UpdateBankAccount(i64, BankAccount),
    DeleteBankAccount(i64, i64),
    ListStatements(i64, i64),
    DeleteStatement(i64, i64),
    PreviewStatement(i64, i64, PathBuf),
    ImportStatement(i64, i64, PathBuf),
    ListMovements(i64, MovementFilter),
    SetMovementStatus(i64, i64, MovementStatus),
    InvoiceLinks(i64, i64),
    LinkMovement(i64, i64, LinkRequest),
    UnlinkMovement(i64, i64, i64),
    ListAttachments(i64, i64),
    Upload(i64, i64, Vec<PathBuf>),
    Download(i64, i64, i64),
    DeleteAttachment(i64, i64, i64),
    GetSettings(i64),
    PutSettings(i64),
    ExportCsv(InvoiceDirection),
    SaveFile(PathBuf, Vec<u8>),
    OpenPath,
    OpenBytes(String, Vec<u8>),
}

#[derive(Default)]
pub struct FakeApi {
    calls: RefCell<Vec<Call>>,
    token: RefCell<Option<String>>,
    next_error: RefCell<Option<AppError>>,
    upload_error: RefCell<Option<AppError>>,
    pub mfa: RefCell<Option<MfaChallenge>>,
    pub expires_at: RefCell<String>,
    pub settings: RefCell<AppSettings>,
    pub suggestion: RefCell<Option<RateSuggestion>>,
    /// What the movements list answers.
    pub movements: RefCell<Vec<BankMovement>>,
    /// What the invoice links answer.
    pub links: RefCell<InvoiceLinks>,
}

pub fn user(id: i64, username: &str) -> User {
    User {
        id,
        username: username.into(),
        display_name: username.to_uppercase(),
        role: Role::User,
        created_at: String::new(),
        email: None,
        email_verified: false,
        mfa_enabled: false,
    }
}

pub fn summary(id: i64, username: &str) -> UserSummary {
    user(id, username).summary()
}

pub fn account(id: i64, username: &str, permission: Permission) -> AccountAccess {
    AccountAccess {
        owner: summary(id, username),
        permission,
    }
}

pub fn export(id: i64, status: ExportStatus) -> Export {
    Export {
        id,
        status,
        file_name: format!("facturador-{id}.zip"),
        invoice_count: 1,
        ..Export::default()
    }
}

pub fn bank_movement(
    id: i64,
    booked_on: &str,
    amount_cents: i64,
    status: MovementStatus,
) -> BankMovement {
    BankMovement {
        id,
        bank_account_id: 1,
        booked_on: booked_on.into(),
        reference: format!("{id:06}"),
        description: String::new(),
        amount_cents,
        status,
        linked_invoice_id: None,
    }
}

pub fn attachment(id: i64, invoice_id: i64, name: &str) -> Attachment {
    Attachment {
        id,
        invoice_id,
        file_name: name.into(),
        content_type: String::new(),
        size_bytes: 0,
        created_at: String::new(),
    }
}

impl FakeApi {
    pub const TOKEN: &'static str = "fake-token";
    pub const REFRESH: &'static str = "fake-refresh";
    pub const NEW_TOKEN: &'static str = "new-token";
    pub const NEW_REFRESH: &'static str = "new-refresh";
    pub const NEW_EXPIRES_AT: &'static str = "2026-01-01T14:00:00Z";
    pub const CREATED_ID: i64 = 77;
    pub const EMAIL_HINT: &'static str = "a***@example.com";
    pub const SECRET: &'static str = "JBSWY3DPEHPK3PXP";
    pub const BYTES: &'static [u8] = b"%PDF";
    pub const ZIP: &'static [u8] = b"PK\x03\x04";
    pub const GZIP: &'static [u8] = b"\x1f\x8b";

    pub fn calls(&self) -> Vec<Call> {
        self.calls
            .borrow()
            .iter()
            .filter(|c| !matches!(c, Call::SetToken(_)))
            .cloned()
            .collect()
    }

    pub fn token(&self) -> Option<String> {
        self.token.borrow().clone()
    }

    pub fn fail_next(&self, error: AppError) {
        *self.next_error.borrow_mut() = Some(error);
    }

    pub fn fail_on_upload(&self, error: AppError) {
        *self.upload_error.borrow_mut() = Some(error);
    }

    fn record(&self, call: Call) -> AppResult<()> {
        self.calls.borrow_mut().push(call);
        match self.next_error.borrow_mut().take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl ConnectionPort for FakeApi {
    fn set_server(&self, base_url: &str) {
        self.calls
            .borrow_mut()
            .push(Call::SetServer(base_url.into()));
    }

    fn set_token(&self, token: Option<String>) {
        self.calls.borrow_mut().push(Call::SetToken(token.clone()));
        *self.token.borrow_mut() = token;
    }

    fn set_locale(&self, locale: Locale) {
        self.calls.borrow_mut().push(Call::SetLocale(locale));
    }
}

impl AuthPort for FakeApi {
    fn login(&self, username: &str, _password: &str) -> AppResult<LoginOutcome> {
        self.record(Call::Login(username.into()))?;
        if let Some(challenge) = self.mfa.borrow().clone() {
            return Ok(LoginOutcome::MfaRequired(challenge));
        }
        Ok(LoginOutcome::Authenticated(LoginResult {
            token: Self::TOKEN.into(),
            expires_at: self.expires_at.borrow().clone(),
            refresh_token: Self::REFRESH.into(),
            user: user(1, username),
        }))
    }

    fn refresh(&self, refresh_token: &str) -> AppResult<LoginResult> {
        self.record(Call::Refresh(refresh_token.into()))?;
        Ok(LoginResult {
            token: Self::NEW_TOKEN.into(),
            expires_at: Self::NEW_EXPIRES_AT.into(),
            refresh_token: Self::NEW_REFRESH.into(),
            user: user(1, "ana"),
        })
    }

    fn logout(&self) -> AppResult<()> {
        self.record(Call::Logout)
    }

    fn current_user(&self) -> AppResult<User> {
        self.record(Call::CurrentUser)?;
        Ok(user(1, "ana"))
    }

    fn login_mfa(&self, mfa_token: &str, code: &str) -> AppResult<LoginResult> {
        self.record(Call::LoginMfa(mfa_token.into(), code.into()))?;
        Ok(LoginResult {
            token: Self::TOKEN.into(),
            expires_at: self.expires_at.borrow().clone(),
            refresh_token: Self::REFRESH.into(),
            user: user(1, "ana"),
        })
    }

    fn send_mfa_email(&self, mfa_token: &str) -> AppResult<EmailCodeSent> {
        self.record(Call::SendMfaEmail(mfa_token.into()))?;
        Ok(EmailCodeSent {
            email_hint: Self::EMAIL_HINT.into(),
            expires_at: Self::NEW_EXPIRES_AT.into(),
        })
    }

    fn recover_mfa(&self, mfa_token: &str, code: &str) -> AppResult<RecoveredLogin> {
        self.record(Call::RecoverMfa(mfa_token.into(), code.into()))?;
        Ok(RecoveredLogin {
            login: LoginResult {
                token: Self::TOKEN.into(),
                expires_at: self.expires_at.borrow().clone(),
                refresh_token: Self::REFRESH.into(),
                user: user(1, "recovered"),
            },
            mfa_reset: true,
        })
    }
}

impl SecurityPort for FakeApi {
    fn set_email(&self, email: &str) -> AppResult<User> {
        self.record(Call::SetEmail(email.into()))?;
        Ok(User {
            email: Some(email.into()),
            ..user(1, "ana")
        })
    }

    fn verify_email(&self, code: &str) -> AppResult<User> {
        self.record(Call::VerifyEmail(code.into()))?;
        Ok(User {
            email: Some("a@x.com".into()),
            email_verified: true,
            ..user(1, "ana")
        })
    }

    fn mfa_setup(&self) -> AppResult<MfaSetup> {
        self.record(Call::MfaSetup)?;
        Ok(MfaSetup {
            secret: Self::SECRET.into(),
            otpauth_url: "otpauth://totp/x".into(),
            qr_png_base64: String::new(),
        })
    }

    fn mfa_enable(&self, password: &str, code: &str) -> AppResult<User> {
        self.record(Call::MfaEnable(password.into(), code.into()))?;
        Ok(User {
            email: Some("a@x.com".into()),
            email_verified: true,
            mfa_enabled: true,
            ..user(1, "ana")
        })
    }

    fn mfa_send_disable_email(&self) -> AppResult<EmailCodeSent> {
        self.record(Call::MfaSendDisableEmail)?;
        Ok(EmailCodeSent {
            email_hint: "a***@x.com".into(),
            expires_at: "2030-01-01T00:10:00Z".into(),
        })
    }

    fn mfa_disable(&self, password: &str, email_code: &str) -> AppResult<User> {
        self.record(Call::MfaDisable(password.into(), email_code.into()))?;
        Ok(User {
            email: Some("a@x.com".into()),
            email_verified: true,
            ..user(1, "ana")
        })
    }
}

/// In-memory stand-in for the OS keyring.
#[derive(Default)]
pub struct MemoryStore {
    pub stored: RefCell<Option<StoredSession>>,
    pub unavailable: std::cell::Cell<bool>,
}

impl MemoryStore {
    fn check(&self) -> Result<(), StoreError> {
        if self.unavailable.get() {
            Err(StoreError("no keyring".into()))
        } else {
            Ok(())
        }
    }
}

impl SessionStore for MemoryStore {
    fn load(&self) -> Result<Option<StoredSession>, StoreError> {
        self.check()?;
        Ok(self.stored.borrow().clone())
    }

    fn save(&self, session: &StoredSession) -> Result<(), StoreError> {
        self.check()?;
        *self.stored.borrow_mut() = Some(session.clone());
        Ok(())
    }

    fn clear(&self) -> Result<(), StoreError> {
        self.check()?;
        *self.stored.borrow_mut() = None;
        Ok(())
    }
}

impl UserPort for FakeApi {
    fn list_users(&self) -> AppResult<Vec<User>> {
        self.record(Call::ListUsers)?;
        Ok(vec![user(1, "ana")])
    }

    fn create_user(&self, new_user: &NewUser) -> AppResult<User> {
        self.record(Call::CreateUser(new_user.username.clone()))?;
        Ok(user(Self::CREATED_ID, &new_user.username))
    }
}

impl AccountPort for FakeApi {
    fn accounts(&self) -> AppResult<Vec<AccountAccess>> {
        self.record(Call::Accounts)?;
        Ok(vec![
            account(1, "ana", Permission::Owner),
            account(2, "luis", Permission::Read),
        ])
    }

    fn grants(&self) -> AppResult<Vec<Grant>> {
        self.record(Call::Grants)?;
        Ok(Vec::new())
    }

    fn grant(&self, username: &str) -> AppResult<Grant> {
        self.record(Call::Grant(username.into()))?;
        Ok(Grant {
            reader: summary(Self::CREATED_ID, username),
            created_at: String::new(),
        })
    }

    fn revoke(&self, reader_id: i64) -> AppResult<()> {
        self.record(Call::Revoke(reader_id))
    }
}

impl ClientPort for FakeApi {
    fn list_clients(&self, account_id: i64) -> AppResult<Vec<Client>> {
        self.record(Call::ListClients(account_id))?;
        Ok(Vec::new())
    }

    fn create_client(&self, account_id: i64, client: &Client) -> AppResult<Client> {
        self.record(Call::CreateClient(account_id))?;
        Ok(Client {
            id: Some(Self::CREATED_ID),
            name: client.name.trim().to_string(),
            ..client.clone()
        })
    }

    fn update_client(&self, account_id: i64, client: &Client) -> AppResult<Client> {
        self.record(Call::UpdateClient(account_id))?;
        Ok(client.clone())
    }

    fn delete_client(&self, account_id: i64, client_id: i64) -> AppResult<()> {
        self.record(Call::DeleteClient(account_id, client_id))
    }
}

impl WithholdingPort for FakeApi {
    fn list_withholdings(&self, account_id: i64) -> AppResult<Vec<Withholding>> {
        self.record(Call::ListWithholdings(account_id))?;
        Ok(Vec::new())
    }

    fn create_withholding(&self, account_id: i64, w: &Withholding) -> AppResult<Withholding> {
        self.record(Call::CreateWithholding(account_id))?;
        Ok(Withholding {
            id: Some(Self::CREATED_ID),
            ..w.clone()
        })
    }

    fn update_withholding(&self, account_id: i64, w: &Withholding) -> AppResult<Withholding> {
        self.record(Call::UpdateWithholding(account_id))?;
        Ok(w.clone())
    }

    fn delete_withholding(&self, account_id: i64, withholding_id: i64) -> AppResult<()> {
        self.record(Call::DeleteWithholding(account_id, withholding_id))
    }
}

impl TaxPort for FakeApi {
    fn list_taxes(&self, account_id: i64) -> AppResult<Vec<Tax>> {
        self.record(Call::ListTaxes(account_id))?;
        Ok(Vec::new())
    }

    fn create_tax(&self, account_id: i64, tax: &Tax) -> AppResult<Tax> {
        self.record(Call::CreateTax(account_id))?;
        Ok(Tax {
            id: Some(Self::CREATED_ID),
            ..tax.clone()
        })
    }

    fn update_tax(&self, account_id: i64, tax: &Tax) -> AppResult<Tax> {
        self.record(Call::UpdateTax(account_id))?;
        Ok(tax.clone())
    }

    fn delete_tax(&self, account_id: i64, tax_id: i64) -> AppResult<()> {
        self.record(Call::DeleteTax(account_id, tax_id))
    }
}

impl InvoicePort for FakeApi {
    fn search_invoices(&self, account_id: i64, filter: &InvoiceFilter) -> AppResult<Vec<Invoice>> {
        self.record(Call::SearchInvoices(account_id, filter.clone()))?;
        Ok(Vec::new())
    }

    fn get_invoice(&self, account_id: i64, invoice_id: i64) -> AppResult<Invoice> {
        self.record(Call::GetInvoice(account_id, invoice_id))?;
        Ok(Invoice {
            id: Some(invoice_id),
            ..Invoice::new()
        })
    }

    fn next_invoice_number(&self, account_id: i64) -> AppResult<String> {
        self.record(Call::NextNumber(account_id))?;
        Ok(String::new())
    }

    fn suggest_exchange_rate(&self, rate_code: &str, code: &str) -> Option<RateSuggestion> {
        self.record(Call::SuggestRate(rate_code.into(), code.into()))
            .ok()?;
        self.suggestion.borrow().clone()
    }

    fn create_invoice(&self, account_id: i64, invoice: &Invoice) -> AppResult<Invoice> {
        self.record(Call::CreateInvoice(account_id, invoice.clone()))?;
        Ok(Invoice {
            id: Some(Self::CREATED_ID),
            ..invoice.clone()
        })
    }

    fn update_invoice(&self, account_id: i64, invoice: &Invoice) -> AppResult<Invoice> {
        self.record(Call::UpdateInvoice(account_id, invoice.clone()))?;
        Ok(invoice.clone())
    }

    fn delete_invoice(&self, account_id: i64, invoice_id: i64) -> AppResult<()> {
        self.record(Call::DeleteInvoice(account_id, invoice_id))
    }

    fn download_invoice_pdf(&self, account_id: i64, invoice_id: i64) -> AppResult<Vec<u8>> {
        self.record(Call::InvoicePdf(account_id, invoice_id))?;
        Ok(b"%PDF-1.4".to_vec())
    }

    fn update_invoice_status(
        &self,
        account_id: i64,
        invoice_id: i64,
        status: InvoiceStatus,
    ) -> AppResult<Invoice> {
        self.record(Call::SetStatus(account_id, invoice_id, status))?;
        Ok(Invoice {
            id: Some(invoice_id),
            status,
            ..Invoice::new()
        })
    }
}

impl BackupPort for FakeApi {
    fn get_backup_settings(&self) -> AppResult<BackupSettings> {
        self.record(Call::GetBackupSettings)?;
        Ok(BackupSettings::default())
    }

    fn put_backup_settings(&self, settings: &BackupSettings) -> AppResult<BackupSettings> {
        self.record(Call::PutBackupSettings(settings.clone()))?;
        Ok(settings.clone())
    }

    fn list_backups(&self) -> AppResult<Vec<Backup>> {
        self.record(Call::ListBackups)?;
        Ok(vec![Backup {
            id: 3,
            ..Backup::default()
        }])
    }

    fn create_backup(&self) -> AppResult<Backup> {
        self.record(Call::CreateBackup)?;
        Ok(Backup {
            id: Self::CREATED_ID,
            ..Backup::default()
        })
    }

    fn download_backup(&self, backup_id: i64) -> AppResult<Vec<u8>> {
        self.record(Call::DownloadBackup(backup_id))?;
        Ok(Self::GZIP.to_vec())
    }

    fn delete_backup(&self, backup_id: i64) -> AppResult<()> {
        self.record(Call::DeleteBackup(backup_id))
    }
}

impl ExportPort for FakeApi {
    fn request_export(
        &self,
        account_id: i64,
        direction: InvoiceDirection,
        invoice_ids: &[i64],
        local_timestamp: &str,
    ) -> AppResult<Export> {
        self.record(Call::RequestExport(
            account_id,
            direction,
            invoice_ids.to_vec(),
            local_timestamp.into(),
        ))?;
        Ok(Export {
            direction,
            invoice_count: invoice_ids.len() as i64,
            ..export(Self::CREATED_ID, ExportStatus::Processing)
        })
    }

    fn list_exports(&self, account_id: i64) -> AppResult<Vec<Export>> {
        self.record(Call::ListExports(account_id))?;
        Ok(vec![
            export(2, ExportStatus::Processing),
            export(1, ExportStatus::Finished),
        ])
    }

    fn get_export(&self, account_id: i64, export_id: i64) -> AppResult<Export> {
        self.record(Call::GetExport(account_id, export_id))?;
        Ok(export(export_id, ExportStatus::Finished))
    }

    fn download_export(&self, account_id: i64, export_id: i64) -> AppResult<Vec<u8>> {
        self.record(Call::DownloadExport(account_id, export_id))?;
        Ok(Self::ZIP.to_vec())
    }

    fn delete_export(&self, account_id: i64, export_id: i64) -> AppResult<()> {
        self.record(Call::DeleteExport(account_id, export_id))
    }
}

impl BankPort for FakeApi {
    fn list_bank_accounts(&self, account_id: i64) -> AppResult<Vec<BankAccount>> {
        self.record(Call::ListBankAccounts(account_id))?;
        Ok(Vec::new())
    }

    fn create_bank_account(&self, account_id: i64, bank: &BankAccount) -> AppResult<BankAccount> {
        self.record(Call::CreateBankAccount(account_id, bank.clone()))?;
        Ok(BankAccount {
            id: Some(Self::CREATED_ID),
            ..bank.clone()
        })
    }

    fn update_bank_account(&self, account_id: i64, bank: &BankAccount) -> AppResult<BankAccount> {
        self.record(Call::UpdateBankAccount(account_id, bank.clone()))?;
        Ok(bank.clone())
    }

    fn delete_bank_account(&self, account_id: i64, bank_account_id: i64) -> AppResult<()> {
        self.record(Call::DeleteBankAccount(account_id, bank_account_id))
    }

    fn list_statements(
        &self,
        account_id: i64,
        bank_account_id: i64,
    ) -> AppResult<Vec<StatementImport>> {
        self.record(Call::ListStatements(account_id, bank_account_id))?;
        Ok(Vec::new())
    }

    fn delete_statement(&self, account_id: i64, statement_id: i64) -> AppResult<()> {
        self.record(Call::DeleteStatement(account_id, statement_id))
    }

    fn preview_statement(
        &self,
        account_id: i64,
        bank_account_id: i64,
        file: &Path,
    ) -> AppResult<ImportPreview> {
        self.record(Call::PreviewStatement(
            account_id,
            bank_account_id,
            file.to_path_buf(),
        ))?;
        Ok(ImportPreview::default())
    }

    fn import_statement(
        &self,
        account_id: i64,
        bank_account_id: i64,
        file: &Path,
    ) -> AppResult<StatementImport> {
        self.record(Call::ImportStatement(
            account_id,
            bank_account_id,
            file.to_path_buf(),
        ))?;
        Ok(StatementImport {
            id: Self::CREATED_ID,
            bank_account_id,
            status: ImportStatus::Completed,
            ..StatementImport::default()
        })
    }

    fn list_movements(
        &self,
        account_id: i64,
        filter: &MovementFilter,
    ) -> AppResult<Vec<BankMovement>> {
        self.record(Call::ListMovements(account_id, filter.clone()))?;
        Ok(self.movements.borrow().clone())
    }

    fn set_movement_status(
        &self,
        account_id: i64,
        movement_id: i64,
        status: MovementStatus,
    ) -> AppResult<BankMovement> {
        self.record(Call::SetMovementStatus(account_id, movement_id, status))?;
        Ok(bank_movement(movement_id, "2026-11-30", 0, status))
    }

    fn invoice_links(&self, account_id: i64, invoice_id: i64) -> AppResult<InvoiceLinks> {
        self.record(Call::InvoiceLinks(account_id, invoice_id))?;
        Ok(self.links.borrow().clone())
    }

    fn link_movement(
        &self,
        account_id: i64,
        invoice_id: i64,
        request: &LinkRequest,
    ) -> AppResult<InvoiceLinks> {
        self.record(Call::LinkMovement(account_id, invoice_id, request.clone()))?;
        Ok(self.links.borrow().clone())
    }

    fn unlink_movement(&self, account_id: i64, invoice_id: i64, movement_id: i64) -> AppResult<()> {
        self.record(Call::UnlinkMovement(account_id, invoice_id, movement_id))
    }
}

impl AttachmentPort for FakeApi {
    fn list_attachments(&self, account_id: i64, invoice_id: i64) -> AppResult<Vec<Attachment>> {
        self.record(Call::ListAttachments(account_id, invoice_id))?;
        Ok(Vec::new())
    }

    fn upload_attachments(
        &self,
        account_id: i64,
        invoice_id: i64,
        files: &[PathBuf],
    ) -> AppResult<Vec<Attachment>> {
        self.record(Call::Upload(account_id, invoice_id, files.to_vec()))?;
        match self.upload_error.borrow_mut().take() {
            Some(error) => Err(error),
            None => Ok(Vec::new()),
        }
    }

    fn download_attachment(
        &self,
        account_id: i64,
        invoice_id: i64,
        attachment_id: i64,
    ) -> AppResult<Vec<u8>> {
        self.record(Call::Download(account_id, invoice_id, attachment_id))?;
        Ok(Self::BYTES.to_vec())
    }

    fn delete_attachment(
        &self,
        account_id: i64,
        invoice_id: i64,
        attachment_id: i64,
    ) -> AppResult<()> {
        self.record(Call::DeleteAttachment(
            account_id,
            invoice_id,
            attachment_id,
        ))
    }
}

impl SettingsPort for FakeApi {
    fn get_settings(&self, account_id: i64) -> AppResult<AppSettings> {
        self.record(Call::GetSettings(account_id))?;
        Ok(self.settings.borrow().clone())
    }

    fn put_settings(&self, account_id: i64, settings: &AppSettings) -> AppResult<AppSettings> {
        self.record(Call::PutSettings(account_id))?;
        Ok(settings.clone())
    }
}

impl DocumentPort for FakeApi {
    fn export_csv(
        &self,
        _: &Path,
        direction: InvoiceDirection,
        invoices: &[Invoice],
        _: &[Client],
        _: &str,
    ) -> AppResult<usize> {
        self.record(Call::ExportCsv(direction))?;
        Ok(invoices.len())
    }

    fn save_file(&self, path: &Path, bytes: &[u8]) -> AppResult<()> {
        self.record(Call::SaveFile(path.to_path_buf(), bytes.to_vec()))
    }

    fn open_path(&self, _: &Path) -> AppResult<()> {
        self.record(Call::OpenPath)
    }

    fn open_bytes(&self, attachment: &Attachment, bytes: &[u8]) -> AppResult<PathBuf> {
        self.record(Call::OpenBytes(
            attachment.file_name.clone(),
            bytes.to_vec(),
        ))?;
        Ok(PathBuf::from(&attachment.file_name))
    }
}
