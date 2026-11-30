use serde::{Deserialize, Serialize};

use crate::application::recurring_generator::GeneratedRun;
use crate::domain::backup::format_time;
use crate::domain::invoice::{
    DATE_FORMAT, InvoiceItemInput, InvoiceTaxInput, InvoiceWithholdingInput,
};
use crate::domain::recurring::{RecurringInput, RecurringInvoice, RecurringRun};

use super::dto::{InvoiceDto, timestamp};

/// The invoice content and schedule of a template. The exchange rate is not
/// part of it: it is taken when the invoice is generated.
#[derive(Deserialize)]
#[serde(default)]
pub struct RecurringRequest {
    pub client_id: i64,
    pub name: String,
    pub notes: String,
    pub currency_code: String,
    pub currency_symbol: String,
    pub rate_currency_code: String,
    pub rate_currency_symbol: String,
    /// `invoice` (default): item prices are in `currency_code`. `base`:
    /// they are in `rate_currency_code` and converted to `currency_code`
    /// with the rate of the generation day.
    pub amounts_in: String,
    /// Whether the notes it generates are fiscal (default true) or
    /// non-fiscal (`NF-` numbers).
    pub fiscal: Option<bool>,
    pub items: Vec<InvoiceItemInput>,
    pub taxes: Vec<InvoiceTaxInput>,
    pub withholdings: Vec<InvoiceWithholdingInput>,
    /// `weekly`, `biweekly` or `monthly`.
    pub frequency: String,
    /// `monday`..`sunday`; weekly only.
    pub weekday: Option<String>,
    /// 1..=31; monthly only.
    pub day_of_month: Option<i32>,
    /// Local `HH:MM`.
    pub time: String,
    pub timezone: String,
    pub start_date: String,
    pub end_date: Option<String>,
    /// Generates invoices while true (default).
    pub active: bool,
    /// Emails each generated invoice to the client's billing address
    /// (default false).
    pub auto_send: bool,
    /// Includes the note PDF in the email besides the attachments marked to
    /// be emailed; null or missing (default) is true. Generated notes inherit it.
    pub attach_pdf: Option<bool>,
    /// Copied in on every invoice email of the template (default none).
    pub cc: Vec<String>,
    /// Blind copied in on every invoice email of the template (default none).
    pub bcc: Vec<String>,
    /// The account's mail sender its invoices are emailed through; null
    /// (default) uses the account's default sender.
    pub sender_id: Option<i64>,
    /// The account's mail template its invoices are emailed with; null
    /// (default) uses the account's default template.
    pub mail_template_id: Option<i64>,
}

impl Default for RecurringRequest {
    fn default() -> Self {
        Self {
            client_id: 0,
            name: String::new(),
            notes: String::new(),
            currency_code: String::new(),
            currency_symbol: String::new(),
            rate_currency_code: String::new(),
            rate_currency_symbol: String::new(),
            amounts_in: String::new(),
            fiscal: None,
            items: Vec::new(),
            taxes: Vec::new(),
            withholdings: Vec::new(),
            frequency: String::new(),
            weekday: None,
            day_of_month: None,
            time: String::new(),
            timezone: String::new(),
            start_date: String::new(),
            end_date: None,
            active: true,
            auto_send: false,
            attach_pdf: None,
            cc: Vec::new(),
            bcc: Vec::new(),
            sender_id: None,
            mail_template_id: None,
        }
    }
}

impl From<RecurringRequest> for RecurringInput {
    fn from(request: RecurringRequest) -> Self {
        Self {
            client_id: request.client_id,
            name: request.name,
            notes: request.notes,
            currency_code: request.currency_code,
            currency_symbol: request.currency_symbol,
            rate_currency_code: request.rate_currency_code,
            rate_currency_symbol: request.rate_currency_symbol,
            amounts_in: request.amounts_in,
            fiscal: request.fiscal,
            items: request.items,
            taxes: request.taxes,
            withholdings: request.withholdings,
            frequency: request.frequency,
            weekday: request.weekday,
            day_of_month: request.day_of_month,
            time: request.time,
            timezone: request.timezone,
            start_date: request.start_date,
            end_date: request.end_date,
            active: request.active,
            auto_send: request.auto_send,
            attach_pdf: request.attach_pdf,
            cc: request.cc,
            bcc: request.bcc,
            sender_id: request.sender_id,
            mail_template_id: request.mail_template_id,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct RecurringQuery {
    pub client_id: Option<i64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct RecurringActiveRequest {
    pub active: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct RecurringAutoSendRequest {
    pub auto_send: bool,
}

#[derive(Serialize)]
pub struct RecurringDto {
    pub id: i64,
    pub client_id: i64,
    pub name: String,
    pub notes: String,
    pub currency_code: String,
    pub currency_symbol: String,
    pub rate_currency_code: String,
    pub rate_currency_symbol: String,
    /// `invoice` or `base`.
    pub amounts_in: &'static str,
    pub fiscal: bool,
    pub items: Vec<InvoiceItemInput>,
    pub taxes: Vec<InvoiceTaxInput>,
    pub withholdings: Vec<InvoiceWithholdingInput>,
    pub frequency: &'static str,
    pub weekday: Option<&'static str>,
    pub day_of_month: Option<u32>,
    pub time: String,
    pub timezone: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub active: bool,
    pub auto_send: bool,
    pub attach_pdf: bool,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    /// The mail sender its invoices go out through; null is the default.
    pub sender_id: Option<i64>,
    /// The mail template its invoices go out with; null is the default.
    pub mail_template_id: Option<i64>,
    /// Empty while paused or past the end date.
    pub next_run_at: Option<String>,
    pub last_run_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<RecurringInvoice> for RecurringDto {
    fn from(recurring: RecurringInvoice) -> Self {
        let schedule = recurring.schedule;
        let template = recurring.template;
        Self {
            id: recurring.id,
            client_id: recurring.client_id,
            name: recurring.name,
            notes: template.notes,
            currency_code: template.currency_code,
            currency_symbol: template.currency_symbol,
            rate_currency_code: template.rate_currency_code,
            rate_currency_symbol: template.rate_currency_symbol,
            amounts_in: recurring.amounts_in.as_str(),
            fiscal: recurring.fiscal,
            items: template.items,
            taxes: template.taxes,
            withholdings: template.withholdings,
            frequency: schedule.frequency.name(),
            weekday: schedule.frequency.weekday_name(),
            day_of_month: schedule.frequency.day_of_month(),
            time: format_time(schedule.time),
            timezone: schedule.timezone.name().to_string(),
            start_date: schedule.start_date.format(DATE_FORMAT).to_string(),
            end_date: schedule
                .end_date
                .map(|end| end.format(DATE_FORMAT).to_string()),
            active: recurring.active,
            auto_send: recurring.auto_send,
            attach_pdf: recurring.attach_pdf,
            cc: recurring.cc,
            bcc: recurring.bcc,
            sender_id: recurring.sender_id,
            mail_template_id: recurring.mail_template_id,
            next_run_at: recurring.next_run_at.map(timestamp),
            last_run_at: recurring.last_run_at.map(timestamp),
            created_at: timestamp(recurring.created_at),
            updated_at: timestamp(recurring.updated_at),
        }
    }
}

#[derive(Serialize)]
pub struct RecurringRunDto {
    pub id: i64,
    pub period_key: String,
    pub scheduled_for: String,
    /// `created`, `failed` or `skipped`.
    pub status: &'static str,
    pub invoice_id: Option<i64>,
    pub error: Option<String>,
    pub email_status: Option<String>,
    /// The exchange rate the invoice was generated with; null when none was
    /// needed or the run failed.
    pub rate: Option<f64>,
    pub created_at: String,
}

impl From<RecurringRun> for RecurringRunDto {
    fn from(run: RecurringRun) -> Self {
        Self {
            id: run.id,
            period_key: run.period_key,
            scheduled_for: timestamp(run.scheduled_for),
            status: run.status.as_str(),
            invoice_id: run.invoice_id,
            error: run.error,
            email_status: run.email_status,
            rate: run.rate,
            created_at: timestamp(run.created_at),
        }
    }
}

/// The outcome of "generate now": the run recorded and its invoice.
#[derive(Serialize)]
pub struct GeneratedRunDto {
    pub run: RecurringRunDto,
    pub invoice: Option<InvoiceDto>,
}

impl From<GeneratedRun> for GeneratedRunDto {
    fn from(generated: GeneratedRun) -> Self {
        Self {
            run: generated.run.into(),
            invoice: generated.invoice.map(InvoiceDto::from),
        }
    }
}
