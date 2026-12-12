use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::application::auth::{MfaChallenge, Session};
use crate::application::invoices::{InvoicePage, InvoiceSummary};
use crate::application::mfa::{MfaSetup, RecoveryNotice};
use crate::application::passkeys::{PasskeyLoginOffer, PasskeyRegistrationOffer};
use crate::application::ports::InvoiceView;
use crate::application::smtp::MailSenderInput;
use crate::application::system_mail::SystemMailInput;
use crate::domain::access::{AccountAccess, Grant};
use crate::domain::amounts_in::AmountsIn;
use crate::domain::attachment::Attachment;
use crate::domain::backup::{
    Backup, BackupScheduleInput, BackupSettings, format_time, weekday_name,
};
use crate::domain::client::{Client, ClientInput};
use crate::domain::exchange_rate::{CurrencyPair, RateError, RateQuote};
use crate::domain::export::{Export, ExportKind};
use crate::domain::invoice::{
    DATE_FORMAT, DisplayTotals, EmailMode, InvoiceDirection, InvoiceFilterInput, InvoiceInput,
    InvoiceItemInput, InvoiceTaxInput, InvoiceWithholdingInput,
};
use crate::domain::invoice_page::{DirectionSummary, InvoicePageInput, InvoiceSort, MAX_PAGE_IDS};
use crate::domain::mail_template::{MailTemplate, MailTemplateInput};
use crate::domain::passkey::Passkey;
use crate::domain::settings::{Settings, SettingsInput};
use crate::domain::smtp::{AccountSmtp, AccountSmtpInput, MailSender, SmtpAuthMethod};
use crate::domain::system_mail::StoredSystemMail;
use crate::domain::tax::{Tax, TaxInput};
use crate::domain::tax_unit::{TaxUnit, TaxUnitInput};
use crate::domain::user::{User, UserInput, UserSummary};
use crate::domain::withholding::{SubtrahendKind, Withholding, WithholdingBase, WithholdingInput};

pub const HEALTH_OK: &str = "ok";

pub fn timestamp(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[derive(Serialize)]
pub struct HealthDto {
    pub status: &'static str,
}

#[derive(Serialize)]
pub struct ErrorBodyDto {
    pub code: &'static str,
    pub message: String,
    /// The message placeholders (e.g. the offending `field`); omitted when
    /// the error has none.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub params: std::collections::BTreeMap<&'static str, String>,
}

#[derive(Serialize)]
pub struct ErrorEnvelopeDto {
    pub error: ErrorBodyDto,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct UserDto {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub role: &'static str,
    pub admin_granted: bool,
    /// Pure admin or granted administration rights.
    pub can_admin: bool,
    pub disabled: bool,
    pub must_change_password: bool,
    pub created_at: String,
    pub email: Option<String>,
    pub email_verified: bool,
    pub mfa_enabled: bool,
    pub has_passkeys: bool,
}

impl From<User> for UserDto {
    fn from(user: User) -> Self {
        Self {
            id: user.id,
            can_admin: user.can_admin(),
            disabled: user.is_disabled(),
            username: user.username,
            display_name: user.display_name,
            role: user.role.as_str(),
            admin_granted: user.admin_granted,
            must_change_password: user.must_change_password,
            created_at: timestamp(user.created_at),
            email: user.email,
            email_verified: user.email_verified,
            mfa_enabled: user.mfa_enabled,
            has_passkeys: user.has_passkeys,
        }
    }
}

#[derive(Serialize)]
pub struct LoginResponse {
    pub token: String,
    pub expires_at: String,
    pub user: UserDto,
    pub refresh_token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mfa_reset: Option<bool>,
}

impl From<Session> for LoginResponse {
    fn from(session: Session) -> Self {
        Self {
            token: session.token.token,
            expires_at: timestamp(session.token.expires_at),
            user: session.user.into(),
            refresh_token: session.refresh_token,
            mfa_reset: None,
        }
    }
}

#[derive(Serialize)]
pub struct MfaRequiredResponse {
    pub mfa_required: bool,
    pub mfa_token: String,
    pub mfa_expires_at: String,
}

impl From<MfaChallenge> for MfaRequiredResponse {
    fn from(challenge: MfaChallenge) -> Self {
        Self {
            mfa_required: true,
            mfa_token: challenge.token.token,
            mfa_expires_at: timestamp(challenge.token.expires_at),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct MfaLoginRequest {
    pub mfa_token: String,
    pub code: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct MfaEmailRequest {
    pub mfa_token: String,
}

#[derive(Serialize)]
pub struct RecoveryNoticeDto {
    pub email_hint: String,
    pub expires_at: String,
}

impl From<RecoveryNotice> for RecoveryNoticeDto {
    fn from(notice: RecoveryNotice) -> Self {
        Self {
            email_hint: notice.email_hint,
            expires_at: timestamp(notice.expires_at),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct SetEmailRequest {
    pub email: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct CodeRequest {
    pub code: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct DisableMfaRequest {
    pub password: String,
    pub email_code: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct EnableMfaRequest {
    pub password: String,
    pub code: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct StartPasskeyRequest {
    pub password: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct FinishPasskeyRequest {
    pub challenge_id: String,
    pub name: String,
    /// The browser's `PublicKeyCredential`, as WebAuthn JSON.
    pub credential: serde_json::Value,
}

#[derive(Serialize)]
pub struct PasskeyRegistrationDto {
    pub challenge_id: String,
    /// WebAuthn `PublicKeyCredentialCreationOptions` wrapped in `publicKey`.
    pub options: serde_json::Value,
}

impl From<PasskeyRegistrationOffer> for PasskeyRegistrationDto {
    fn from(offer: PasskeyRegistrationOffer) -> Self {
        Self {
            challenge_id: offer.challenge_id.to_string(),
            options: offer.options,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PasskeyLoginFinishRequest {
    pub challenge_id: String,
    /// The browser's `PublicKeyCredential` assertion, as WebAuthn JSON.
    pub credential: serde_json::Value,
}

#[derive(Serialize)]
pub struct PasskeyLoginDto {
    pub challenge_id: String,
    pub options: serde_json::Value,
}

impl From<PasskeyLoginOffer> for PasskeyLoginDto {
    fn from(offer: PasskeyLoginOffer) -> Self {
        Self {
            challenge_id: offer.challenge_id.to_string(),
            options: offer.options,
        }
    }
}

#[derive(Serialize)]
pub struct PasskeyDto {
    pub id: i64,
    pub name: String,
    pub created_at: String,
    pub last_used_at: Option<String>,
}

impl From<Passkey> for PasskeyDto {
    fn from(passkey: Passkey) -> Self {
        Self {
            id: passkey.id,
            name: passkey.name,
            created_at: timestamp(passkey.created_at),
            last_used_at: passkey.last_used_at.map(timestamp),
        }
    }
}

#[derive(Deserialize)]
pub struct PasskeyPath {
    pub id: i64,
}

#[derive(Serialize)]
pub struct MfaSetupDto {
    pub secret: String,
    pub otpauth_url: String,
    pub qr_png_base64: String,
}

impl From<MfaSetup> for MfaSetupDto {
    fn from(setup: MfaSetup) -> Self {
        Self {
            secret: setup.secret,
            otpauth_url: setup.otpauth_url,
            qr_png_base64: setup.qr_png_base64,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct CreateUserRequest {
    pub username: String,
    pub display_name: String,
    pub password: String,
    pub role: String,
}

impl From<CreateUserRequest> for UserInput {
    fn from(request: CreateUserRequest) -> Self {
        Self {
            username: request.username,
            display_name: request.display_name,
            password: request.password,
            role: request.role,
        }
    }
}

#[derive(Deserialize)]
pub struct UserPath {
    pub id: i64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct UserStatusRequest {
    pub disabled: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct UserAdminRequest {
    pub granted: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ResetPasswordRequest {
    pub password: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Serialize)]
pub struct SetupStatusDto {
    pub needs_setup: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct SetupAdminRequest {
    pub token: String,
    pub username: String,
    pub display_name: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct UserSummaryDto {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

impl From<UserSummary> for UserSummaryDto {
    fn from(summary: UserSummary) -> Self {
        Self {
            id: summary.id,
            username: summary.username,
            display_name: summary.display_name,
        }
    }
}

#[derive(Serialize)]
pub struct AccountDto {
    pub owner: UserSummaryDto,
    pub permission: &'static str,
}

impl From<AccountAccess> for AccountDto {
    fn from(access: AccountAccess) -> Self {
        Self {
            owner: access.owner.into(),
            permission: access.permission.as_str(),
        }
    }
}

#[derive(Serialize)]
pub struct GrantDto {
    pub reader: UserSummaryDto,
    pub level: &'static str,
    pub created_at: String,
}

impl From<Grant> for GrantDto {
    fn from(grant: Grant) -> Self {
        Self {
            reader: grant.reader.into(),
            level: grant.level.as_str(),
            created_at: timestamp(grant.created_at),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct GrantRequest {
    pub username: String,
    /// `read` (default) or `full`.
    pub level: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct GrantLevelRequest {
    pub level: String,
}

#[derive(Deserialize)]
pub struct AccountReaderPath {
    pub account_id: i64,
    pub reader_id: i64,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SettingsDto {
    pub currency_code: String,
    pub currency_symbol: String,
    pub theme: String,
    pub locale: String,
    pub issuer_name: String,
    pub issuer_document: String,
    pub issuer_address: String,
    pub issuer_phone: String,
    pub issuer_email: String,
}

impl From<Settings> for SettingsDto {
    fn from(settings: Settings) -> Self {
        Self {
            currency_code: settings.currency_code,
            currency_symbol: settings.currency_symbol,
            theme: settings.theme.as_str().to_string(),
            locale: settings.locale.as_str().to_string(),
            issuer_name: settings.issuer_name,
            issuer_document: settings.issuer_document,
            issuer_address: settings.issuer_address,
            issuer_phone: settings.issuer_phone,
            issuer_email: settings.issuer_email,
        }
    }
}

impl From<SettingsDto> for SettingsInput {
    fn from(dto: SettingsDto) -> Self {
        Self {
            currency_code: dto.currency_code,
            currency_symbol: dto.currency_symbol,
            theme: dto.theme,
            locale: dto.locale,
            issuer_name: dto.issuer_name,
            issuer_document: dto.issuer_document,
            issuer_address: dto.issuer_address,
            issuer_phone: dto.issuer_phone,
            issuer_email: dto.issuer_email,
        }
    }
}

#[derive(Serialize)]
pub struct ClientDto {
    pub id: i64,
    pub name: String,
    pub document_type: String,
    pub document_number: String,
    pub email: String,
    pub billing_email: String,
    pub phone: String,
    pub address: String,
    pub city: String,
    pub invoice_count: i64,
}

impl From<Client> for ClientDto {
    fn from(client: Client) -> Self {
        Self {
            id: client.id,
            name: client.name,
            document_type: client.document_type,
            document_number: client.document_number,
            email: client.email,
            billing_email: client.billing_email,
            phone: client.phone,
            address: client.address,
            city: client.city,
            invoice_count: client.invoice_count,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ClientRequest {
    pub name: String,
    pub document_type: String,
    pub document_number: String,
    pub email: String,
    pub billing_email: String,
    pub phone: String,
    pub address: String,
    pub city: String,
}

impl From<ClientRequest> for ClientInput {
    fn from(request: ClientRequest) -> Self {
        Self {
            name: request.name,
            document_type: request.document_type,
            document_number: request.document_number,
            email: request.email,
            billing_email: request.billing_email,
            phone: request.phone,
            address: request.address,
            city: request.city,
        }
    }
}

/// A U.T. value. `valid_from` is `YYYY-MM-DD`.
#[derive(Serialize)]
pub struct TaxUnitDto {
    pub id: i64,
    pub valid_from: NaiveDate,
    pub value: f64,
    pub gazette_ref: Option<String>,
    pub source: Option<String>,
    pub created_at: String,
}

impl From<TaxUnit> for TaxUnitDto {
    fn from(unit: TaxUnit) -> Self {
        Self {
            id: unit.id,
            valid_from: unit.valid_from,
            value: unit.value,
            gazette_ref: unit.gazette_ref,
            source: unit.source,
            created_at: timestamp(unit.created_at),
        }
    }
}

#[derive(Deserialize)]
pub struct TaxUnitRequest {
    pub valid_from: NaiveDate,
    pub value: f64,
    #[serde(default)]
    pub gazette_ref: Option<String>,
}

impl From<TaxUnitRequest> for TaxUnitInput {
    fn from(request: TaxUnitRequest) -> Self {
        Self {
            valid_from: request.valid_from,
            value: request.value,
            gazette_ref: request.gazette_ref,
        }
    }
}

#[derive(Deserialize)]
pub struct TaxUnitPath {
    pub id: i64,
}

/// `date` is parsed by the handler so a malformed one is `tax_unit.date_invalid`.
#[derive(Deserialize)]
pub struct TaxUnitDatePath {
    pub date: String,
}

#[derive(Serialize)]
pub struct TaxDto {
    pub id: i64,
    pub name: String,
    pub rate: f64,
    pub is_default: bool,
    pub active: bool,
    /// How many invoices use this tax (voided ones included, as a client's
    /// `invoice_count` counts them).
    pub invoice_count: i64,
}

impl From<Tax> for TaxDto {
    fn from(tax: Tax) -> Self {
        Self {
            id: tax.id,
            name: tax.name,
            rate: tax.rate,
            is_default: tax.is_default,
            active: tax.active,
            invoice_count: tax.invoice_count,
        }
    }
}

const fn active_by_default() -> bool {
    true
}

#[derive(Deserialize)]
pub struct TaxRequest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub rate: f64,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default = "active_by_default")]
    pub active: bool,
}

impl From<TaxRequest> for TaxInput {
    fn from(request: TaxRequest) -> Self {
        Self {
            name: request.name,
            rate: request.rate,
            is_default: request.is_default,
            active: request.active,
        }
    }
}

#[derive(Serialize)]
pub struct WithholdingDto {
    pub id: i64,
    pub name: String,
    pub rate: f64,
    pub base: WithholdingBase,
    pub base_tax_id: Option<i64>,
    pub subtrahend: Option<f64>,
    pub subtrahend_currency_code: Option<String>,
    pub subtrahend_currency_symbol: Option<String>,
    pub subtrahend_kind: SubtrahendKind,
    pub subtrahend_factor: Option<f64>,
    pub is_default: bool,
    pub active: bool,
    /// How many invoices use this withholding (voided ones included).
    pub invoice_count: i64,
}

impl From<Withholding> for WithholdingDto {
    fn from(withholding: Withholding) -> Self {
        Self {
            id: withholding.id,
            name: withholding.name,
            rate: withholding.rate,
            base: withholding.base,
            base_tax_id: withholding.base_tax_id,
            subtrahend: withholding.subtrahend,
            subtrahend_currency_code: withholding.subtrahend_currency_code,
            subtrahend_currency_symbol: withholding.subtrahend_currency_symbol,
            subtrahend_kind: withholding.subtrahend_kind,
            subtrahend_factor: withholding.subtrahend_factor,
            is_default: withholding.is_default,
            active: withholding.active,
            invoice_count: withholding.invoice_count,
        }
    }
}

#[derive(Deserialize)]
pub struct WithholdingRequest {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub rate: f64,
    #[serde(default)]
    pub base: WithholdingBase,
    #[serde(default)]
    pub base_tax_id: Option<i64>,
    #[serde(default)]
    pub subtrahend: Option<f64>,
    #[serde(default)]
    pub subtrahend_currency_code: Option<String>,
    #[serde(default)]
    pub subtrahend_currency_symbol: Option<String>,
    /// `none`, `fixed` or `tax_unit_factor`; inferred from `subtrahend` when
    /// missing.
    #[serde(default)]
    pub subtrahend_kind: Option<SubtrahendKind>,
    #[serde(default)]
    pub subtrahend_factor: Option<f64>,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default = "active_by_default")]
    pub active: bool,
}

impl From<WithholdingRequest> for WithholdingInput {
    fn from(request: WithholdingRequest) -> Self {
        Self {
            name: request.name,
            rate: request.rate,
            base: request.base,
            base_tax_id: request.base_tax_id,
            subtrahend: request.subtrahend,
            subtrahend_currency_code: request.subtrahend_currency_code,
            subtrahend_currency_symbol: request.subtrahend_currency_symbol,
            subtrahend_kind: request.subtrahend_kind,
            subtrahend_factor: request.subtrahend_factor,
            is_default: request.is_default,
            active: request.active,
        }
    }
}

#[derive(Serialize)]
pub struct InvoiceItemDto {
    pub id: Option<i64>,
    pub description: String,
    pub quantity: f64,
    pub unit_price: f64,
    pub base_unit_price: Option<f64>,
    pub subtotal: f64,
}

#[derive(Serialize)]
pub struct InvoiceTaxDto {
    pub id: Option<i64>,
    pub tax_id: Option<i64>,
    pub key: String,
    pub name: String,
    pub rate: f64,
    pub amount: f64,
}

#[derive(Serialize)]
pub struct InvoiceWithholdingDto {
    pub id: Option<i64>,
    pub withholding_id: Option<i64>,
    pub name: String,
    pub rate: f64,
    pub base: WithholdingBase,
    pub base_tax_key: Option<String>,
    pub subtrahend: Option<f64>,
    pub subtrahend_currency_code: Option<String>,
    pub subtrahend_currency_symbol: Option<String>,
    pub subtrahend_converted: Option<f64>,
    pub subtrahend_kind: SubtrahendKind,
    pub subtrahend_factor: Option<f64>,
    pub tax_unit_value: Option<f64>,
    pub amount: f64,
}

/// The bank movement that settled an invoice (the latest linked one).
#[derive(Serialize)]
pub struct InvoicePaymentDto {
    /// `YYYY-MM-DD`.
    pub date: String,
    pub reference: Option<String>,
}

#[derive(Serialize)]
pub struct InvoiceDto {
    pub id: i64,
    pub direction: InvoiceDirection,
    /// Assigned by the server (read-only).
    pub invoice_number: String,
    /// The supplier's own invoice number; payment notes only, else null.
    pub supplier_reference: Option<String>,
    /// `false` for a non-fiscal collection note.
    pub fiscal: bool,
    pub date: String,
    pub client_id: i64,
    pub client_name: String,
    pub client_document_type: String,
    pub client_document_number: String,
    pub notes: String,
    pub currency_code: String,
    pub currency_symbol: String,
    pub exchange_rate: f64,
    /// `bcv`, `frankfurter` or `binance_p2p` when the rate was suggested;
    /// `null` when it was entered by hand.
    pub exchange_rate_source: Option<String>,
    pub amounts_in: AmountsIn,
    /// Whether the note PDF goes in its email besides the attachments marked to be emailed.
    pub attach_pdf: bool,
    /// The rounding rule every amount of this note is computed with: 1 for
    /// notes created before the corrected rounding, 2 for notes created or
    /// edited since. Set by the server; a value sent in a request is ignored.
    pub amounts_version: i16,
    pub rate_currency_code: String,
    pub rate_currency_symbol: String,
    pub items: Vec<InvoiceItemDto>,
    pub taxes: Vec<InvoiceTaxDto>,
    pub withholdings: Vec<InvoiceWithholdingDto>,
    pub subtotal: f64,
    pub taxes_total: f64,
    pub total: f64,
    pub total_in_rate_currency: f64,
    pub withholdings_total: f64,
    pub amount_due: f64,
    pub amount_due_in_rate_currency: f64,
    pub attachment_count: i64,
    /// Latest linked bank movement; null when the invoice has no link.
    pub payment: Option<InvoicePaymentDto>,
    /// `PENDIENTE`, `PAGADA` or `ANULADA`.
    pub status: &'static str,
    pub emailed_at: Option<String>,
    /// True when a previous attempt may have been delivered without being
    /// recorded: sending again needs `confirm_resend`.
    pub email_unconfirmed: bool,
    pub emailed_to: Option<String>,
    /// `manual` or `automatic`; empty until the invoice is emailed.
    pub email_mode: Option<&'static str>,
    /// Last failed attempt; cleared once an email goes out.
    pub email_error: Option<String>,
    /// The recurring template that generated the invoice ("Automática").
    pub recurring_invoice_id: Option<i64>,
    /// CC its next email goes with: the generating template's (empty for a
    /// hand-made invoice or a deleted template). Read-only.
    pub email_cc: Vec<String>,
    /// BCC its next email goes with, as `email_cc`.
    pub email_bcc: Vec<String>,
    /// The sender its next email defaults to: the generating template's
    /// sender; null means the account's default. Read-only.
    pub email_sender_id: Option<i64>,
    /// Name of the sender that emailed it; null when not sent, sent by the
    /// server's own SMTP, or the sender was deleted.
    pub emailed_via: Option<String>,
    /// The mail template its next email defaults to: the generating
    /// template's; null means the account's default. Read-only.
    pub email_template_id: Option<i64>,
    /// Name of the template it was emailed with; null when not sent, sent
    /// with the generic text, or the template was deleted.
    pub emailed_template: Option<String>,
}

/// Optional body of `POST .../invoices/{id}/email`.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct InvoiceEmailRequest {
    /// The mail sender to use; omitted: the template's, else the default.
    pub sender_id: Option<i64>,
    /// The mail template to use; omitted: the generating recurring
    /// template's, else the account's default, else the generic text.
    pub mail_template_id: Option<i64>,
    /// Sends an invoice whose previous attempt is unconfirmed (it may have
    /// reached the client); ignored for any other invoice.
    pub confirm_resend: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct InvoiceStatusRequest {
    pub status: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct InvoiceExportRequest {
    pub invoice_ids: Vec<i64>,
    /// Direction of every invoice in the selection; defaults to `issued`.
    pub direction: InvoiceDirection,
    /// Client wall clock, `YYYY-MM-DDTHH:MM:SS`; names the output.
    pub local_timestamp: Option<String>,
    /// Omitted requests keep the legacy ZIP output.
    pub kind: Option<String>,
    /// Download name for non-ZIP output.
    pub file_name: Option<String>,
}

#[derive(Serialize)]
pub struct ExportDto {
    pub id: i64,
    pub kind: &'static str,
    pub direction: Option<InvoiceDirection>,
    /// `processing`, `finished` or `failed`.
    pub status: &'static str,
    pub file_name: String,
    pub invoice_count: usize,
    pub record_count: i64,
    pub size_bytes: Option<i64>,
    pub created_at: String,
    pub finished_at: Option<String>,
    /// End of the download window (`finished` and `expired` only).
    pub expires_at: Option<String>,
    pub error_code: Option<String>,
}

impl From<Export> for ExportDto {
    fn from(export: Export) -> Self {
        let expires_at = export.expires_at().map(timestamp);
        let invoice_count = export.invoice_ids.len();
        let record_count = export.record_count();
        let kind = export.kind;
        Self {
            id: export.id,
            kind: kind.as_str(),
            direction: (kind != ExportKind::MovementCsv).then_some(export.direction),
            status: export.status().as_str(),
            file_name: export.file_name,
            invoice_count,
            record_count,
            size_bytes: export.size_bytes,
            created_at: timestamp(export.created_at),
            finished_at: export.finished_at.map(timestamp),
            expires_at,
            error_code: export.error_code,
        }
    }
}

impl From<InvoiceView> for InvoiceDto {
    fn from(view: InvoiceView) -> Self {
        let totals = view.invoice.totals();
        let invoice = view.invoice;
        let amounts_version = invoice.amounts_version;
        let withholding_figures: Vec<(f64, Option<f64>)> = invoice
            .withholdings
            .iter()
            .map(|withholding| {
                (
                    invoice.withholding_amount(withholding, &totals),
                    invoice.subtrahend_converted(withholding),
                )
            })
            .collect();
        Self {
            id: invoice.id,
            direction: invoice.direction,
            invoice_number: invoice.invoice_number,
            supplier_reference: invoice.supplier_reference,
            fiscal: invoice.fiscal,
            date: invoice.date.format(DATE_FORMAT).to_string(),
            client_id: invoice.client_id,
            client_name: view.client_name,
            client_document_type: view.client_document_type,
            client_document_number: view.client_document_number,
            notes: invoice.notes,
            currency_code: invoice.currency_code,
            currency_symbol: invoice.currency_symbol,
            exchange_rate: invoice.exchange_rate,
            exchange_rate_source: invoice.exchange_rate_source,
            amounts_in: invoice.amounts_in,
            attach_pdf: invoice.attach_pdf,
            amounts_version: amounts_version.number(),
            rate_currency_code: invoice.rate_currency_code,
            rate_currency_symbol: invoice.rate_currency_symbol,
            items: invoice
                .items
                .into_iter()
                .map(|item| InvoiceItemDto {
                    id: item.id,
                    subtotal: item.subtotal(amounts_version),
                    description: item.description,
                    quantity: item.quantity,
                    unit_price: item.unit_price,
                    base_unit_price: item.base_unit_price,
                })
                .collect(),
            taxes: invoice
                .taxes
                .into_iter()
                .map(|tax| InvoiceTaxDto {
                    id: tax.id,
                    amount: tax.amount(totals.subtotal, amounts_version),
                    tax_id: tax.tax_id,
                    key: tax.key,
                    name: tax.name,
                    rate: tax.rate,
                })
                .collect(),
            withholdings: invoice
                .withholdings
                .into_iter()
                .zip(withholding_figures)
                .map(
                    |(withholding, (amount, subtrahend_converted))| InvoiceWithholdingDto {
                        id: withholding.id,
                        amount,
                        subtrahend_converted,
                        subtrahend: withholding.subtrahend,
                        subtrahend_currency_code: withholding.subtrahend_currency_code,
                        subtrahend_currency_symbol: withholding.subtrahend_currency_symbol,
                        subtrahend_kind: withholding.subtrahend_kind,
                        subtrahend_factor: withholding.subtrahend_factor,
                        tax_unit_value: withholding.tax_unit_value,
                        withholding_id: withholding.withholding_id,
                        name: withholding.name,
                        rate: withholding.rate,
                        base: withholding.base,
                        base_tax_key: withholding.base_tax_key,
                    },
                )
                .collect(),
            subtotal: totals.subtotal,
            taxes_total: totals.taxes_total,
            total: totals.total,
            total_in_rate_currency: totals.total_in_rate_currency,
            withholdings_total: totals.withholdings_total,
            amount_due: totals.amount_due,
            amount_due_in_rate_currency: totals.amount_due_in_rate_currency,
            attachment_count: view.attachment_count,
            payment: view.payment.map(|payment| InvoicePaymentDto {
                date: payment.date.format(DATE_FORMAT).to_string(),
                reference: payment.reference,
            }),
            status: invoice.status.as_str(),
            emailed_at: view.email.emailed_at.map(timestamp),
            email_unconfirmed: view.email.is_unconfirmed(Utc::now()),
            emailed_to: view.email.emailed_to,
            email_mode: view.email.mode.map(EmailMode::as_str),
            email_error: view.email.error,
            recurring_invoice_id: view.recurring_invoice_id,
            email_cc: view.email_cc,
            email_bcc: view.email_bcc,
            email_sender_id: view.email_sender_id,
            emailed_via: view.emailed_via,
            email_template_id: view.email_template_id,
            emailed_template: view.emailed_template,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct InvoiceItemRequest {
    pub description: String,
    pub quantity: f64,
    pub unit_price: f64,
    /// Required when the note's `amounts_in` is `base`.
    pub base_unit_price: Option<f64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct InvoiceTaxRequest {
    pub tax_id: Option<i64>,
    pub key: Option<String>,
    pub name: String,
    pub rate: f64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct InvoiceWithholdingRequest {
    pub withholding_id: Option<i64>,
    pub name: String,
    pub rate: f64,
    pub base: WithholdingBase,
    pub base_tax_key: Option<String>,
    pub subtrahend: Option<f64>,
    pub subtrahend_currency_code: Option<String>,
    pub subtrahend_currency_symbol: Option<String>,
    pub subtrahend_kind: Option<SubtrahendKind>,
    pub subtrahend_factor: Option<f64>,
    // `tax_unit_value` is not read from clients: the server resolves the
    // U.T. on the issue date.
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct InvoiceRequest {
    /// `issued` (default) or `received`; ignored on update.
    pub direction: InvoiceDirection,
    /// Ignored: the server assigns every note's number.
    pub invoice_number: String,
    /// The supplier's invoice number: required for payment notes (`received`),
    /// ignored for collection notes.
    pub supplier_reference: String,
    /// Collection notes only, on create (default `true`); ignored otherwise.
    pub fiscal: Option<bool>,
    /// `invoice` (default) or `base`: the currency the item prices are fixed in.
    pub amounts_in: AmountsIn,
    /// Includes the PDF in the note's email (default `true` on create; when
    /// missing on update the stored value is kept).
    pub attach_pdf: Option<bool>,
    pub date: String,
    pub client_id: i64,
    pub notes: String,
    pub currency_code: String,
    pub currency_symbol: String,
    pub exchange_rate: f64,
    /// Optional source code of the suggested quote (`bcv`, `frankfurter`,
    /// `binance_p2p`); an unknown value is rejected.
    pub exchange_rate_source: Option<String>,
    pub rate_currency_code: String,
    pub rate_currency_symbol: String,
    pub items: Vec<InvoiceItemRequest>,
    pub taxes: Vec<InvoiceTaxRequest>,
    pub withholdings: Vec<InvoiceWithholdingRequest>,
}

impl From<InvoiceRequest> for InvoiceInput {
    fn from(request: InvoiceRequest) -> Self {
        Self {
            direction: request.direction,
            invoice_number: request.invoice_number,
            supplier_reference: request.supplier_reference,
            fiscal: request.fiscal,
            amounts_in: request.amounts_in,
            attach_pdf: request.attach_pdf,
            date: request.date,
            client_id: request.client_id,
            notes: request.notes,
            currency_code: request.currency_code,
            currency_symbol: request.currency_symbol,
            exchange_rate: request.exchange_rate,
            exchange_rate_source: request.exchange_rate_source,
            rate_currency_code: request.rate_currency_code,
            rate_currency_symbol: request.rate_currency_symbol,
            items: request
                .items
                .into_iter()
                .map(|item| InvoiceItemInput {
                    description: item.description,
                    quantity: item.quantity,
                    unit_price: item.unit_price,
                    base_unit_price: item.base_unit_price,
                })
                .collect(),
            taxes: request
                .taxes
                .into_iter()
                .map(|tax| InvoiceTaxInput {
                    tax_id: tax.tax_id,
                    key: tax.key,
                    name: tax.name,
                    rate: tax.rate,
                })
                .collect(),
            withholdings: request
                .withholdings
                .into_iter()
                .map(|withholding| InvoiceWithholdingInput {
                    withholding_id: withholding.withholding_id,
                    name: withholding.name,
                    rate: withholding.rate,
                    base: withholding.base,
                    base_tax_key: withholding.base_tax_key,
                    subtrahend: withholding.subtrahend,
                    subtrahend_currency_code: withholding.subtrahend_currency_code,
                    subtrahend_currency_symbol: withholding.subtrahend_currency_symbol,
                    subtrahend_kind: withholding.subtrahend_kind,
                    subtrahend_factor: withholding.subtrahend_factor,
                    tax_unit_value: None,
                })
                .collect(),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct InvoiceQuery {
    pub direction: InvoiceDirection,
    pub number: String,
    pub client_document: String,
    pub date_from: String,
    pub date_to: String,
}

impl From<InvoiceQuery> for InvoiceFilterInput {
    fn from(query: InvoiceQuery) -> Self {
        Self {
            direction: query.direction,
            number: query.number,
            client_document: query.client_document,
            date_from: query.date_from,
            date_to: query.date_to,
        }
    }
}

/// Query of `GET .../invoices/page`: the filters of the full list plus the
/// page, its size and the order.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct InvoicePageQuery {
    pub direction: InvoiceDirection,
    pub number: String,
    pub client_document: String,
    pub date_from: String,
    pub date_to: String,
    /// Starts at 1; default 1.
    pub page: Option<u32>,
    /// Default 25, at most 100 (a larger value is cut to it).
    pub page_size: Option<u32>,
    /// `date_desc` (default), `date_asc`, `number_asc`, `number_desc`,
    /// `client_asc`, `client_desc`, `total_asc` or `total_desc`.
    pub sort: InvoiceSort,
}

impl From<InvoicePageQuery> for InvoicePageInput {
    fn from(query: InvoicePageQuery) -> Self {
        Self {
            filter: InvoiceFilterInput {
                direction: query.direction,
                number: query.number,
                client_document: query.client_document,
                date_from: query.date_from,
                date_to: query.date_to,
            },
            page: query.page,
            page_size: query.page_size,
            sort: query.sort,
        }
    }
}

#[derive(Serialize)]
pub struct CurrencyAmountDto {
    pub code: String,
    pub symbol: String,
    pub amount: f64,
}

/// A sum in the display currency plus what could not be converted, by
/// currency.
#[derive(Serialize)]
pub struct DisplayTotalsDto {
    /// The currency `converted` is in.
    pub currency_code: String,
    pub converted: f64,
    pub others: Vec<CurrencyAmountDto>,
}

impl DisplayTotalsDto {
    fn new(currency_code: &str, totals: DisplayTotals) -> Self {
        Self {
            currency_code: currency_code.to_string(),
            converted: totals.converted,
            others: totals
                .others
                .into_iter()
                .map(|other| CurrencyAmountDto {
                    code: other.code,
                    symbol: other.symbol,
                    amount: other.amount,
                })
                .collect(),
        }
    }
}

/// Answer of `GET .../invoices/page`.
#[derive(Serialize)]
pub struct InvoicePageDto {
    /// The notes of this page, each as the full list answers it.
    pub invoices: Vec<InvoiceDto>,
    pub page: u32,
    pub page_size: u32,
    /// How many notes the filters match, whatever the page.
    pub count: usize,
    /// Display totals of every matching note (voided ones included).
    pub totals: DisplayTotalsDto,
    /// Ids of every matching note in the requested order, at most
    /// `ids_limit`.
    pub ids: Vec<i64>,
    pub ids_limit: usize,
    /// True when `ids` was cut at `ids_limit`.
    pub ids_truncated: bool,
}

impl From<InvoicePage> for InvoicePageDto {
    fn from(page: InvoicePage) -> Self {
        Self {
            invoices: page.invoices.into_iter().map(InvoiceDto::from).collect(),
            page: page.page,
            page_size: page.page_size,
            count: page.count,
            totals: DisplayTotalsDto::new(&page.display_currency, page.totals),
            ids: page.ids,
            ids_limit: MAX_PAGE_IDS,
            ids_truncated: page.ids_truncated,
        }
    }
}

/// Query of `GET .../invoices/summary`.
#[derive(Deserialize)]
pub struct InvoiceSummaryQuery {
    /// The currency the figures are converted to (the account's, in the web).
    pub display_currency: String,
    /// The caller's date, `YYYY-MM-DD`: the month and the window.
    pub today: String,
}

#[derive(Serialize)]
pub struct MonthTotalDto {
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
    /// Net due of the month's notes that convert to the display currency.
    pub total: f64,
}

#[derive(Serialize)]
pub struct DirectionSummaryDto {
    /// Every note of the direction, voided ones included.
    pub count: usize,
    /// Notes of the month of `today` that are not voided.
    pub month_count: usize,
    pub month: DisplayTotalsDto,
    /// Not voided.
    pub total: DisplayTotalsDto,
    /// Only pending notes.
    pub pending: DisplayTotalsDto,
    /// The last six months, oldest first, the month of `today` last.
    pub monthly: Vec<MonthTotalDto>,
    /// The six latest notes of the direction, newest first.
    pub recent: Vec<InvoiceDto>,
}

/// Answer of `GET .../invoices/summary`.
#[derive(Serialize)]
pub struct InvoiceSummaryDto {
    pub display_currency: String,
    pub today: String,
    /// True when some note that counts could not be converted to the display
    /// currency.
    pub partly_converted: bool,
    /// Receivable minus payable, in the display currency.
    pub net_balance: f64,
    pub issued: DirectionSummaryDto,
    pub received: DirectionSummaryDto,
    /// The six latest notes of both directions, newest first.
    pub recent: Vec<InvoiceDto>,
}

impl From<InvoiceSummary> for InvoiceSummaryDto {
    fn from(answer: InvoiceSummary) -> Self {
        let InvoiceSummary {
            summary,
            recent,
            issued_recent,
            received_recent,
        } = answer;
        let code = summary.display_currency.clone();
        let direction = |figures: DirectionSummary, recent: Vec<InvoiceView>| DirectionSummaryDto {
            count: figures.count,
            month_count: figures.month_count,
            month: DisplayTotalsDto::new(&code, figures.month),
            total: DisplayTotalsDto::new(&code, figures.total),
            pending: DisplayTotalsDto::new(&code, figures.pending),
            monthly: figures
                .monthly
                .into_iter()
                .map(|month| MonthTotalDto {
                    year: month.year,
                    month: month.month,
                    total: month.total,
                })
                .collect(),
            recent: recent.into_iter().map(InvoiceDto::from).collect(),
        };
        Self {
            today: summary.today.format(DATE_FORMAT).to_string(),
            partly_converted: summary.partly_converted,
            net_balance: summary.net_balance,
            issued: direction(summary.issued, issued_recent),
            received: direction(summary.received, received_recent),
            recent: recent.into_iter().map(InvoiceDto::from).collect(),
            display_currency: summary.display_currency,
        }
    }
}

#[derive(Deserialize)]
pub struct LastRateQuery {
    #[serde(default)]
    pub direction: InvoiceDirection,
    pub currency_code: String,
    pub rate_currency_code: String,
}

#[derive(Deserialize, Default)]
pub struct NextNumberQuery {
    /// Which direction's sequence to preview (`issued` by default).
    #[serde(default)]
    pub direction: InvoiceDirection,
    /// Collection notes only: the sequence to preview; defaults to the
    /// fiscal one. Ignored for payment notes.
    pub fiscal: Option<bool>,
}

#[derive(Serialize)]
pub struct NextNumberDto {
    pub invoice_number: String,
}

#[derive(Serialize)]
pub struct LastRateDto {
    pub exchange_rate: Option<f64>,
}

#[derive(Serialize)]
pub struct AttachmentDto {
    pub id: i64,
    pub invoice_id: i64,
    pub file_name: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub send_by_email: bool,
    pub created_at: String,
}

#[derive(Deserialize)]
pub struct SendByEmailRequest {
    pub send_by_email: bool,
}

impl From<Attachment> for AttachmentDto {
    fn from(attachment: Attachment) -> Self {
        Self {
            id: attachment.id,
            invoice_id: attachment.invoice_id,
            file_name: attachment.file_name,
            content_type: attachment.content_type,
            size_bytes: attachment.size_bytes,
            send_by_email: attachment.send_by_email,
            created_at: timestamp(attachment.created_at),
        }
    }
}

#[derive(Deserialize)]
pub struct AccountPath {
    pub account_id: i64,
}

#[derive(Deserialize)]
pub struct ResourcePath {
    pub account_id: i64,
    pub id: i64,
}

#[derive(Deserialize)]
pub struct BankLinkPath {
    pub account_id: i64,
    pub id: i64,
    pub movement_id: i64,
}

#[derive(Deserialize)]
pub struct AttachmentPath {
    pub account_id: i64,
    pub id: i64,
    pub attachment_id: i64,
}

#[derive(Deserialize)]
pub struct ReaderPath {
    pub reader_id: i64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct RefreshRequest {
    pub refresh_token: Option<String>,
}

#[derive(Deserialize)]
pub struct BackupPath {
    pub id: i64,
}

/// A mail sender. The password is write-only: responses carry `password_set`
/// instead.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MailSenderDto {
    #[serde(skip_deserializing)]
    pub id: i64,
    pub name: String,
    #[serde(skip_deserializing)]
    pub is_default: bool,
    pub host: String,
    pub port: i64,
    pub tls: String,
    pub username: String,
    /// Request only. Empty or absent keeps the stored password.
    #[serde(skip_serializing)]
    pub password: Option<String>,
    pub from_email: String,
    pub from_name: String,
    pub enabled: bool,
    #[serde(skip_deserializing)]
    pub password_set: bool,
    /// `password` or `microsoft`. A POST with `microsoft` creates a not yet
    /// connected Microsoft sender; a PUT never changes it (connecting and
    /// disconnecting a Microsoft mailbox have their own routes).
    pub auth_method: String,
    #[serde(skip_deserializing)]
    pub oauth_email: Option<String>,
    #[serde(skip_deserializing)]
    pub oauth_status: Option<String>,
}

impl From<MailSender> for MailSenderDto {
    fn from(sender: MailSender) -> Self {
        let smtp = sender.smtp;
        Self {
            id: sender.id,
            name: sender.name,
            is_default: sender.is_default,
            host: smtp.host,
            port: i64::from(smtp.port),
            tls: smtp.tls.as_str().to_string(),
            username: smtp.username,
            password: None,
            from_email: smtp.from_email,
            from_name: smtp.from_name,
            enabled: smtp.enabled,
            password_set: smtp.password_set,
            auth_method: smtp.auth_method.as_str().to_string(),
            oauth_email: smtp.oauth_email,
            oauth_status: smtp.oauth_status.map(|status| status.as_str().to_string()),
        }
    }
}

impl From<MailSenderDto> for MailSenderInput {
    fn from(dto: MailSenderDto) -> Self {
        Self {
            microsoft: SmtpAuthMethod::parse(dto.auth_method.trim())
                == Some(SmtpAuthMethod::Microsoft),
            name: dto.name,
            smtp: AccountSmtpInput {
                host: dto.host,
                port: dto.port,
                tls: dto.tls,
                username: dto.username,
                password: dto.password,
                from_email: dto.from_email,
                from_name: dto.from_name,
                enabled: dto.enabled,
            },
        }
    }
}

/// Response of `GET /accounts/{account_id}/mail-senders`.
#[derive(Serialize)]
pub struct MailSendersDto {
    pub senders: Vec<MailSenderDto>,
    /// Whether the server can connect Microsoft mailboxes.
    pub microsoft_available: bool,
}

/// Path of the routes of one sender.
#[derive(Deserialize)]
pub struct SenderPath {
    pub account_id: i64,
    pub sender_id: i64,
}

/// Response of `POST .../mail-senders/{sender_id}/microsoft/connect`.
#[derive(Serialize)]
pub struct MicrosoftConnectDto {
    pub session_id: String,
    pub user_code: String,
    pub verification_uri: String,
    /// RFC 3339.
    pub expires_at: String,
    pub interval: i64,
}

/// Body of `POST .../mail-senders/{sender_id}/microsoft/poll`.
#[derive(Deserialize)]
pub struct MicrosoftPollDto {
    pub session_id: String,
}

/// Response of `POST .../mail-senders/{sender_id}/microsoft/poll`.
#[derive(Serialize)]
pub struct MicrosoftPollResponseDto {
    /// `pending`, `connected`, `expired`, `declined` or `failed`.
    pub status: &'static str,
    pub sender: Option<MailSenderDto>,
    pub message: Option<String>,
}

/// Body of `POST .../mail-senders/{sender_id}/test`.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct SmtpTestDto {
    /// Defaults to the actor's own email.
    pub to: Option<String>,
    /// Blank or omitted: the default test subject.
    pub subject: Option<String>,
    /// Blank or omitted: the default test body.
    pub body: Option<String>,
    /// Optional extra recipients (max 10 each).
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
}

/// Body of `PUT /admin/backups/settings`.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct BackupSettingsRequest {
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
    /// How many scheduled backups to keep (1..=365).
    pub retention: i32,
}

impl From<BackupSettingsRequest> for BackupScheduleInput {
    fn from(request: BackupSettingsRequest) -> Self {
        Self {
            enabled: request.enabled,
            frequency: request.frequency,
            weekday: request.weekday,
            day_of_month: request.day_of_month,
            time: request.time,
            timezone: request.timezone,
            retention: request.retention,
        }
    }
}

#[derive(Serialize)]
pub struct BackupSettingsDto {
    pub enabled: bool,
    pub frequency: &'static str,
    pub weekday: Option<&'static str>,
    pub day_of_month: Option<u32>,
    pub time: String,
    pub timezone: String,
    pub retention: i32,
    /// Next scheduled run; `null` while scheduling is disabled.
    pub next_run_at: Option<String>,
}

impl From<BackupSettings> for BackupSettingsDto {
    fn from(settings: BackupSettings) -> Self {
        let schedule = settings.schedule;
        Self {
            enabled: schedule.enabled,
            frequency: schedule.frequency.name(),
            weekday: schedule.frequency.weekday().map(weekday_name),
            day_of_month: schedule.frequency.day_of_month(),
            time: format_time(schedule.time),
            timezone: schedule.timezone.name().to_string(),
            retention: schedule.retention,
            next_run_at: settings.next_run_at.map(timestamp),
        }
    }
}

#[derive(Serialize)]
pub struct BackupDto {
    pub id: i64,
    /// `manual` or `scheduled`.
    pub kind: &'static str,
    /// `pending`, `running`, `succeeded` or `failed`.
    pub status: &'static str,
    pub file_name: Option<String>,
    pub size_bytes: Option<i64>,
    pub sha256: Option<String>,
    pub error: Option<String>,
    pub created_by: Option<i64>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

impl From<Backup> for BackupDto {
    fn from(backup: Backup) -> Self {
        Self {
            id: backup.id,
            kind: backup.kind.as_str(),
            status: backup.status.as_str(),
            file_name: backup.file_name,
            size_bytes: backup.size_bytes,
            sha256: backup.sha256,
            error: backup.error,
            created_by: backup.created_by,
            created_at: timestamp(backup.created_at),
            started_at: backup.started_at.map(timestamp),
            finished_at: backup.finished_at.map(timestamp),
        }
    }
}

/// Shown with every automatic suggestion (the clients display it verbatim).
pub const RATE_DISCLAIMER: &str = "Suggested, reference-only rate. It may differ from or lag behind the market or the official publication. Verify or adjust it before applying it.";

#[derive(Deserialize)]
pub struct RateSuggestionQuery {
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum RateSuggestionDto {
    Available {
        available: bool,
        from: String,
        to: String,
        rate: f64,
        source: String,
        source_url: String,
        fetched_at: String,
        age_seconds: i64,
        stale: bool,
        is_suggested: bool,
        disclaimer: &'static str,
    },
    Unavailable {
        available: bool,
        from: String,
        to: String,
        reason: &'static str,
        disclaimer: &'static str,
    },
}

impl RateSuggestionDto {
    pub fn available(quote: RateQuote, age_seconds: i64, stale: bool) -> Self {
        Self::Available {
            available: true,
            from: quote.from,
            to: quote.to,
            rate: quote.rate,
            source: quote.source,
            source_url: quote.source_url,
            fetched_at: quote
                .fetched_at
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            age_seconds,
            stale,
            is_suggested: true,
            disclaimer: RATE_DISCLAIMER,
        }
    }

    pub fn unavailable(pair: &CurrencyPair, error: RateError) -> Self {
        Self::Unavailable {
            available: false,
            from: pair.from().to_string(),
            to: pair.to().to_string(),
            reason: error.as_str(),
            disclaimer: RATE_DISCLAIMER,
        }
    }
}

/// An email template, as sent and received.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MailTemplateDto {
    /// Ignored on save.
    pub id: i64,
    pub name: String,
    pub subject: String,
    pub body: String,
    /// Ignored on save: use `PUT .../{id}/default`.
    pub is_default: bool,
}

impl From<MailTemplate> for MailTemplateDto {
    fn from(template: MailTemplate) -> Self {
        Self {
            id: template.id,
            name: template.name,
            subject: template.subject,
            body: template.body,
            is_default: template.is_default,
        }
    }
}

impl From<MailTemplateDto> for MailTemplateInput {
    fn from(dto: MailTemplateDto) -> Self {
        Self {
            name: dto.name,
            subject: dto.subject,
            body: dto.body,
        }
    }
}

/// Response of `GET /accounts/{account_id}/mail-templates`.
#[derive(Serialize)]
pub struct MailTemplatesDto {
    pub templates: Vec<MailTemplateDto>,
}

#[derive(Serialize)]
pub struct MailVariableDto {
    pub name: &'static str,
    pub description: &'static str,
    pub example: &'static str,
}

/// Response of `GET /accounts/{account_id}/mail-templates/variables`.
#[derive(Serialize)]
pub struct MailVariablesDto {
    pub variables: Vec<MailVariableDto>,
}

/// Body of `POST .../mail-templates/preview`.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct MailPreviewRequest {
    pub subject: String,
    pub body: String,
    /// Render with this invoice's data; omitted: with example values.
    pub invoice_id: Option<i64>,
}

#[derive(Serialize)]
pub struct MailPreviewDto {
    pub subject: String,
    pub body: String,
}

/// Body of `PUT /admin/mail/settings` (and `settings` of `POST /admin/mail/test`).
/// The password is write-only: an empty or absent one keeps the stored one,
/// `clear_password: true` removes it.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct SystemMailRequest {
    pub host: String,
    pub port: i64,
    pub tls: String,
    pub username: String,
    pub password: Option<String>,
    pub clear_password: bool,
    pub from_email: String,
    pub from_name: String,
    pub enabled: bool,
}

impl From<SystemMailRequest> for SystemMailInput {
    fn from(dto: SystemMailRequest) -> Self {
        Self {
            clear_password: dto.clear_password,
            smtp: AccountSmtpInput {
                host: dto.host,
                port: dto.port,
                tls: dto.tls,
                username: dto.username,
                password: dto.password,
                from_email: dto.from_email,
                from_name: dto.from_name,
                enabled: dto.enabled,
            },
        }
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;
    use crate::domain::export::{ExportKind, ExportState};
    use crate::domain::invoice::InvoiceDirection;

    #[test]
    fn movement_export_metadata_does_not_count_movements_as_invoices() {
        let export = Export {
            id: 1,
            owner_id: 2,
            requested_by: 3,
            kind: ExportKind::MovementCsv,
            direction: InvoiceDirection::Issued,
            state: ExportState::Finished,
            invoice_ids: Vec::new(),
            movement_ids: vec![10, 11],
            movement_filter: None,
            record_count: 2,
            file_name: "movements.csv".into(),
            stamp: NaiveDate::from_ymd_opt(2026, 12, 5)
                .unwrap()
                .and_hms_opt(4, 0, 0)
                .unwrap(),
            size_bytes: Some(200),
            error_code: None,
            attempts: 1,
            created_at: Utc::now(),
            finished_at: Some(Utc::now()),
        };

        let dto = serde_json::to_value(ExportDto::from(export)).unwrap();
        assert_eq!(dto["kind"], "movement_csv");
        assert_eq!(dto["record_count"], 2);
        assert_eq!(dto["invoice_count"], 0);
        assert!(dto["direction"].is_null());
    }

    #[test]
    fn invoice_export_metadata_retains_invoice_count_and_direction() {
        let export = Export {
            id: 2,
            owner_id: 2,
            requested_by: 3,
            kind: ExportKind::InvoiceZip,
            direction: InvoiceDirection::Issued,
            state: ExportState::Finished,
            invoice_ids: vec![10, 11],
            movement_ids: Vec::new(),
            movement_filter: None,
            record_count: 2,
            file_name: "invoices.zip".into(),
            stamp: NaiveDate::from_ymd_opt(2026, 12, 5)
                .unwrap()
                .and_hms_opt(4, 0, 0)
                .unwrap(),
            size_bytes: Some(200),
            error_code: None,
            attempts: 1,
            created_at: Utc::now(),
            finished_at: Some(Utc::now()),
        };

        let dto = serde_json::to_value(ExportDto::from(export)).unwrap();
        assert_eq!(dto["kind"], "invoice_zip");
        assert_eq!(dto["invoice_count"], 2);
        assert_eq!(dto["record_count"], 2);
        assert_eq!(dto["direction"], "issued");
    }
}

/// The server's outgoing mail settings; never the password.
#[derive(Serialize)]
pub struct SystemMailDto {
    /// False until settings exist (the other fields are then defaults).
    pub configured: bool,
    pub host: String,
    pub port: i64,
    pub tls: String,
    pub username: String,
    pub from_email: String,
    pub from_name: String,
    pub enabled: bool,
    pub password_set: bool,
    pub updated_at: Option<DateTime<Utc>>,
    pub updated_by: Option<i64>,
}

impl From<Option<StoredSystemMail>> for SystemMailDto {
    fn from(row: Option<StoredSystemMail>) -> Self {
        let Some(row) = row else {
            let smtp = AccountSmtp::default();
            return Self {
                configured: false,
                host: smtp.host,
                port: i64::from(smtp.port),
                tls: smtp.tls.as_str().to_string(),
                username: smtp.username,
                from_email: smtp.from_email,
                from_name: smtp.from_name,
                enabled: false,
                password_set: false,
                updated_at: None,
                updated_by: None,
            };
        };
        let smtp = row.stored.smtp;
        Self {
            configured: true,
            host: smtp.host,
            port: i64::from(smtp.port),
            tls: smtp.tls.as_str().to_string(),
            username: smtp.username,
            from_email: smtp.from_email,
            from_name: smtp.from_name,
            enabled: smtp.enabled,
            password_set: row.stored.sealed_password.is_some(),
            updated_at: Some(row.updated_at),
            updated_by: row.updated_by,
        }
    }
}

/// Body of `POST /admin/mail/test`: `settings` (optional) are tried without
/// being saved; without them the saved ones are used.
#[derive(Deserialize)]
pub struct SystemMailTestRequest {
    pub to: String,
    #[serde(default)]
    pub settings: Option<SystemMailRequest>,
}
