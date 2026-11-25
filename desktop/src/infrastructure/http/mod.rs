pub mod bank_dto;
pub mod dto;
pub mod routes;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use reqwest::Method;
use reqwest::StatusCode;
use reqwest::blocking::{Client as HttpClient, RequestBuilder, Response, multipart};
use reqwest::header::{ACCEPT_LANGUAGE, AUTHORIZATION};
use serde::de::DeserializeOwned;

use self::bank_dto::{
    BankAccountDto, BankAccountRequest, BankLinkRequest, BankLinksDto, BankMovementDto,
    ImportPreviewDto, MovementStatusRequest, StatementImportDto,
};
use self::dto::{
    AccountDto, AttachmentDto, BackupDto, BackupSettingsDto, BackupSettingsRequest, ClientDto,
    ClientInput, CodeRequest, EmailCodeSentDto, EmailRequest, ErrorEnvelope, ExportDto,
    ExportRequest, GrantDto, GrantRequest, InvoiceDto, InvoiceInput, InvoiceStatusRequest,
    LoginRequest, LoginResponse, MfaCodeRequest, MfaDisableRequest, MfaEnableRequest, MfaSetupDto,
    MfaTokenRequest, NewUserRequest, NextNumberDto, RateSuggestionDto, RefreshRequest, SettingsDto,
    TaxDto, TaxInput, UserDto, WithholdingDto, WithholdingInput,
};
use crate::application::AppError;
use crate::application::ports::{
    AccountPort, AppResult, AttachmentPort, AuthPort, BackupPort, BankPort, ClientPort,
    ConnectionPort, EmailCodeSent, ExportPort, InvoicePort, LoginOutcome, LoginResult, MfaSetup,
    RecoveredLogin, SecurityPort, SettingsPort, TaxPort, UserPort, WithholdingPort,
};
use crate::domain::bank::{
    BankAccount, BankMovement, ImportPreview, InvoiceLinks, LinkRequest, MovementFilter,
    MovementStatus, StatementImport,
};
use crate::domain::{
    AccountAccess, AppSettings, Attachment, Backup, BackupSettings, Client, Export, Grant, Invoice,
    InvoiceDirection, InvoiceFilter, InvoiceStatus, Locale, NewUser, RateSuggestion, Tax, User,
    Withholding,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// The editor waits for a suggested rate on the UI thread, so it gets far
/// less time than other requests before falling back to manual entry.
const SUGGESTION_TIMEOUT: Duration = Duration::from_secs(15);

struct Connection {
    base_url: String,
    token: Option<String>,
    locale: Locale,
}

pub struct HttpApi {
    http: HttpClient,
    connection: RefCell<Connection>,
}

pub fn map_error(status: u16, body: &[u8]) -> AppError {
    let envelope = serde_json::from_slice::<ErrorEnvelope>(body).ok();
    if status == StatusCode::UNAUTHORIZED.as_u16() {
        return AppError::Unauthorized {
            message: envelope.map(|e| e.error.message).unwrap_or_default(),
        };
    }
    match envelope {
        Some(envelope) if !envelope.error.message.is_empty() => AppError::Server {
            status,
            code: envelope.error.code,
            message: envelope.error.message,
        },
        _ => AppError::UnexpectedResponse { status },
    }
}

impl HttpApi {
    pub fn new() -> AppResult<Self> {
        let http = HttpClient::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|e| AppError::Transport {
                detail: e.to_string(),
            })?;
        Ok(Self {
            http,
            connection: RefCell::new(Connection {
                base_url: String::new(),
                token: None,
                locale: Locale::default(),
            }),
        })
    }

    fn request(&self, method: Method, path: &str) -> AppResult<RequestBuilder> {
        let connection = self.connection.borrow();
        if connection.base_url.is_empty() {
            return Err(AppError::NoSession);
        }
        let mut builder = self
            .http
            .request(method, format!("{}{path}", connection.base_url))
            .header(ACCEPT_LANGUAGE, connection.locale.code());
        if let Some(token) = &connection.token {
            builder = builder.header(AUTHORIZATION, format!("{}{token}", routes::BEARER_PREFIX));
        }
        Ok(builder)
    }

    fn send(&self, builder: RequestBuilder) -> AppResult<Response> {
        let response = builder.send().map_err(|e| AppError::Transport {
            detail: e.to_string(),
        })?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let body = response.bytes().map(|b| b.to_vec()).unwrap_or_default();
        Err(map_error(status.as_u16(), &body))
    }

    fn read_bytes(response: Response) -> AppResult<Vec<u8>> {
        let status = response.status().as_u16();
        response
            .bytes()
            .map(|bytes| bytes.to_vec())
            .map_err(|_| AppError::UnexpectedResponse { status })
    }

    fn read<T: DeserializeOwned>(response: Response) -> AppResult<T> {
        let status = response.status().as_u16();
        response
            .json::<T>()
            .map_err(|_| AppError::UnexpectedResponse { status })
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> AppResult<T> {
        Self::read(self.send(self.request(Method::GET, path)?)?)
    }

    fn get_with<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> AppResult<T> {
        Self::read(self.send(self.request(Method::GET, path)?.query(query))?)
    }

    fn write<B: serde::Serialize, T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &B,
    ) -> AppResult<T> {
        Self::read(self.send(self.request(method, path)?.json(body))?)
    }

    fn delete(&self, path: &str) -> AppResult<()> {
        self.send(self.request(Method::DELETE, path)?).map(|_| ())
    }
}

impl ConnectionPort for HttpApi {
    fn set_server(&self, base_url: &str) {
        self.connection.borrow_mut().base_url = routes::base_url(base_url);
    }

    fn set_token(&self, token: Option<String>) {
        self.connection.borrow_mut().token = token;
    }

    fn set_locale(&self, locale: Locale) {
        self.connection.borrow_mut().locale = locale;
    }
}

impl HttpApi {
    fn session_answer(response: LoginResponse, status: u16) -> AppResult<LoginOutcome> {
        response
            .into_outcome()
            .ok_or(AppError::UnexpectedResponse { status })
    }

    /// A session answer where a second-factor request makes no sense.
    fn authenticated(response: LoginResponse) -> AppResult<LoginResult> {
        let status = StatusCode::OK.as_u16();
        match Self::session_answer(response, status)? {
            LoginOutcome::Authenticated(result) => Ok(result),
            LoginOutcome::MfaRequired(_) => Err(AppError::UnexpectedResponse { status }),
        }
    }
}

impl AuthPort for HttpApi {
    fn login(&self, username: &str, password: &str) -> AppResult<LoginOutcome> {
        let response: LoginResponse = self.write(
            Method::POST,
            routes::AUTH_LOGIN,
            &LoginRequest { username, password },
        )?;
        Self::session_answer(response, StatusCode::OK.as_u16())
    }

    fn refresh(&self, refresh_token: &str) -> AppResult<LoginResult> {
        let response: LoginResponse = self.write(
            Method::POST,
            routes::AUTH_REFRESH,
            &RefreshRequest { refresh_token },
        )?;
        Self::authenticated(response)
    }

    fn logout(&self) -> AppResult<()> {
        self.send(self.request(Method::POST, routes::AUTH_LOGOUT)?)
            .map(|_| ())
    }

    fn current_user(&self) -> AppResult<User> {
        self.get::<UserDto>(routes::ME).map(User::from)
    }

    fn login_mfa(&self, mfa_token: &str, code: &str) -> AppResult<LoginResult> {
        let response: LoginResponse = self.write(
            Method::POST,
            routes::AUTH_LOGIN_MFA,
            &MfaCodeRequest { mfa_token, code },
        )?;
        Self::authenticated(response)
    }

    fn send_mfa_email(&self, mfa_token: &str) -> AppResult<EmailCodeSent> {
        let sent: EmailCodeSentDto = self.write(
            Method::POST,
            routes::AUTH_LOGIN_MFA_EMAIL,
            &MfaTokenRequest { mfa_token },
        )?;
        Ok(EmailCodeSent {
            email_hint: sent.email_hint,
            expires_at: sent.expires_at,
        })
    }

    fn recover_mfa(&self, mfa_token: &str, code: &str) -> AppResult<RecoveredLogin> {
        let response: LoginResponse = self.write(
            Method::POST,
            routes::AUTH_LOGIN_MFA_RECOVER,
            &MfaCodeRequest { mfa_token, code },
        )?;
        let mfa_reset = response.mfa_reset;
        Ok(RecoveredLogin {
            login: Self::authenticated(response)?,
            mfa_reset,
        })
    }
}

impl SecurityPort for HttpApi {
    fn set_email(&self, email: &str) -> AppResult<User> {
        self.write::<_, UserDto>(Method::PUT, routes::ME_EMAIL, &EmailRequest { email })
            .map(User::from)
    }

    fn verify_email(&self, code: &str) -> AppResult<User> {
        self.write::<_, UserDto>(Method::POST, routes::ME_EMAIL_VERIFY, &CodeRequest { code })
            .map(User::from)
    }

    fn mfa_setup(&self) -> AppResult<MfaSetup> {
        let setup: MfaSetupDto =
            Self::read(self.send(self.request(Method::POST, routes::ME_MFA_SETUP)?)?)?;
        Ok(MfaSetup {
            secret: setup.secret,
            otpauth_url: setup.otpauth_url,
            qr_png_base64: setup.qr_png_base64,
        })
    }

    fn mfa_enable(&self, password: &str, code: &str) -> AppResult<User> {
        self.write::<_, UserDto>(
            Method::POST,
            routes::ME_MFA_ENABLE,
            &MfaEnableRequest { password, code },
        )
        .map(User::from)
    }

    fn mfa_send_disable_email(&self) -> AppResult<EmailCodeSent> {
        let sent: EmailCodeSentDto =
            Self::read(self.send(self.request(Method::POST, routes::ME_MFA_DISABLE_EMAIL)?)?)?;
        Ok(EmailCodeSent {
            email_hint: sent.email_hint,
            expires_at: sent.expires_at,
        })
    }

    fn mfa_disable(&self, password: &str, email_code: &str) -> AppResult<User> {
        self.write::<_, UserDto>(
            Method::POST,
            routes::ME_MFA_DISABLE,
            &MfaDisableRequest {
                password,
                email_code,
            },
        )
        .map(User::from)
    }
}

impl UserPort for HttpApi {
    fn list_users(&self) -> AppResult<Vec<User>> {
        let users: Vec<UserDto> = self.get(routes::USERS)?;
        Ok(users.into_iter().map(User::from).collect())
    }

    fn create_user(&self, user: &NewUser) -> AppResult<User> {
        self.write::<_, UserDto>(Method::POST, routes::USERS, &NewUserRequest::from(user))
            .map(User::from)
    }
}

impl AccountPort for HttpApi {
    fn accounts(&self) -> AppResult<Vec<AccountAccess>> {
        let accounts: Vec<AccountDto> = self.get(routes::ACCOUNTS)?;
        Ok(accounts.into_iter().map(AccountAccess::from).collect())
    }

    fn grants(&self) -> AppResult<Vec<Grant>> {
        let grants: Vec<GrantDto> = self.get(routes::ME_GRANTS)?;
        Ok(grants.into_iter().map(Grant::from).collect())
    }

    fn grant(&self, username: &str) -> AppResult<Grant> {
        self.write::<_, GrantDto>(Method::POST, routes::ME_GRANTS, &GrantRequest { username })
            .map(Grant::from)
    }

    fn revoke(&self, reader_id: i64) -> AppResult<()> {
        self.delete(&routes::grant(reader_id))
    }
}

impl ClientPort for HttpApi {
    fn list_clients(&self, account_id: i64) -> AppResult<Vec<Client>> {
        let clients: Vec<ClientDto> = self.get(&routes::account(account_id, routes::CLIENTS))?;
        Ok(clients.into_iter().map(Client::from).collect())
    }

    fn create_client(&self, account_id: i64, client: &Client) -> AppResult<Client> {
        self.write::<_, ClientDto>(
            Method::POST,
            &routes::account(account_id, routes::CLIENTS),
            &ClientInput::from(client),
        )
        .map(Client::from)
    }

    fn update_client(&self, account_id: i64, client: &Client) -> AppResult<Client> {
        let id = client
            .id
            .ok_or(AppError::UnexpectedResponse { status: 0 })?;
        self.write::<_, ClientDto>(
            Method::PUT,
            &routes::account_item(account_id, routes::CLIENTS, id),
            &ClientInput::from(client),
        )
        .map(Client::from)
    }

    fn delete_client(&self, account_id: i64, client_id: i64) -> AppResult<()> {
        self.delete(&routes::account_item(
            account_id,
            routes::CLIENTS,
            client_id,
        ))
    }
}

impl WithholdingPort for HttpApi {
    fn list_withholdings(&self, account_id: i64) -> AppResult<Vec<Withholding>> {
        let items: Vec<WithholdingDto> =
            self.get(&routes::account(account_id, routes::WITHHOLDINGS))?;
        Ok(items.into_iter().map(Withholding::from).collect())
    }

    fn create_withholding(&self, account_id: i64, w: &Withholding) -> AppResult<Withholding> {
        self.write::<_, WithholdingDto>(
            reqwest::Method::POST,
            &routes::account(account_id, routes::WITHHOLDINGS),
            &WithholdingInput::from(w),
        )
        .map(Withholding::from)
    }

    fn update_withholding(&self, account_id: i64, w: &Withholding) -> AppResult<Withholding> {
        let id = w.id.ok_or(AppError::UnexpectedResponse { status: 0 })?;
        self.write::<_, WithholdingDto>(
            reqwest::Method::PUT,
            &routes::account_item(account_id, routes::WITHHOLDINGS, id),
            &WithholdingInput::from(w),
        )
        .map(Withholding::from)
    }

    fn delete_withholding(&self, account_id: i64, withholding_id: i64) -> AppResult<()> {
        self.delete(&routes::account_item(
            account_id,
            routes::WITHHOLDINGS,
            withholding_id,
        ))
    }
}

impl TaxPort for HttpApi {
    fn list_taxes(&self, account_id: i64) -> AppResult<Vec<Tax>> {
        let taxes: Vec<TaxDto> = self.get(&routes::account(account_id, routes::TAXES))?;
        Ok(taxes.into_iter().map(Tax::from).collect())
    }

    fn create_tax(&self, account_id: i64, tax: &Tax) -> AppResult<Tax> {
        self.write::<_, TaxDto>(
            Method::POST,
            &routes::account(account_id, routes::TAXES),
            &TaxInput::from(tax),
        )
        .map(Tax::from)
    }

    fn update_tax(&self, account_id: i64, tax: &Tax) -> AppResult<Tax> {
        let id = tax.id.ok_or(AppError::UnexpectedResponse { status: 0 })?;
        self.write::<_, TaxDto>(
            Method::PUT,
            &routes::account_item(account_id, routes::TAXES, id),
            &TaxInput::from(tax),
        )
        .map(Tax::from)
    }

    fn delete_tax(&self, account_id: i64, tax_id: i64) -> AppResult<()> {
        self.delete(&routes::account_item(account_id, routes::TAXES, tax_id))
    }
}

impl InvoicePort for HttpApi {
    fn search_invoices(&self, account_id: i64, filter: &InvoiceFilter) -> AppResult<Vec<Invoice>> {
        let query: Vec<(&str, &str)> = [
            (
                routes::QUERY_DIRECTION,
                filter.direction.wire_unless_default().unwrap_or_default(),
            ),
            (routes::QUERY_NUMBER, filter.invoice_number.trim()),
            (routes::QUERY_CLIENT_DOCUMENT, filter.client_document.trim()),
            (routes::QUERY_DATE_FROM, filter.date_from.trim()),
            (routes::QUERY_DATE_TO, filter.date_to.trim()),
        ]
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .collect();
        let invoices: Vec<InvoiceDto> =
            self.get_with(&routes::account(account_id, routes::INVOICES), &query)?;
        Ok(invoices.into_iter().map(Invoice::from).collect())
    }

    fn get_invoice(&self, account_id: i64, invoice_id: i64) -> AppResult<Invoice> {
        self.get::<InvoiceDto>(&routes::account_item(
            account_id,
            routes::INVOICES,
            invoice_id,
        ))
        .map(Invoice::from)
    }

    fn next_invoice_number(&self, account_id: i64) -> AppResult<String> {
        self.get::<NextNumberDto>(&routes::invoice_action(account_id, routes::NEXT_NUMBER))
            .map(|dto| dto.invoice_number)
    }

    fn suggest_exchange_rate(
        &self,
        rate_currency_code: &str,
        currency_code: &str,
    ) -> Option<RateSuggestion> {
        let request = self
            .request(Method::GET, routes::EXCHANGE_RATE_SUGGESTION)
            .ok()?
            .query(&[
                (routes::QUERY_FROM, rate_currency_code),
                (routes::QUERY_TO, currency_code),
            ])
            .timeout(SUGGESTION_TIMEOUT);
        let dto = Self::read::<RateSuggestionDto>(self.send(request).ok()?).ok()?;
        dto.into_suggestion()
    }

    fn create_invoice(&self, account_id: i64, invoice: &Invoice) -> AppResult<Invoice> {
        self.write::<_, InvoiceDto>(
            Method::POST,
            &routes::account(account_id, routes::INVOICES),
            &InvoiceInput::from(invoice),
        )
        .map(Invoice::from)
    }

    fn update_invoice(&self, account_id: i64, invoice: &Invoice) -> AppResult<Invoice> {
        let id = invoice
            .id
            .ok_or(AppError::UnexpectedResponse { status: 0 })?;
        self.write::<_, InvoiceDto>(
            Method::PUT,
            &routes::account_item(account_id, routes::INVOICES, id),
            &InvoiceInput::from(invoice),
        )
        .map(Invoice::from)
    }

    fn delete_invoice(&self, account_id: i64, invoice_id: i64) -> AppResult<()> {
        self.delete(&routes::account_item(
            account_id,
            routes::INVOICES,
            invoice_id,
        ))
    }

    fn download_invoice_pdf(&self, account_id: i64, invoice_id: i64) -> AppResult<Vec<u8>> {
        Self::read_bytes(
            self.send(self.request(Method::GET, &routes::invoice_pdf(account_id, invoice_id))?)?,
        )
    }

    fn update_invoice_status(
        &self,
        account_id: i64,
        invoice_id: i64,
        status: InvoiceStatus,
    ) -> AppResult<Invoice> {
        self.write::<_, InvoiceDto>(
            Method::PUT,
            &routes::invoice_status(account_id, invoice_id),
            &InvoiceStatusRequest {
                status: status.as_str(),
            },
        )
        .map(Invoice::from)
    }
}

impl ExportPort for HttpApi {
    fn request_export(
        &self,
        account_id: i64,
        direction: InvoiceDirection,
        invoice_ids: &[i64],
        local_timestamp: &str,
    ) -> AppResult<Export> {
        self.write::<_, ExportDto>(
            Method::POST,
            &routes::invoice_action(account_id, routes::EXPORT),
            &ExportRequest {
                invoice_ids,
                direction: direction.wire_unless_default(),
                local_timestamp,
            },
        )
        .map(Export::from)
    }

    fn list_exports(&self, account_id: i64) -> AppResult<Vec<Export>> {
        let exports: Vec<ExportDto> = self.get(&routes::account(account_id, routes::EXPORTS))?;
        Ok(exports.into_iter().map(Export::from).collect())
    }

    fn get_export(&self, account_id: i64, export_id: i64) -> AppResult<Export> {
        self.get::<ExportDto>(&routes::account_item(
            account_id,
            routes::EXPORTS,
            export_id,
        ))
        .map(Export::from)
    }

    fn download_export(&self, account_id: i64, export_id: i64) -> AppResult<Vec<u8>> {
        Self::read_bytes(
            self.send(self.request(Method::GET, &routes::export_download(account_id, export_id))?)?,
        )
    }

    fn delete_export(&self, account_id: i64, export_id: i64) -> AppResult<()> {
        self.delete(&routes::account_item(
            account_id,
            routes::EXPORTS,
            export_id,
        ))
    }
}

impl BackupPort for HttpApi {
    fn get_backup_settings(&self) -> AppResult<BackupSettings> {
        self.get::<BackupSettingsDto>(routes::ADMIN_BACKUPS_SETTINGS)
            .map(BackupSettings::from)
    }

    fn put_backup_settings(&self, settings: &BackupSettings) -> AppResult<BackupSettings> {
        self.write::<_, BackupSettingsDto>(
            Method::PUT,
            routes::ADMIN_BACKUPS_SETTINGS,
            &BackupSettingsRequest::from(settings),
        )
        .map(BackupSettings::from)
    }

    fn list_backups(&self) -> AppResult<Vec<Backup>> {
        let backups: Vec<BackupDto> = self.get(routes::ADMIN_BACKUPS)?;
        Ok(backups.into_iter().map(Backup::from).collect())
    }

    fn create_backup(&self) -> AppResult<Backup> {
        Self::read::<BackupDto>(self.send(self.request(Method::POST, routes::ADMIN_BACKUPS)?)?)
            .map(Backup::from)
    }

    fn download_backup(&self, backup_id: i64) -> AppResult<Vec<u8>> {
        Self::read_bytes(
            self.send(self.request(Method::GET, &routes::backup_download(backup_id))?)?,
        )
    }

    fn delete_backup(&self, backup_id: i64) -> AppResult<()> {
        self.delete(&routes::backup(backup_id))
    }
}

impl AttachmentPort for HttpApi {
    fn list_attachments(&self, account_id: i64, invoice_id: i64) -> AppResult<Vec<Attachment>> {
        let attachments: Vec<AttachmentDto> =
            self.get(&routes::attachments(account_id, invoice_id))?;
        Ok(attachments.into_iter().map(Attachment::from).collect())
    }

    fn upload_attachments(
        &self,
        account_id: i64,
        invoice_id: i64,
        files: &[PathBuf],
    ) -> AppResult<Vec<Attachment>> {
        let mut form = multipart::Form::new();
        for path in files {
            form =
                form.file(routes::MULTIPART_FILE_FIELD, path)
                    .map_err(|e| AppError::LocalFile {
                        detail: format!("{}: {e}", path.display()),
                    })?;
        }
        let builder = self
            .request(Method::POST, &routes::attachments(account_id, invoice_id))?
            .multipart(form);
        let attachments: Vec<AttachmentDto> = Self::read(self.send(builder)?)?;
        Ok(attachments.into_iter().map(Attachment::from).collect())
    }

    fn download_attachment(
        &self,
        account_id: i64,
        invoice_id: i64,
        attachment_id: i64,
    ) -> AppResult<Vec<u8>> {
        Self::read_bytes(self.send(self.request(
            Method::GET,
            &routes::attachment(account_id, invoice_id, attachment_id),
        )?)?)
    }

    fn delete_attachment(
        &self,
        account_id: i64,
        invoice_id: i64,
        attachment_id: i64,
    ) -> AppResult<()> {
        self.delete(&routes::attachment(account_id, invoice_id, attachment_id))
    }
}

impl SettingsPort for HttpApi {
    fn get_settings(&self, account_id: i64) -> AppResult<AppSettings> {
        self.get::<SettingsDto>(&routes::account(account_id, routes::SETTINGS))
            .map(AppSettings::from)
    }

    fn put_settings(&self, account_id: i64, settings: &AppSettings) -> AppResult<AppSettings> {
        self.write::<_, SettingsDto>(
            Method::PUT,
            &routes::account(account_id, routes::SETTINGS),
            &SettingsDto::from(settings),
        )
        .map(AppSettings::from)
    }
}

impl HttpApi {
    fn statement_form(file: &std::path::Path) -> AppResult<multipart::Form> {
        multipart::Form::new()
            .file(routes::MULTIPART_FILE_FIELD, file)
            .map_err(|e| AppError::LocalFile {
                detail: format!("{}: {e}", file.display()),
            })
    }
}

impl BankPort for HttpApi {
    fn list_bank_accounts(&self, account_id: i64) -> AppResult<Vec<BankAccount>> {
        let items: Vec<BankAccountDto> =
            self.get(&routes::account(account_id, routes::BANK_ACCOUNTS))?;
        Ok(items.into_iter().map(BankAccount::from).collect())
    }

    fn create_bank_account(&self, account_id: i64, bank: &BankAccount) -> AppResult<BankAccount> {
        self.write::<_, BankAccountDto>(
            Method::POST,
            &routes::account(account_id, routes::BANK_ACCOUNTS),
            &BankAccountRequest::from(bank),
        )
        .map(BankAccount::from)
    }

    fn update_bank_account(&self, account_id: i64, bank: &BankAccount) -> AppResult<BankAccount> {
        let id = bank.id.ok_or(AppError::UnexpectedResponse { status: 0 })?;
        self.write::<_, BankAccountDto>(
            Method::PUT,
            &routes::account_item(account_id, routes::BANK_ACCOUNTS, id),
            &BankAccountRequest::from(bank),
        )
        .map(BankAccount::from)
    }

    fn delete_bank_account(&self, account_id: i64, bank_account_id: i64) -> AppResult<()> {
        self.delete(&routes::account_item(
            account_id,
            routes::BANK_ACCOUNTS,
            bank_account_id,
        ))
    }

    fn list_statements(
        &self,
        account_id: i64,
        bank_account_id: i64,
    ) -> AppResult<Vec<StatementImport>> {
        let items: Vec<StatementImportDto> =
            self.get(&routes::statements(account_id, bank_account_id))?;
        Ok(items.into_iter().map(StatementImport::from).collect())
    }

    fn delete_statement(&self, account_id: i64, statement_id: i64) -> AppResult<()> {
        self.delete(&routes::account_item(
            account_id,
            routes::STATEMENTS,
            statement_id,
        ))
    }

    fn preview_statement(
        &self,
        account_id: i64,
        bank_account_id: i64,
        file: &std::path::Path,
    ) -> AppResult<ImportPreview> {
        let builder = self
            .request(
                Method::POST,
                &routes::statements(account_id, bank_account_id),
            )?
            .query(&[(routes::QUERY_DRY_RUN, "true")])
            .multipart(Self::statement_form(file)?);
        Self::read::<ImportPreviewDto>(self.send(builder)?).map(ImportPreview::from)
    }

    fn import_statement(
        &self,
        account_id: i64,
        bank_account_id: i64,
        file: &std::path::Path,
    ) -> AppResult<StatementImport> {
        let builder = self
            .request(
                Method::POST,
                &routes::statements(account_id, bank_account_id),
            )?
            .multipart(Self::statement_form(file)?);
        Self::read::<StatementImportDto>(self.send(builder)?).map(StatementImport::from)
    }

    fn list_movements(
        &self,
        account_id: i64,
        filter: &MovementFilter,
    ) -> AppResult<Vec<BankMovement>> {
        let numbers: Vec<(&str, String)> = [
            ("bank_account_id", filter.bank_account_id),
            ("limit", filter.limit),
            ("offset", filter.offset),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|v| (name, v.to_string())))
        .collect();
        let texts = [
            ("status", filter.status.map_or("", MovementStatus::as_str)),
            ("direction", filter.direction.map_or("", |d| d.as_str())),
            ("q", filter.query.trim()),
            ("amount", filter.amount.trim()),
            (routes::QUERY_FROM, filter.date_from.trim()),
            (routes::QUERY_TO, filter.date_to.trim()),
        ];
        let query: Vec<(&str, &str)> = texts
            .into_iter()
            .filter(|(_, value)| !value.is_empty())
            .chain(numbers.iter().map(|(name, value)| (*name, value.as_str())))
            .collect();
        let items: Vec<BankMovementDto> =
            self.get_with(&routes::account(account_id, routes::BANK_MOVEMENTS), &query)?;
        Ok(items.into_iter().map(BankMovement::from).collect())
    }

    fn set_movement_status(
        &self,
        account_id: i64,
        movement_id: i64,
        status: MovementStatus,
    ) -> AppResult<BankMovement> {
        self.write::<_, BankMovementDto>(
            Method::PATCH,
            &routes::account_item(account_id, routes::BANK_MOVEMENTS, movement_id),
            &MovementStatusRequest {
                status: status.as_str(),
            },
        )
        .map(BankMovement::from)
    }

    fn invoice_links(&self, account_id: i64, invoice_id: i64) -> AppResult<InvoiceLinks> {
        self.get::<BankLinksDto>(&routes::bank_links(account_id, invoice_id))
            .map(InvoiceLinks::from)
    }

    fn link_movement(
        &self,
        account_id: i64,
        invoice_id: i64,
        request: &LinkRequest,
    ) -> AppResult<InvoiceLinks> {
        self.write::<_, BankLinksDto>(
            Method::POST,
            &routes::bank_links(account_id, invoice_id),
            &BankLinkRequest::from(request),
        )
        .map(InvoiceLinks::from)
    }

    fn unlink_movement(&self, account_id: i64, invoice_id: i64, movement_id: i64) -> AppResult<()> {
        self.delete(&routes::bank_link(account_id, invoice_id, movement_id))
    }
}
