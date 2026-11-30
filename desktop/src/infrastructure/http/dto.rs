use serde::{Deserialize, Serialize};

use crate::application::ports::{LoginOutcome, LoginResult, MfaChallenge};
use crate::domain::backup::{BackupKind, BackupStatus, Frequency, Weekday};

use crate::domain::{
    AccountAccess, AmountsIn, AppSettings, Attachment, Backup, BackupSettings, Client, Export,
    ExportStatus, Grant, Invoice, InvoiceDirection, InvoiceItem, InvoicePayment, InvoiceStatus,
    InvoiceTax, InvoiceWithholding, Locale, NewUser, Permission, RateSuggestion, Role,
    SubtrahendKind, Tax, TaxUnit, ThemeMode, User, UserSummary, Withholding, WithholdingBase,
};

#[derive(Debug, Deserialize)]
pub struct ErrorEnvelope {
    pub error: ErrorBody,
}

#[derive(Debug, Deserialize)]
pub struct ErrorBody {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct LoginRequest<'a> {
    pub username: &'a str,
    pub password: &'a str,
}

#[derive(Debug, Serialize)]
pub struct RefreshRequest<'a> {
    pub refresh_token: &'a str,
}

#[derive(Debug, Serialize)]
pub struct MfaCodeRequest<'a> {
    pub mfa_token: &'a str,
    pub code: &'a str,
}

#[derive(Debug, Serialize)]
pub struct MfaTokenRequest<'a> {
    pub mfa_token: &'a str,
}

#[derive(Debug, Deserialize)]
pub struct EmailCodeSentDto {
    #[serde(default)]
    pub email_hint: String,
    #[serde(default)]
    pub expires_at: String,
}

#[derive(Debug, Serialize)]
pub struct EmailRequest<'a> {
    pub email: &'a str,
}

#[derive(Debug, Serialize)]
pub struct CodeRequest<'a> {
    pub code: &'a str,
}

#[derive(Debug, Serialize)]
pub struct MfaEnableRequest<'a> {
    pub password: &'a str,
    pub code: &'a str,
}

#[derive(Debug, Serialize)]
pub struct MfaDisableRequest<'a> {
    pub password: &'a str,
    pub email_code: &'a str,
}

#[derive(Debug, Deserialize)]
pub struct MfaSetupDto {
    pub secret: String,
    #[serde(default)]
    pub otpauth_url: String,
    #[serde(default)]
    pub qr_png_base64: String,
}

/// Answer of login and refresh. Login may instead ask for a second factor
/// (`mfa_required`), so every field is optional here and `into_outcome`
/// decides what the answer is.
#[derive(Debug, Default, Deserialize)]
pub struct LoginResponse {
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub expires_at: String,
    #[serde(default)]
    pub user: Option<UserDto>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub mfa_required: bool,
    #[serde(default)]
    pub mfa_token: Option<String>,
    #[serde(default)]
    pub mfa_expires_at: String,
    /// Set by the recovery login when it turned the second factor off.
    #[serde(default)]
    pub mfa_reset: bool,
}

impl LoginResponse {
    /// `None` when the answer is neither a session nor a second-factor request.
    pub fn into_outcome(self) -> Option<LoginOutcome> {
        if self.mfa_required {
            return Some(LoginOutcome::MfaRequired(MfaChallenge {
                mfa_token: self.mfa_token?,
                expires_at: self.mfa_expires_at,
            }));
        }
        Some(LoginOutcome::Authenticated(LoginResult {
            token: self.token?,
            expires_at: self.expires_at,
            refresh_token: self.refresh_token?,
            user: self.user?.into(),
        }))
    }
}

#[derive(Debug, Deserialize)]
pub struct UserDto {
    pub id: i64,
    pub username: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub email_verified: bool,
    #[serde(default)]
    pub mfa_enabled: bool,
}

impl From<UserDto> for User {
    fn from(dto: UserDto) -> Self {
        User {
            id: dto.id,
            username: dto.username,
            display_name: dto.display_name,
            role: Role::parse(&dto.role),
            created_at: dto.created_at,
            email: dto.email.filter(|email| !email.is_empty()),
            email_verified: dto.email_verified,
            mfa_enabled: dto.mfa_enabled,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct NewUserRequest<'a> {
    pub username: &'a str,
    pub display_name: &'a str,
    pub password: &'a str,
    pub role: &'a str,
}

impl<'a> From<&'a NewUser> for NewUserRequest<'a> {
    fn from(user: &'a NewUser) -> Self {
        NewUserRequest {
            username: &user.username,
            display_name: &user.display_name,
            password: &user.password,
            role: user.role.as_str(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct UserSummaryDto {
    pub id: i64,
    pub username: String,
    #[serde(default)]
    pub display_name: String,
}

impl From<UserSummaryDto> for UserSummary {
    fn from(dto: UserSummaryDto) -> Self {
        UserSummary {
            id: dto.id,
            username: dto.username,
            display_name: dto.display_name,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct AccountDto {
    pub owner: UserSummaryDto,
    pub permission: String,
}

impl From<AccountDto> for AccountAccess {
    fn from(dto: AccountDto) -> Self {
        AccountAccess {
            owner: dto.owner.into(),
            permission: Permission::parse(&dto.permission),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct GrantRequest<'a> {
    pub username: &'a str,
}

#[derive(Debug, Deserialize)]
pub struct GrantDto {
    pub reader: UserSummaryDto,
    #[serde(default)]
    pub created_at: String,
}

impl From<GrantDto> for Grant {
    fn from(dto: GrantDto) -> Self {
        Grant {
            reader: dto.reader.into(),
            created_at: dto.created_at,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SettingsDto {
    pub currency_code: String,
    pub currency_symbol: String,
    pub theme: String,
    pub locale: String,
    #[serde(default)]
    pub issuer_name: String,
    #[serde(default)]
    pub issuer_document: String,
    #[serde(default)]
    pub issuer_address: String,
    #[serde(default)]
    pub issuer_phone: String,
    #[serde(default)]
    pub issuer_email: String,
}

impl From<SettingsDto> for AppSettings {
    fn from(dto: SettingsDto) -> Self {
        AppSettings {
            currency_code: dto.currency_code,
            currency_symbol: dto.currency_symbol,
            theme: ThemeMode::parse(&dto.theme),
            locale: Locale::parse_or_default(&dto.locale),
            issuer_name: dto.issuer_name,
            issuer_document: dto.issuer_document,
            issuer_address: dto.issuer_address,
            issuer_phone: dto.issuer_phone,
            issuer_email: dto.issuer_email,
        }
    }
}

impl From<&AppSettings> for SettingsDto {
    fn from(settings: &AppSettings) -> Self {
        SettingsDto {
            currency_code: settings.currency_code.clone(),
            currency_symbol: settings.currency_symbol.clone(),
            theme: settings.theme.as_str().to_string(),
            locale: settings.locale.code().to_string(),
            issuer_name: settings.issuer_name.clone(),
            issuer_document: settings.issuer_document.clone(),
            issuer_address: settings.issuer_address.clone(),
            issuer_phone: settings.issuer_phone.clone(),
            issuer_email: settings.issuer_email.clone(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ClientDto {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub document_type: String,
    #[serde(default)]
    pub document_number: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub city: String,
}

impl From<ClientDto> for Client {
    fn from(dto: ClientDto) -> Self {
        Client {
            id: Some(dto.id),
            name: dto.name,
            document_type: dto.document_type,
            document_number: dto.document_number,
            email: dto.email,
            phone: dto.phone,
            address: dto.address,
            city: dto.city,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ClientInput<'a> {
    pub name: &'a str,
    pub document_type: &'a str,
    pub document_number: &'a str,
    pub email: &'a str,
    pub phone: &'a str,
    pub address: &'a str,
    pub city: &'a str,
}

impl<'a> From<&'a Client> for ClientInput<'a> {
    fn from(client: &'a Client) -> Self {
        ClientInput {
            name: &client.name,
            document_type: &client.document_type,
            document_number: &client.document_number,
            email: &client.email,
            phone: &client.phone,
            address: &client.address,
            city: &client.city,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct TaxDto {
    pub id: i64,
    pub name: String,
    pub rate: f64,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub active: bool,
}

impl From<TaxDto> for Tax {
    fn from(dto: TaxDto) -> Self {
        Tax {
            id: Some(dto.id),
            name: dto.name,
            rate: dto.rate,
            is_default: dto.is_default,
            active: dto.active,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct TaxInput<'a> {
    pub name: &'a str,
    pub rate: f64,
    pub is_default: bool,
    pub active: bool,
}

impl<'a> From<&'a Tax> for TaxInput<'a> {
    fn from(tax: &'a Tax) -> Self {
        TaxInput {
            name: &tax.name,
            rate: tax.rate,
            is_default: tax.is_default,
            active: tax.active,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct WithholdingDto {
    pub id: i64,
    pub name: String,
    pub rate: f64,
    #[serde(default)]
    pub base: String,
    #[serde(default)]
    pub base_tax_id: Option<i64>,
    #[serde(default)]
    pub subtrahend: Option<f64>,
    #[serde(default)]
    pub subtrahend_currency_code: Option<String>,
    #[serde(default)]
    pub subtrahend_currency_symbol: Option<String>,
    #[serde(default)]
    pub subtrahend_kind: Option<String>,
    #[serde(default)]
    pub subtrahend_factor: Option<f64>,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub active: bool,
}

impl From<WithholdingDto> for Withholding {
    fn from(dto: WithholdingDto) -> Self {
        Withholding {
            id: Some(dto.id),
            name: dto.name,
            rate: dto.rate,
            base: WithholdingBase::parse(&dto.base),
            base_tax_id: dto.base_tax_id,
            subtrahend: dto.subtrahend,
            subtrahend_currency_code: dto.subtrahend_currency_code.unwrap_or_default(),
            subtrahend_currency_symbol: dto.subtrahend_currency_symbol.unwrap_or_default(),
            subtrahend_kind: kind_or_legacy(dto.subtrahend_kind.as_deref(), dto.subtrahend),
            subtrahend_factor: dto.subtrahend_factor,
            is_default: dto.is_default,
            active: dto.active,
        }
    }
}

/// The kind the server sent; a response without it (older server) is `Fixed`
/// when it carries an amount.
fn kind_or_legacy(kind: Option<&str>, subtrahend: Option<f64>) -> SubtrahendKind {
    match kind {
        Some(kind) => SubtrahendKind::parse(kind),
        None => SubtrahendKind::infer_legacy(subtrahend),
    }
}

#[derive(Debug, Serialize)]
pub struct WithholdingInput<'a> {
    pub name: &'a str,
    pub rate: f64,
    pub base: &'static str,
    pub base_tax_id: Option<i64>,
    pub subtrahend: Option<f64>,
    pub subtrahend_currency_code: Option<&'a str>,
    pub subtrahend_currency_symbol: Option<&'a str>,
    pub subtrahend_kind: &'static str,
    pub subtrahend_factor: Option<f64>,
    pub is_default: bool,
    pub active: bool,
}

impl<'a> From<&'a Withholding> for WithholdingInput<'a> {
    fn from(w: &'a Withholding) -> Self {
        let fixed = w.subtrahend_kind == SubtrahendKind::Fixed;
        WithholdingInput {
            name: &w.name,
            rate: w.rate,
            base: w.base.as_str(),
            base_tax_id: (w.base == WithholdingBase::Tax)
                .then_some(w.base_tax_id)
                .flatten(),
            subtrahend: fixed.then(|| w.effective_subtrahend()).flatten(),
            subtrahend_currency_code: fixed
                .then(|| {
                    w.effective_subtrahend()
                        .map(|_| w.subtrahend_currency_code.trim())
                })
                .flatten(),
            subtrahend_currency_symbol: fixed
                .then(|| {
                    w.effective_subtrahend()
                        .map(|_| w.subtrahend_currency_symbol.trim())
                })
                .flatten(),
            subtrahend_kind: w.subtrahend_kind.as_str(),
            subtrahend_factor: (w.subtrahend_kind == SubtrahendKind::TaxUnitFactor)
                .then_some(w.subtrahend_factor)
                .flatten(),
            is_default: w.is_default,
            active: w.active,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct InvoiceItemDto {
    #[serde(default)]
    pub id: Option<i64>,
    pub description: String,
    pub quantity: f64,
    pub unit_price: f64,
    /// Absent (an older server) or `null` outside base mode.
    #[serde(default)]
    pub base_unit_price: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub struct InvoiceWithholdingDto {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub withholding_id: Option<i64>,
    pub name: String,
    pub rate: f64,
    #[serde(default)]
    pub base: String,
    #[serde(default)]
    pub base_tax_key: Option<String>,
    #[serde(default)]
    pub subtrahend: Option<f64>,
    #[serde(default)]
    pub subtrahend_currency_code: Option<String>,
    #[serde(default)]
    pub subtrahend_currency_symbol: Option<String>,
    #[serde(default)]
    pub subtrahend_kind: Option<String>,
    #[serde(default)]
    pub subtrahend_factor: Option<f64>,
    #[serde(default)]
    pub tax_unit_value: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub struct InvoiceTaxDto {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub tax_id: Option<i64>,
    #[serde(default)]
    pub key: String,
    pub name: String,
    pub rate: f64,
}

fn default_fiscal() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub struct InvoicePaymentDto {
    pub date: String,
    #[serde(default)]
    pub reference: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct InvoiceDto {
    pub id: i64,
    /// Missing (an older server) reads as issued.
    #[serde(default)]
    pub direction: String,
    pub invoice_number: String,
    #[serde(default)]
    pub supplier_reference: Option<String>,
    #[serde(default)]
    pub payment: Option<InvoicePaymentDto>,
    /// Missing (an older server) reads as fiscal.
    #[serde(default = "default_fiscal")]
    pub fiscal: bool,
    pub date: String,
    pub client_id: i64,
    #[serde(default)]
    pub notes: String,
    pub currency_code: String,
    #[serde(default)]
    pub currency_symbol: String,
    pub exchange_rate: f64,
    pub rate_currency_code: String,
    #[serde(default)]
    pub rate_currency_symbol: String,
    /// Absent (an older server) or `null` is a manual rate.
    #[serde(default)]
    pub exchange_rate_source: Option<String>,
    /// Missing (an older server) reads as `invoice`.
    #[serde(default)]
    pub amounts_in: String,
    #[serde(default)]
    pub items: Vec<InvoiceItemDto>,
    #[serde(default)]
    pub taxes: Vec<InvoiceTaxDto>,
    #[serde(default)]
    pub withholdings: Vec<InvoiceWithholdingDto>,
    #[serde(default)]
    pub status: String,
}

impl From<InvoiceDto> for Invoice {
    fn from(dto: InvoiceDto) -> Self {
        let invoice_id = Some(dto.id);
        Invoice {
            id: invoice_id,
            direction: InvoiceDirection::parse(&dto.direction),
            invoice_number: dto.invoice_number,
            supplier_reference: dto.supplier_reference.unwrap_or_default(),
            payment: dto.payment.map(|payment| InvoicePayment {
                date: payment.date,
                reference: payment.reference.filter(|r| !r.trim().is_empty()),
            }),
            fiscal: dto.fiscal,
            date: dto.date,
            client_id: dto.client_id,
            notes: dto.notes,
            currency_code: dto.currency_code,
            currency_symbol: dto.currency_symbol,
            exchange_rate: dto.exchange_rate,
            rate_currency_code: dto.rate_currency_code,
            rate_currency_symbol: dto.rate_currency_symbol,
            exchange_rate_source: dto.exchange_rate_source.filter(|s| !s.is_empty()),
            amounts_in: AmountsIn::parse(&dto.amounts_in),
            items: dto
                .items
                .into_iter()
                .map(|item| InvoiceItem {
                    id: item.id,
                    invoice_id,
                    description: item.description,
                    quantity: item.quantity,
                    unit_price: item.unit_price,
                    base_unit_price: item.base_unit_price,
                })
                .collect(),
            taxes: dto
                .taxes
                .into_iter()
                .map(|tax| InvoiceTax {
                    id: tax.id,
                    tax_id: tax.tax_id,
                    key: tax.key,
                    name: tax.name,
                    rate: tax.rate,
                })
                .collect(),
            withholdings: dto
                .withholdings
                .into_iter()
                .map(|w| InvoiceWithholding {
                    id: w.id,
                    withholding_id: w.withholding_id,
                    name: w.name,
                    rate: w.rate,
                    base: WithholdingBase::parse(&w.base),
                    base_tax_key: w.base_tax_key.filter(|key| !key.is_empty()),
                    subtrahend: w.subtrahend,
                    subtrahend_currency_code: w.subtrahend_currency_code.unwrap_or_default(),
                    subtrahend_currency_symbol: w.subtrahend_currency_symbol.unwrap_or_default(),
                    subtrahend_kind: kind_or_legacy(w.subtrahend_kind.as_deref(), w.subtrahend),
                    subtrahend_factor: w.subtrahend_factor,
                    tax_unit_value: w.tax_unit_value,
                })
                .collect(),
            status: InvoiceStatus::parse(&dto.status),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct InvoiceStatusRequest {
    pub status: &'static str,
}

#[derive(Debug, Serialize)]
pub struct ExportRequest<'a> {
    pub invoice_ids: &'a [i64],
    /// Omitted for issued invoices (the server default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<&'static str>,
    pub local_timestamp: &'a str,
}

/// Wire shape of a queued export; every field but `id` tolerates being
/// missing or null, and an unknown status reads as failed.
#[derive(Debug, Deserialize)]
pub struct ExportDto {
    pub id: i64,
    #[serde(default)]
    pub direction: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub invoice_count: Option<i64>,
    #[serde(default)]
    pub size_bytes: Option<i64>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub finished_at: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub error_code: Option<String>,
}

impl From<ExportDto> for Export {
    fn from(dto: ExportDto) -> Self {
        Export {
            id: dto.id,
            direction: InvoiceDirection::parse(dto.direction.as_deref().unwrap_or_default()),
            status: ExportStatus::parse(dto.status.as_deref().unwrap_or_default()),
            file_name: dto.file_name.unwrap_or_default(),
            invoice_count: dto.invoice_count.unwrap_or_default(),
            size_bytes: dto.size_bytes,
            created_at: dto.created_at.unwrap_or_default(),
            finished_at: dto.finished_at,
            expires_at: dto.expires_at,
            error_code: dto.error_code,
        }
    }
}

/// Wire shape of a backup; every field but `id` tolerates being missing or
/// null, and an unknown status reads as failed.
#[derive(Debug, Deserialize)]
pub struct BackupDto {
    pub id: i64,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub size_bytes: Option<i64>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub finished_at: Option<String>,
}

impl From<BackupDto> for Backup {
    fn from(dto: BackupDto) -> Self {
        Backup {
            id: dto.id,
            kind: BackupKind::parse(dto.kind.as_deref().unwrap_or_default()),
            status: BackupStatus::parse(dto.status.as_deref().unwrap_or_default()),
            file_name: dto.file_name,
            size_bytes: dto.size_bytes,
            error: dto.error,
            created_at: dto.created_at.unwrap_or_default(),
            finished_at: dto.finished_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct BackupSettingsDto {
    pub enabled: bool,
    #[serde(default)]
    pub frequency: Option<String>,
    #[serde(default)]
    pub weekday: Option<String>,
    #[serde(default)]
    pub day_of_month: Option<u32>,
    #[serde(default)]
    pub time: Option<String>,
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub retention: Option<u32>,
    #[serde(default)]
    pub next_run_at: Option<String>,
}

impl From<BackupSettingsDto> for BackupSettings {
    fn from(dto: BackupSettingsDto) -> Self {
        let defaults = BackupSettings::default();
        BackupSettings {
            enabled: dto.enabled,
            frequency: Frequency::parse(dto.frequency.as_deref().unwrap_or_default()),
            weekday: dto.weekday.as_deref().and_then(Weekday::parse),
            day_of_month: dto.day_of_month,
            time: dto.time.unwrap_or(defaults.time),
            timezone: dto.timezone.unwrap_or(defaults.timezone),
            retention: dto.retention.unwrap_or(defaults.retention),
            next_run_at: dto.next_run_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct BackupSettingsRequest<'a> {
    pub enabled: bool,
    pub frequency: &'static str,
    pub weekday: Option<&'static str>,
    pub day_of_month: Option<u32>,
    pub time: &'a str,
    pub timezone: &'a str,
    pub retention: u32,
}

impl<'a> From<&'a BackupSettings> for BackupSettingsRequest<'a> {
    fn from(settings: &'a BackupSettings) -> Self {
        Self {
            enabled: settings.enabled,
            frequency: settings.frequency.as_str(),
            weekday: settings.weekday.map(Weekday::as_str),
            day_of_month: settings.day_of_month,
            time: &settings.time,
            timezone: &settings.timezone,
            retention: settings.retention,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct InvoiceItemInput<'a> {
    pub description: &'a str,
    pub quantity: f64,
    pub unit_price: f64,
    /// Only sent in base mode, where the server derives `unit_price` from it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_unit_price: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct InvoiceTaxInput<'a> {
    pub tax_id: Option<i64>,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub key: &'a str,
    pub name: &'a str,
    pub rate: f64,
}

#[derive(Debug, Serialize)]
pub struct InvoiceWithholdingInput<'a> {
    pub withholding_id: Option<i64>,
    pub name: &'a str,
    pub rate: f64,
    pub base: &'static str,
    pub base_tax_key: Option<&'a str>,
    pub subtrahend: Option<f64>,
    pub subtrahend_currency_code: Option<&'a str>,
    pub subtrahend_currency_symbol: Option<&'a str>,
    pub subtrahend_kind: &'static str,
    pub subtrahend_factor: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct InvoiceInput<'a> {
    /// Omitted for issued invoices (the server default); immutable on update.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<&'static str>,
    /// Payment notes only: the supplier's invoice number, typed by hand.
    /// The server numbers every note, so no `invoice_number` is sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supplier_reference: Option<&'a str>,
    pub fiscal: bool,
    pub date: &'a str,
    pub client_id: i64,
    pub notes: &'a str,
    pub currency_code: &'a str,
    pub currency_symbol: &'a str,
    pub exchange_rate: f64,
    pub rate_currency_code: &'a str,
    pub rate_currency_symbol: &'a str,
    /// Only sent for a rate applied from a suggestion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange_rate_source: Option<&'a str>,
    pub amounts_in: &'static str,
    pub items: Vec<InvoiceItemInput<'a>>,
    pub taxes: Vec<InvoiceTaxInput<'a>>,
    pub withholdings: Vec<InvoiceWithholdingInput<'a>>,
}

impl<'a> From<&'a Invoice> for InvoiceInput<'a> {
    fn from(invoice: &'a Invoice) -> Self {
        InvoiceInput {
            direction: invoice.direction.wire_unless_default(),
            supplier_reference: invoice
                .direction
                .has_supplier_reference()
                .then_some(invoice.supplier_reference.trim()),
            fiscal: invoice.fiscal,
            date: &invoice.date,
            client_id: invoice.client_id,
            notes: &invoice.notes,
            currency_code: &invoice.currency_code,
            currency_symbol: &invoice.currency_symbol,
            exchange_rate: invoice.exchange_rate,
            rate_currency_code: &invoice.rate_currency_code,
            rate_currency_symbol: &invoice.rate_currency_symbol,
            exchange_rate_source: invoice
                .exchange_rate_source
                .as_deref()
                .filter(|_| invoice.needs_exchange_rate()),
            amounts_in: invoice.amounts_in.as_str(),
            items: invoice
                .items
                .iter()
                .map(|item| InvoiceItemInput {
                    description: &item.description,
                    quantity: item.quantity,
                    unit_price: item.unit_price,
                    base_unit_price: item
                        .base_unit_price
                        .filter(|_| invoice.amounts_in.is_base()),
                })
                .collect(),
            taxes: invoice
                .taxes
                .iter()
                .map(|tax| InvoiceTaxInput {
                    tax_id: tax.tax_id,
                    key: tax.key.trim(),
                    name: &tax.name,
                    rate: tax.rate,
                })
                .collect(),
            withholdings: invoice
                .withholdings
                .iter()
                .map(|w| {
                    let stored = w.subtrahend_kind != SubtrahendKind::TaxUnitFactor;
                    InvoiceWithholdingInput {
                        withholding_id: w.withholding_id,
                        name: &w.name,
                        rate: w.rate,
                        base: w.base.as_str(),
                        base_tax_key: (w.base == WithholdingBase::Tax)
                            .then_some(w.base_tax_key.as_deref())
                            .flatten(),
                        // The server computes a tax unit subtrahend; only the
                        // kind and the factor travel.
                        subtrahend: stored.then(|| w.effective_subtrahend()).flatten(),
                        subtrahend_currency_code: stored
                            .then(|| {
                                w.effective_subtrahend()
                                    .map(|_| w.subtrahend_currency_code.trim())
                            })
                            .flatten(),
                        subtrahend_currency_symbol: stored
                            .then(|| {
                                w.effective_subtrahend()
                                    .map(|_| w.subtrahend_currency_symbol.trim())
                            })
                            .flatten(),
                        subtrahend_kind: w.subtrahend_kind.as_str(),
                        subtrahend_factor: (!stored).then_some(w.subtrahend_factor).flatten(),
                    }
                })
                .collect(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct NextNumberDto {
    pub invoice_number: String,
}

#[derive(Debug, Deserialize)]
pub struct TaxUnitDto {
    #[serde(default)]
    pub valid_from: String,
    #[serde(default)]
    pub value: f64,
    #[serde(default)]
    pub gazette_ref: Option<String>,
}

impl TaxUnitDto {
    /// A missing, zero or non-finite value is "no tax unit", never 0.
    pub fn into_tax_unit(self) -> Option<TaxUnit> {
        (self.value.is_finite() && self.value > 0.0).then_some(TaxUnit {
            valid_from: self.valid_from,
            value: self.value,
            gazette_ref: self.gazette_ref.filter(|g| !g.is_empty()),
        })
    }
}

/// `available: false` (or any incomplete payload) is "no suggestion".
#[derive(Debug, Deserialize)]
pub struct RateSuggestionDto {
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub rate: f64,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub fetched_at: String,
    #[serde(default)]
    pub age_seconds: Option<u64>,
    #[serde(default)]
    pub stale: bool,
}

impl RateSuggestionDto {
    pub fn into_suggestion(self) -> Option<RateSuggestion> {
        (self.available && self.rate.is_finite() && self.rate > 0.0).then_some(RateSuggestion {
            rate: self.rate,
            source: self.source,
            source_url: self.source_url,
            fetched_at: self.fetched_at,
            age_seconds: self.age_seconds,
            stale: self.stale,
        })
    }
}

#[derive(Debug, Deserialize)]
pub struct AttachmentDto {
    pub id: i64,
    pub invoice_id: i64,
    pub file_name: String,
    #[serde(default)]
    pub content_type: String,
    #[serde(default)]
    pub size_bytes: i64,
    #[serde(default)]
    pub created_at: String,
}

impl From<AttachmentDto> for Attachment {
    fn from(dto: AttachmentDto) -> Self {
        Attachment {
            id: dto.id,
            invoice_id: dto.invoice_id,
            file_name: dto.file_name,
            content_type: dto.content_type,
            size_bytes: dto.size_bytes,
            created_at: dto.created_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Export {
        serde_json::from_str::<ExportDto>(json).unwrap().into()
    }

    #[test]
    fn export_json_maps_every_field() {
        let finished = parse(
            r#"{"id":7,"status":"finished","file_name":"facturador-20261121T153000.zip","invoice_count":2,"size_bytes":12345,"created_at":"2026-11-21T19:30:00Z","finished_at":"2026-11-21T19:30:04Z","expires_at":"2026-11-23T19:30:04Z","error_code":null,"extra":true}"#,
        );
        assert_eq!(
            finished,
            Export {
                id: 7,
                direction: InvoiceDirection::Issued,
                status: ExportStatus::Finished,
                file_name: "facturador-20261121T153000.zip".into(),
                invoice_count: 2,
                size_bytes: Some(12345),
                created_at: "2026-11-21T19:30:00Z".into(),
                finished_at: Some("2026-11-21T19:30:04Z".into()),
                expires_at: Some("2026-11-23T19:30:04Z".into()),
                error_code: None,
            }
        );
        let failed = parse(r#"{"id":8,"status":"failed","error_code":"export.archive_too_large"}"#);
        assert_eq!(failed.status, ExportStatus::Failed);
        assert_eq!(
            failed.error_code.as_deref(),
            Some("export.archive_too_large")
        );
    }

    #[test]
    fn export_json_tolerates_missing_null_and_unknown_values() {
        let sparse = parse(r#"{"id":9,"status":null,"file_name":null,"size_bytes":null}"#);
        assert_eq!(
            sparse,
            Export {
                id: 9,
                status: ExportStatus::Failed,
                ..Export::default()
            }
        );
        assert_eq!(
            parse(r#"{"id":1,"status":"processing"}"#).status,
            ExportStatus::Processing
        );
        assert_eq!(
            parse(r#"{"id":1,"status":"queued"}"#).status,
            ExportStatus::Failed
        );
        assert!(serde_json::from_str::<ExportDto>(r#"{"status":"finished"}"#).is_err());
    }

    #[test]
    fn expired_export_keeps_its_expiry_and_expiry_tolerates_null_or_missing() {
        let expired = parse(
            r#"{"id":10,"status":"expired","finished_at":"2026-11-19T10:00:00Z","expires_at":"2026-11-21T10:00:00Z"}"#,
        );
        assert_eq!(expired.status, ExportStatus::Expired);
        assert_eq!(expired.expires_at.as_deref(), Some("2026-11-21T10:00:00Z"));
        assert_eq!(
            parse(r#"{"id":11,"status":"processing","expires_at":null}"#).expires_at,
            None
        );
        assert_eq!(parse(r#"{"id":12,"status":"failed"}"#).expires_at, None);
    }

    #[test]
    fn export_request_sends_the_ids_and_the_local_timestamp() {
        let body = serde_json::to_value(ExportRequest {
            invoice_ids: &[3, 1],
            direction: None,
            local_timestamp: "2026-11-21T15:30:00",
        })
        .unwrap();
        assert_eq!(
            body,
            serde_json::json!({"invoice_ids": [3, 1], "local_timestamp": "2026-11-21T15:30:00"})
        );
    }

    #[test]
    fn received_export_request_carries_its_direction() {
        let body = serde_json::to_value(ExportRequest {
            invoice_ids: &[3],
            direction: InvoiceDirection::Received.wire_unless_default(),
            local_timestamp: "2026-11-21T15:30:00",
        })
        .unwrap();
        assert_eq!(body["direction"], "received");
    }

    #[test]
    fn fiscal_is_read_and_missing_means_fiscal() {
        let old: InvoiceDto = serde_json::from_str(&invoice_json("")).unwrap();
        assert!(Invoice::from(old).fiscal);
        let non_fiscal: InvoiceDto =
            serde_json::from_str(&invoice_json(r#""fiscal":false,"#)).unwrap();
        assert!(!Invoice::from(non_fiscal).fiscal);
    }

    #[test]
    fn issued_input_omits_the_number_and_sends_the_fiscal_choice() {
        let mut issued = Invoice::new();
        issued.invoice_number = "000043".into();
        issued.fiscal = false;
        let body = serde_json::to_value(InvoiceInput::from(&issued)).unwrap();
        assert!(body.get("invoice_number").is_none(), "{body}");
        assert_eq!(body["fiscal"], false);
    }

    #[test]
    fn received_input_sends_the_supplier_reference_and_never_a_number() {
        let mut received = Invoice::new();
        received.direction = InvoiceDirection::Received;
        received.invoice_number = "000012".into();
        received.supplier_reference = " F-7781 ".into();
        let body = serde_json::to_value(InvoiceInput::from(&received)).unwrap();
        assert_eq!(body["supplier_reference"], "F-7781");
        assert!(body.get("invoice_number").is_none(), "{body}");
        assert_eq!(body["fiscal"], true);
    }

    #[test]
    fn issued_input_never_sends_a_supplier_reference() {
        let mut issued = Invoice::new();
        issued.supplier_reference = "ignored".into();
        let body = serde_json::to_value(InvoiceInput::from(&issued)).unwrap();
        assert!(body.get("supplier_reference").is_none(), "{body}");
    }

    #[test]
    fn supplier_reference_and_payment_are_read_and_default_to_none() {
        let old = Invoice::from(serde_json::from_str::<InvoiceDto>(&invoice_json("")).unwrap());
        assert_eq!(old.supplier_reference, "");
        assert_eq!(old.payment, None);
        let nulls = Invoice::from(
            serde_json::from_str::<InvoiceDto>(&invoice_json(
                r#""supplier_reference":null,"payment":null,"#,
            ))
            .unwrap(),
        );
        assert_eq!(
            (nulls.supplier_reference.as_str(), nulls.payment),
            ("", None)
        );
        let full = Invoice::from(
            serde_json::from_str::<InvoiceDto>(&invoice_json(
                r#""supplier_reference":"F-7781","payment":{"date":"2026-11-20","reference":"001234"},"#,
            ))
            .unwrap(),
        );
        assert_eq!(full.supplier_reference, "F-7781");
        assert_eq!(
            full.payment,
            Some(InvoicePayment {
                date: "2026-11-20".into(),
                reference: Some("001234".into())
            })
        );
        let bare = Invoice::from(
            serde_json::from_str::<InvoiceDto>(&invoice_json(
                r#""payment":{"date":"2026-11-20","reference":null},"#,
            ))
            .unwrap(),
        );
        assert_eq!(bare.payment.unwrap().reference, None);
    }

    #[test]
    fn export_direction_is_read_and_defaults_to_issued() {
        assert_eq!(
            parse(r#"{"id":1,"direction":"received"}"#).direction,
            InvoiceDirection::Received
        );
        assert_eq!(parse(r#"{"id":1}"#).direction, InvoiceDirection::Issued);
        assert_eq!(
            parse(r#"{"id":1,"direction":null}"#).direction,
            InvoiceDirection::Issued
        );
    }

    fn invoice_json(direction: &str) -> String {
        format!(
            r#"{{"id":1,"invoice_number":"A-1","date":"2026-11-20","client_id":4,{direction}"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD"}}"#
        )
    }

    #[test]
    fn invoice_direction_is_read_and_missing_means_issued() {
        let received: InvoiceDto =
            serde_json::from_str(&invoice_json(r#""direction":"received","#)).unwrap();
        assert_eq!(
            Invoice::from(received).direction,
            InvoiceDirection::Received
        );
        let old: InvoiceDto = serde_json::from_str(&invoice_json("")).unwrap();
        assert_eq!(Invoice::from(old).direction, InvoiceDirection::Issued);
    }

    #[test]
    fn invoice_input_sends_direction_only_for_received() {
        let received = Invoice {
            direction: InvoiceDirection::Received,
            ..Invoice::new()
        };
        let body = serde_json::to_value(InvoiceInput::from(&received)).unwrap();
        assert_eq!(body["direction"], "received");
        let issued = serde_json::to_value(InvoiceInput::from(&Invoice::new())).unwrap();
        assert!(issued.get("direction").is_none());
    }

    #[test]
    fn invoice_amounts_in_and_base_prices_are_read_and_missing_means_invoice() {
        let base: InvoiceDto = serde_json::from_str(
            r#"{"id":1,"invoice_number":"A-1","date":"2026-11-20","client_id":4,"currency_code":"VES","exchange_rate":40,"rate_currency_code":"USD","amounts_in":"base","items":[{"description":"x","quantity":1,"unit_price":400,"base_unit_price":10}]}"#,
        )
        .unwrap();
        let base = Invoice::from(base);
        assert_eq!(base.amounts_in, AmountsIn::Base);
        assert_eq!(base.items[0].base_unit_price, Some(10.0));
        let old: InvoiceDto = serde_json::from_str(
            r#"{"id":1,"invoice_number":"A-1","date":"2026-11-20","client_id":4,"currency_code":"USD","exchange_rate":1.0,"rate_currency_code":"USD","items":[{"description":"x","quantity":1,"unit_price":5}]}"#,
        )
        .unwrap();
        let old = Invoice::from(old);
        assert_eq!(old.amounts_in, AmountsIn::Invoice);
        assert_eq!(old.items[0].base_unit_price, None);
    }

    #[test]
    fn invoice_input_sends_amounts_in_and_base_prices_only_in_base_mode() {
        let item = |base| InvoiceItem {
            description: "x".into(),
            unit_price: 400.0,
            base_unit_price: base,
            ..InvoiceItem::new()
        };
        let base = Invoice {
            amounts_in: AmountsIn::Base,
            currency_code: "VES".into(),
            exchange_rate: 40.0,
            rate_currency_code: "USD".into(),
            items: vec![item(Some(10.0))],
            ..Invoice::new()
        };
        let body = serde_json::to_value(InvoiceInput::from(&base)).unwrap();
        assert_eq!(body["amounts_in"], "base");
        assert_eq!(body["items"][0]["base_unit_price"], 10.0);
        assert_eq!(body["items"][0]["unit_price"], 400.0);
        let plain = Invoice {
            items: vec![item(Some(10.0))],
            ..Invoice::new()
        };
        let body = serde_json::to_value(InvoiceInput::from(&plain)).unwrap();
        assert_eq!(body["amounts_in"], "invoice");
        assert!(body["items"][0].get("base_unit_price").is_none());
        assert!(body.get("attach_pdf").is_none());
    }
}
