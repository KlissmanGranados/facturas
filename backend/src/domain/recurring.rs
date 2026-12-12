//! Recurring invoice templates: the invoice content to issue again and again,
//! the schedule it runs on, the run history, and the rules for computing the
//! next run.

use std::collections::HashSet;

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::Tz;

pub use super::amounts_in::AmountsIn;
use super::amounts_in::convert_base_price;
use super::backup::{parse_time, parse_weekday, weekday_name};
use super::client::Client;
use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use super::invoice::{
    DATE_FORMAT, InvoiceDirection, InvoiceDraft, InvoiceInput, InvoiceItemInput, InvoiceTaxInput,
    InvoiceWithholdingInput, needs_exchange_rate, parse_date,
};
use super::money::AmountsVersion;
use super::recipients::normalize_recipients;
use super::schedule::{Frequency, Schedule};
use super::withholding::SubtrahendKind;

pub const MAX_DAY_OF_MONTH: u32 = 31;
const MAX_CATCH_UP_STEPS: usize = 5_000;
/// Placeholders used to run a template through the invoice rules: the number
/// and the exchange rate only exist once an invoice is generated.
const TEMPLATE_NUMBER: &str = "TEMPLATE";
const TEMPLATE_RATE: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecurrenceFrequency {
    Weekly(Weekday),
    /// Every 14 days counted from the start date.
    Biweekly,
    /// Day of the month, 1..=31; a month without it runs on its last day.
    Monthly(u32),
}

impl RecurrenceFrequency {
    pub fn name(self) -> &'static str {
        match self {
            Self::Weekly(_) => "weekly",
            Self::Biweekly => "biweekly",
            Self::Monthly(_) => "monthly",
        }
    }

    pub fn weekday(self) -> Option<Weekday> {
        match self {
            Self::Weekly(weekday) => Some(weekday),
            _ => None,
        }
    }

    pub fn day_of_month(self) -> Option<u32> {
        match self {
            Self::Monthly(day) => Some(day),
            _ => None,
        }
    }

    /// Builds the frequency from its stored or submitted parts; the parts the
    /// frequency does not use are ignored.
    pub fn parse(
        name: &str,
        weekday: Option<&str>,
        day_of_month: Option<i32>,
    ) -> DomainResult<Self> {
        match name.trim().to_lowercase().as_str() {
            "weekly" => weekday
                .map(|value| value.trim().to_lowercase())
                .and_then(|value| parse_weekday(&value))
                .map(Self::Weekly)
                .ok_or(ErrorCode::RecurringWeekdayInvalid.into()),
            "biweekly" => Ok(Self::Biweekly),
            "monthly" => day_of_month
                .and_then(|day| u32::try_from(day).ok())
                .filter(|day| (1..=MAX_DAY_OF_MONTH).contains(day))
                .map(Self::Monthly)
                .ok_or(ErrorCode::RecurringDayOfMonthInvalid.into()),
            _ => Err(ErrorCode::RecurringFrequencyInvalid.into()),
        }
    }

    pub fn weekday_name(self) -> Option<&'static str> {
        self.weekday().map(weekday_name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecurringSchedule {
    pub frequency: RecurrenceFrequency,
    /// Local wall-clock time of the run.
    pub time: NaiveTime,
    pub timezone: Tz,
    pub start_date: NaiveDate,
    /// Last local day a run may fall on.
    pub end_date: Option<NaiveDate>,
}

impl RecurringSchedule {
    fn shared(&self) -> Schedule {
        let frequency = match self.frequency {
            RecurrenceFrequency::Weekly(weekday) => Frequency::Weekly(weekday),
            RecurrenceFrequency::Biweekly => Frequency::Biweekly {
                anchor: self.start_date,
            },
            RecurrenceFrequency::Monthly(day) => Frequency::Monthly(day),
        };
        Schedule {
            frequency,
            time: self.time,
            timezone: self.timezone,
        }
    }

    /// The first run strictly after `now`, never before the start date and
    /// never past the end date.
    pub fn next_run_after(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let from = self.start_instant().max(now);
        self.within_end(self.shared().next_run_after(from)?)
    }

    /// One second before the start date begins, so a run at midnight sharp
    /// still counts as on the start date.
    fn start_instant(&self) -> DateTime<Utc> {
        let midnight = self.start_date.and_time(NaiveTime::MIN);
        let begins = self
            .timezone
            .from_local_datetime(&midnight)
            .earliest()
            .map_or_else(|| midnight.and_utc(), |instant| instant.with_timezone(&Utc));
        begins - Duration::seconds(1)
    }

    fn within_end(&self, run: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let local = run.with_timezone(&self.timezone).date_naive();
        self.end_date.is_none_or(|end| local <= end).then_some(run)
    }

    /// The persisted next run after saving a template with `self` over
    /// `current` (when it already exists) at `now`: cleared while inactive;
    /// kept when the timing is unchanged on an active template (a change of
    /// notes, items or flags never moves it); computed from `now` otherwise.
    pub fn next_run_when_saved(
        &self,
        active: bool,
        current: Option<&RecurringInvoice>,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        if !active {
            return None;
        }
        let kept = current
            .filter(|stored| stored.active && self.same_timing(&stored.schedule))
            .and_then(|stored| stored.next_run_at);
        match kept {
            Some(next) => self.within_end(next),
            None => self.next_run_after(now),
        }
    }

    /// Whether a run at `run` still falls on or before the end date.
    pub fn allows(&self, run: DateTime<Utc>) -> bool {
        self.within_end(run).is_some()
    }

    /// The most recent scheduled run at or before `now`, starting from the
    /// pending run `due`: the periods missed while the server was down
    /// collapse into the latest one. `None` when `due` is after `now` or
    /// past the end date.
    pub fn latest_due(&self, due: DateTime<Utc>, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        if due > now || !self.allows(due) {
            return None;
        }
        let mut latest = due;
        // Bounded: a weekly template down for a decade is ~520 steps.
        for _ in 0..MAX_CATCH_UP_STEPS {
            match self.next_run_after(latest) {
                Some(next) if next <= now => latest = next,
                _ => break,
            }
        }
        Some(latest)
    }

    /// Identifies the period a run belongs to: the scheduled local date.
    pub fn period_key(&self, scheduled_for: DateTime<Utc>) -> String {
        scheduled_for
            .with_timezone(&self.timezone)
            .date_naive()
            .format(DATE_FORMAT)
            .to_string()
    }

    fn same_timing(&self, other: &Self) -> bool {
        self.frequency == other.frequency
            && self.time == other.time
            && self.timezone == other.timezone
            && self.start_date == other.start_date
    }
}

/// The invoice content a template issues. The invoice number, date and
/// exchange rate are filled in at generation time.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct InvoiceTemplate {
    pub notes: String,
    pub currency_code: String,
    pub currency_symbol: String,
    pub rate_currency_code: String,
    pub rate_currency_symbol: String,
    pub items: Vec<InvoiceItemInput>,
    pub taxes: Vec<InvoiceTaxInput>,
    pub withholdings: Vec<InvoiceWithholdingInput>,
}

impl InvoiceTemplate {
    fn from_draft(draft: &InvoiceDraft) -> Self {
        Self {
            notes: draft.notes.clone(),
            currency_code: draft.currency_code.clone(),
            currency_symbol: draft.currency_symbol.clone(),
            rate_currency_code: draft.rate_currency_code.clone(),
            rate_currency_symbol: draft.rate_currency_symbol.clone(),
            items: draft
                .items
                .iter()
                .map(|item| InvoiceItemInput {
                    description: item.description.clone(),
                    quantity: item.quantity,
                    unit_price: item.unit_price,
                    base_unit_price: None,
                })
                .collect(),
            taxes: draft
                .taxes
                .iter()
                .map(|tax| InvoiceTaxInput {
                    tax_id: tax.tax_id,
                    key: Some(tax.key.clone()),
                    name: tax.name.clone(),
                    rate: tax.rate,
                })
                .collect(),
            withholdings: draft
                .withholdings
                .iter()
                .map(|withholding| {
                    // A tax unit subtrahend is derived: the template keeps the
                    // kind and the factor, and each run resolves the U.T. of
                    // its own date instead of the one of the day it was saved.
                    let derived = withholding.subtrahend_kind == SubtrahendKind::TaxUnitFactor;
                    let fixed = |value: &Option<String>| value.clone().filter(|_| !derived);
                    InvoiceWithholdingInput {
                        withholding_id: withholding.withholding_id,
                        name: withholding.name.clone(),
                        rate: withholding.rate,
                        base: withholding.base,
                        base_tax_key: withholding.base_tax_key.clone(),
                        subtrahend: withholding.subtrahend.filter(|_| !derived),
                        subtrahend_currency_code: fixed(&withholding.subtrahend_currency_code),
                        subtrahend_currency_symbol: fixed(&withholding.subtrahend_currency_symbol),
                        subtrahend_kind: Some(withholding.subtrahend_kind),
                        subtrahend_factor: withholding.subtrahend_factor,
                        tax_unit_value: None,
                    }
                })
                .collect(),
        }
    }

    /// Keeps the tax and withholding catalog references that belong to the
    /// account; the lines themselves stay, as snapshots without a reference.
    pub fn retain_catalog_refs(&mut self, taxes: &HashSet<i64>, withholdings: &HashSet<i64>) {
        for tax in &mut self.taxes {
            tax.tax_id = tax.tax_id.filter(|id| taxes.contains(id));
        }
        for withholding in &mut self.withholdings {
            withholding.withholding_id = withholding
                .withholding_id
                .filter(|id| withholdings.contains(id));
        }
    }

    /// The input of the invoice this template issues on `date`, its item
    /// prices taken as written (`AmountsIn::Invoice`).
    pub fn to_input(
        &self,
        invoice_number: String,
        date: NaiveDate,
        client_id: i64,
        exchange_rate: f64,
    ) -> InvoiceInput {
        self.to_input_in(
            AmountsIn::Invoice,
            true,
            invoice_number,
            date,
            client_id,
            exchange_rate,
        )
    }

    /// Like `to_input`, but with `AmountsIn::Base` each unit price (written
    /// in the rate currency) becomes `AmountsVersion::CURRENT.round(price * exchange_rate)` in
    /// the invoice currency; the rate itself is kept on the invoice. `fiscal`
    /// picks the number sequence of the generated collection note.
    pub fn to_input_in(
        &self,
        amounts_in: AmountsIn,
        fiscal: bool,
        invoice_number: String,
        date: NaiveDate,
        client_id: i64,
        exchange_rate: f64,
    ) -> InvoiceInput {
        let mut items = self.items.clone();
        if amounts_in == AmountsIn::Base {
            for item in &mut items {
                item.base_unit_price = Some(item.unit_price);
                item.unit_price =
                    convert_base_price(item.unit_price, exchange_rate, AmountsVersion::CURRENT);
            }
        }
        InvoiceInput {
            direction: InvoiceDirection::Issued,
            // The server numbers collection notes; `invoice_number` is ignored.
            invoice_number,
            supplier_reference: String::new(),
            fiscal: Some(fiscal),
            amounts_in,
            attach_pdf: None,
            date: date.format(DATE_FORMAT).to_string(),
            client_id,
            notes: self.notes.clone(),
            currency_code: self.currency_code.clone(),
            currency_symbol: self.currency_symbol.clone(),
            exchange_rate,
            exchange_rate_source: None,
            rate_currency_code: self.rate_currency_code.clone(),
            rate_currency_symbol: self.rate_currency_symbol.clone(),
            items,
            taxes: self.taxes.clone(),
            withholdings: self.withholdings.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecurringInvoice {
    pub id: i64,
    pub account_id: i64,
    pub client_id: i64,
    pub name: String,
    pub template: InvoiceTemplate,
    /// What the template's item prices are written in.
    pub amounts_in: AmountsIn,
    /// Whether the notes it generates are fiscal (the fiscal number sequence)
    /// or non-fiscal (`NF-` sequence).
    pub fiscal: bool,
    pub schedule: RecurringSchedule,
    /// When false no further invoices are generated.
    pub active: bool,
    /// Email each generated invoice to the client's billing address.
    pub auto_send: bool,
    /// Whether the note PDF goes with the attachments marked to be emailed;
    /// generated notes inherit it.
    pub attach_pdf: bool,
    /// Copied in on every invoice email this template generates.
    pub cc: Vec<String>,
    /// Blind copied in on every invoice email this template generates.
    pub bcc: Vec<String>,
    /// The mail sender its invoices are emailed through; `None` is the
    /// account's default.
    pub sender_id: Option<i64>,
    /// The mail template its invoices are emailed with; `None` falls back to
    /// the account's default template, then the generic text.
    pub mail_template_id: Option<i64>,
    pub next_run_at: Option<DateTime<Utc>>,
    pub last_run_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A validated template ready to be stored.
#[derive(Debug, Clone, PartialEq)]
pub struct RecurringDraft {
    pub client_id: i64,
    pub name: String,
    pub template: InvoiceTemplate,
    pub amounts_in: AmountsIn,
    pub fiscal: bool,
    pub schedule: RecurringSchedule,
    pub active: bool,
    pub auto_send: bool,
    pub attach_pdf: bool,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub sender_id: Option<i64>,
    pub mail_template_id: Option<i64>,
}

/// Raw template as submitted.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RecurringInput {
    pub client_id: i64,
    pub name: String,
    pub notes: String,
    pub currency_code: String,
    pub currency_symbol: String,
    pub rate_currency_code: String,
    pub rate_currency_symbol: String,
    /// `invoice` (default) or `base`; see `AmountsIn`.
    pub amounts_in: String,
    /// `None` (default) is fiscal.
    pub fiscal: Option<bool>,
    pub items: Vec<InvoiceItemInput>,
    pub taxes: Vec<InvoiceTaxInput>,
    pub withholdings: Vec<InvoiceWithholdingInput>,
    pub frequency: String,
    pub weekday: Option<String>,
    pub day_of_month: Option<i32>,
    pub time: String,
    pub timezone: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub active: bool,
    pub auto_send: bool,
    /// `None` (default) attaches the note PDF.
    pub attach_pdf: Option<bool>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    /// The account's mail sender to email through; `None` is its default.
    pub sender_id: Option<i64>,
    /// The account's mail template to email with; `None` uses its default.
    pub mail_template_id: Option<i64>,
}

impl RecurringInput {
    /// Validates the content with the invoice rules (`InvoiceInput::prepare`),
    /// then the schedule.
    pub fn prepare(self, client_belongs_to_account: bool) -> DomainResult<RecurringDraft> {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            return Err(ErrorCode::RecurringNameRequired.into());
        }
        let schedule = self.schedule()?;
        let amounts_in = self.amounts_in()?;
        let content = InvoiceInput {
            // Template prices are validated as plain amounts; the base
            // conversion happens per generated note.
            amounts_in: AmountsIn::Invoice,
            attach_pdf: None,
            direction: InvoiceDirection::Issued,
            invoice_number: TEMPLATE_NUMBER.to_string(),
            supplier_reference: String::new(),
            fiscal: Some(true),
            date: schedule.start_date.format(DATE_FORMAT).to_string(),
            client_id: self.client_id,
            notes: self.notes,
            currency_code: self.currency_code,
            currency_symbol: self.currency_symbol,
            exchange_rate: TEMPLATE_RATE,
            exchange_rate_source: None,
            rate_currency_code: self.rate_currency_code,
            rate_currency_symbol: self.rate_currency_symbol,
            items: self.items,
            taxes: self.taxes,
            withholdings: self.withholdings,
        }
        .prepare(client_belongs_to_account)?;
        // Checked on the prepared (trimmed, upper-cased) codes.
        if amounts_in == AmountsIn::Base
            && !needs_exchange_rate(&content.currency_code, &content.rate_currency_code)
        {
            return Err(ErrorCode::RecurringBaseCurrencySame.into());
        }
        Ok(RecurringDraft {
            client_id: content.client_id,
            name,
            template: InvoiceTemplate::from_draft(&content),
            amounts_in,
            fiscal: self.fiscal.unwrap_or(true),
            schedule,
            active: self.active,
            auto_send: self.auto_send,
            attach_pdf: self.attach_pdf.unwrap_or(true),
            // The client's billing address may change later, so nothing is
            // excluded at save time; sending drops the one it goes To.
            cc: normalize_recipients(&self.cc, &[])?,
            bcc: normalize_recipients(&self.bcc, &[])?,
            sender_id: self.sender_id,
            mail_template_id: self.mail_template_id,
        })
    }

    /// An empty value is the default (`invoice`).
    fn amounts_in(&self) -> DomainResult<AmountsIn> {
        match self.amounts_in.trim() {
            "" => Ok(AmountsIn::Invoice),
            value => AmountsIn::parse(value).ok_or(ErrorCode::RecurringAmountsInInvalid.into()),
        }
    }

    fn schedule(&self) -> DomainResult<RecurringSchedule> {
        let frequency = RecurrenceFrequency::parse(
            &self.frequency,
            self.weekday.as_deref(),
            self.day_of_month,
        )?;
        let time =
            parse_time(&self.time).map_err(|_| Failure::new(ErrorCode::RecurringTimeInvalid))?;
        let timezone = self
            .timezone
            .trim()
            .parse::<Tz>()
            .map_err(|_| Failure::new(ErrorCode::RecurringTimezoneInvalid))?;
        let start_date = parse_date(&self.start_date)
            .ok_or(Failure::new(ErrorCode::RecurringStartDateInvalid))?;
        let end_date = match self.end_date.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(value) => Some(
                parse_date(value)
                    .filter(|end| *end >= start_date)
                    .ok_or(Failure::new(ErrorCode::RecurringEndDateInvalid))?,
            ),
        };
        Ok(RecurringSchedule {
            frequency,
            time,
            timezone,
            start_date,
            end_date,
        })
    }
}

/// Automatic sending needs somewhere to send to.
pub fn ensure_can_auto_send(auto_send: bool, client: &Client) -> DomainResult<()> {
    if auto_send && client.billing_email.trim().is_empty() {
        return Err(Failure::new(ErrorCode::RecurringBillingEmailMissing)
            .with(ErrorParam::Name, &client.name));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Created,
    Failed,
    Skipped,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [Self::Created, Self::Failed, Self::Skipped]
            .into_iter()
            .find(|status| status.as_str() == value)
    }
}

/// The outcome of one scheduled period of a template.
#[derive(Debug, Clone, PartialEq)]
pub struct RecurringRun {
    pub id: i64,
    pub recurring_id: i64,
    pub period_key: String,
    pub scheduled_for: DateTime<Utc>,
    pub status: RunStatus,
    pub invoice_id: Option<i64>,
    pub error: Option<String>,
    pub email_status: Option<String>,
    /// The exchange rate the invoice was generated with; `None` when no rate
    /// was needed (single-currency template) or the run failed.
    pub rate: Option<f64>,
    pub created_at: DateTime<Utc>,
}

/// A run about to be recorded.
#[derive(Debug, Clone, PartialEq)]
pub struct NewRun {
    pub recurring_id: i64,
    pub period_key: String,
    pub scheduled_for: DateTime<Utc>,
    pub status: RunStatus,
    pub invoice_id: Option<i64>,
    pub error: Option<String>,
    pub email_status: Option<String>,
    pub rate: Option<f64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn schedule(frequency: RecurrenceFrequency, start: NaiveDate) -> RecurringSchedule {
        RecurringSchedule {
            frequency,
            time: NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
            timezone: "UTC".parse().unwrap(),
            start_date: start,
            end_date: None,
        }
    }

    fn input() -> RecurringInput {
        RecurringInput {
            client_id: 3,
            name: " Monthly retainer ".into(),
            notes: " Thanks ".into(),
            currency_code: "usd".into(),
            currency_symbol: "$".into(),
            rate_currency_code: "ves".into(),
            rate_currency_symbol: "Bs".into(),
            amounts_in: String::new(),
            fiscal: None,
            items: vec![InvoiceItemInput {
                description: " Service ".into(),
                quantity: 2.0,
                unit_price: 50.0,
                base_unit_price: None,
            }],
            taxes: vec![InvoiceTaxInput {
                tax_id: None,
                key: None,
                name: "IVA".into(),
                rate: 16.0,
            }],
            withholdings: vec![],
            frequency: "monthly".into(),
            weekday: None,
            day_of_month: Some(31),
            time: "08:00".into(),
            timezone: "America/Caracas".into(),
            start_date: "2026-12-01".into(),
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

    fn stored(schedule: RecurringSchedule, next: Option<DateTime<Utc>>) -> RecurringInvoice {
        RecurringInvoice {
            id: 1,
            account_id: 1,
            client_id: 3,
            name: "T".into(),
            template: InvoiceTemplate::default(),
            amounts_in: AmountsIn::Invoice,
            fiscal: true,
            schedule,
            active: true,
            auto_send: false,
            attach_pdf: true,
            cc: Vec::new(),
            bcc: Vec::new(),
            sender_id: None,
            mail_template_id: None,
            next_run_at: next,
            last_run_at: None,
            created_at: utc(2026, 1, 1, 0, 0),
            updated_at: utc(2026, 1, 1, 0, 0),
        }
    }

    #[test]
    fn the_template_keeps_its_cleaned_cc_and_bcc_and_refuses_bad_ones() {
        let mut with = input();
        with.cc = vec![" Boss@x.co ".into(), "boss@X.co".into()];
        with.bcc = vec!["audit@x.co".into()];
        let draft = with.prepare(true).unwrap();
        assert_eq!(draft.cc, ["Boss@x.co"]);
        assert_eq!(draft.bcc, ["audit@x.co"]);
        let mut bad = input();
        bad.bcc = vec!["nope".into()];
        assert_eq!(
            bad.prepare(true).unwrap_err().code,
            ErrorCode::RecipientInvalid
        );
        let mut many = input();
        many.cc = (0..11).map(|n| format!("u{n}@x.co")).collect();
        assert_eq!(
            many.prepare(true).unwrap_err().code,
            ErrorCode::TooManyRecipients
        );
    }

    #[test]
    fn weekly_starts_at_the_first_matching_day_on_or_after_the_start_date() {
        // 2026-12-02 is a Wednesday; the first Monday on/after is 2026-12-07.
        let weekly = schedule(RecurrenceFrequency::Weekly(Weekday::Mon), date(2026, 12, 2));
        assert_eq!(
            weekly.next_run_after(utc(2026, 11, 1, 0, 0)),
            Some(utc(2026, 12, 7, 8, 0))
        );
        // Strictly after `now`: at the instant itself the next week is next.
        assert_eq!(
            weekly.next_run_after(utc(2026, 12, 7, 8, 0)),
            Some(utc(2026, 12, 14, 8, 0))
        );
    }

    #[test]
    fn a_start_date_on_the_run_day_runs_that_day_at_the_schedule_time() {
        let weekly = schedule(RecurrenceFrequency::Weekly(Weekday::Mon), date(2026, 12, 7));
        assert_eq!(
            weekly.next_run_after(utc(2026, 11, 1, 0, 0)),
            Some(utc(2026, 12, 7, 8, 0))
        );
    }

    #[test]
    fn biweekly_is_anchored_on_the_start_date() {
        let biweekly = schedule(RecurrenceFrequency::Biweekly, date(2026, 12, 2));
        assert_eq!(
            biweekly.next_run_after(utc(2026, 11, 1, 0, 0)),
            Some(utc(2026, 12, 2, 8, 0))
        );
        assert_eq!(
            biweekly.next_run_after(utc(2026, 12, 2, 8, 0)),
            Some(utc(2026, 12, 16, 8, 0))
        );
        assert_eq!(
            biweekly.next_run_after(utc(2026, 12, 20, 0, 0)),
            Some(utc(2026, 12, 30, 8, 0))
        );
    }

    #[test]
    fn monthly_day_31_clamps_to_short_months() {
        let monthly = schedule(RecurrenceFrequency::Monthly(31), date(2026, 1, 1));
        assert_eq!(
            monthly.next_run_after(utc(2026, 2, 1, 0, 0)),
            Some(utc(2026, 2, 28, 8, 0))
        );
        assert_eq!(
            monthly.next_run_after(utc(2026, 4, 1, 0, 0)),
            Some(utc(2026, 4, 30, 8, 0))
        );
        assert_eq!(
            monthly.next_run_after(utc(2026, 5, 1, 0, 0)),
            Some(utc(2026, 5, 31, 8, 0))
        );
    }

    #[test]
    fn a_run_past_the_end_date_is_none() {
        let mut weekly = schedule(RecurrenceFrequency::Weekly(Weekday::Mon), date(2026, 12, 1));
        weekly.end_date = Some(date(2026, 12, 14));
        assert_eq!(
            weekly.next_run_after(utc(2026, 12, 7, 8, 0)),
            Some(utc(2026, 12, 14, 8, 0))
        );
        assert_eq!(weekly.next_run_after(utc(2026, 12, 14, 8, 0)), None);
    }

    #[test]
    fn inactive_templates_have_no_next_run() {
        let monthly = schedule(RecurrenceFrequency::Monthly(1), date(2026, 1, 1));
        assert_eq!(
            monthly.next_run_when_saved(false, None, utc(2026, 11, 26, 0, 0)),
            None
        );
        let current = stored(monthly, Some(utc(2026, 12, 1, 8, 0)));
        assert_eq!(
            monthly.next_run_when_saved(false, Some(&current), utc(2026, 11, 26, 0, 0)),
            None
        );
    }

    #[test]
    fn resuming_computes_from_now_not_from_the_paused_run() {
        let monthly = schedule(RecurrenceFrequency::Monthly(1), date(2026, 1, 1));
        let mut current = stored(monthly, None);
        current.active = false;
        assert_eq!(
            monthly.next_run_when_saved(true, Some(&current), utc(2026, 11, 26, 0, 0)),
            Some(utc(2026, 12, 1, 8, 0))
        );
    }

    #[test]
    fn the_next_run_is_kept_when_only_non_timing_fields_change() {
        let monthly = schedule(RecurrenceFrequency::Monthly(1), date(2026, 1, 1));
        // A stored next run that a recomputation would not produce.
        let kept = utc(2026, 12, 1, 8, 0);
        let current = stored(monthly, Some(kept));
        assert_eq!(
            monthly.next_run_when_saved(true, Some(&current), utc(2026, 12, 1, 9, 0)),
            Some(kept)
        );
        // A different time of day does move it.
        let mut later = monthly;
        later.time = NaiveTime::from_hms_opt(9, 30, 0).unwrap();
        assert_eq!(
            later.next_run_when_saved(true, Some(&current), utc(2026, 11, 26, 0, 0)),
            Some(utc(2026, 12, 1, 9, 30))
        );
    }

    #[test]
    fn a_shortened_end_date_clears_a_kept_next_run() {
        let monthly = schedule(RecurrenceFrequency::Monthly(1), date(2026, 1, 1));
        let current = stored(monthly, Some(utc(2026, 12, 1, 8, 0)));
        let mut ended = monthly;
        ended.end_date = Some(date(2026, 11, 30));
        assert_eq!(
            ended.next_run_when_saved(true, Some(&current), utc(2026, 11, 26, 0, 0)),
            None
        );
    }

    #[test]
    fn missed_periods_collapse_into_the_latest_due_one() {
        let weekly = schedule(RecurrenceFrequency::Weekly(Weekday::Mon), date(2026, 12, 1));
        let due = utc(2026, 12, 7, 8, 0);
        // Mondays 7, 14 and 21 are due at 22 Dec: the latest is the 21st.
        assert_eq!(
            weekly.latest_due(due, utc(2026, 12, 22, 0, 0)),
            Some(utc(2026, 12, 21, 8, 0))
        );
        assert_eq!(weekly.latest_due(due, due), Some(due));
        assert_eq!(weekly.latest_due(due, utc(2026, 12, 7, 7, 0)), None);
    }

    #[test]
    fn nothing_is_due_past_the_end_date() {
        let mut weekly = schedule(RecurrenceFrequency::Weekly(Weekday::Mon), date(2026, 12, 1));
        weekly.end_date = Some(date(2026, 12, 14));
        let now = utc(2026, 12, 30, 0, 0);
        assert_eq!(
            weekly.latest_due(utc(2026, 12, 7, 8, 0), now),
            Some(utc(2026, 12, 14, 8, 0))
        );
        assert_eq!(weekly.latest_due(utc(2026, 12, 21, 8, 0), now), None);
    }

    #[test]
    fn the_period_key_is_the_scheduled_local_date() {
        let mut daily = schedule(RecurrenceFrequency::Monthly(1), date(2026, 1, 1));
        daily.timezone = "America/Caracas".parse().unwrap();
        // 02:00 UTC is still the previous evening in Caracas (UTC-4).
        assert_eq!(daily.period_key(utc(2026, 12, 1, 2, 0)), "2026-11-30");
    }

    #[test]
    fn prepare_normalizes_and_stores_the_content() {
        let draft = input().prepare(true).unwrap();
        assert_eq!(draft.name, "Monthly retainer");
        assert_eq!(draft.template.currency_code, "USD");
        assert_eq!(draft.template.items[0].description, "Service");
        assert_eq!(draft.template.notes, "Thanks");
        assert_eq!(draft.schedule.frequency, RecurrenceFrequency::Monthly(31));
        assert_eq!(draft.schedule.start_date, date(2026, 12, 1));
        assert!(draft.active);
        assert!(!draft.auto_send);
    }

    #[test]
    fn attach_pdf_defaults_to_true_and_follows_the_input() {
        assert!(input().prepare(true).unwrap().attach_pdf);
        let mut off = input();
        off.attach_pdf = Some(false);
        assert!(!off.prepare(true).unwrap().attach_pdf);
    }

    #[test]
    fn prepare_reuses_the_invoice_rules_for_the_content() {
        let code = |mutate: fn(&mut RecurringInput), client: bool| {
            let mut value = input();
            mutate(&mut value);
            value.prepare(client).unwrap_err().code
        };
        assert_eq!(code(|_| {}, false), ErrorCode::InvoiceClientInvalid);
        assert_eq!(
            code(|i| i.items.clear(), true),
            ErrorCode::InvoiceItemsRequired
        );
        assert_eq!(
            code(|i| i.items[0].quantity = 0.0, true),
            ErrorCode::InvoiceQuantityInvalid
        );
        assert_eq!(
            code(|i| i.currency_code = " ".into(), true),
            ErrorCode::InvoiceCurrencyRequired
        );
        assert_eq!(
            code(|i| i.taxes[0].rate = 150.0, true),
            ErrorCode::InvoiceTaxInvalid
        );
    }

    #[test]
    fn prepare_validates_the_name_and_the_schedule() {
        let code = |mutate: fn(&mut RecurringInput)| {
            let mut value = input();
            mutate(&mut value);
            value.prepare(true).unwrap_err().code
        };
        assert_eq!(
            code(|i| i.name = "  ".into()),
            ErrorCode::RecurringNameRequired
        );
        assert_eq!(
            code(|i| i.frequency = "daily".into()),
            ErrorCode::RecurringFrequencyInvalid
        );
        assert_eq!(
            code(|i| i.day_of_month = Some(32)),
            ErrorCode::RecurringDayOfMonthInvalid
        );
        assert_eq!(
            code(|i| {
                i.frequency = "weekly".into();
                i.weekday = None;
            }),
            ErrorCode::RecurringWeekdayInvalid
        );
        assert_eq!(
            code(|i| i.time = "8:00".into()),
            ErrorCode::RecurringTimeInvalid
        );
        assert_eq!(
            code(|i| i.timezone = "Mars/Base".into()),
            ErrorCode::RecurringTimezoneInvalid
        );
        assert_eq!(
            code(|i| i.start_date = "01/12/2026".into()),
            ErrorCode::RecurringStartDateInvalid
        );
        assert_eq!(
            code(|i| i.end_date = Some("2026-11-30".into())),
            ErrorCode::RecurringEndDateInvalid
        );
    }

    #[test]
    fn an_empty_end_date_means_no_end() {
        let mut value = input();
        value.end_date = Some(" ".into());
        assert_eq!(value.prepare(true).unwrap().schedule.end_date, None);
    }

    #[test]
    fn auto_send_needs_a_billing_email() {
        let client = Client {
            id: 3,
            name: "Acme".into(),
            document_type: "RIF".into(),
            document_number: "J-1".into(),
            email: "contact@acme.test".into(),
            billing_email: " ".into(),
            phone: String::new(),
            address: String::new(),
            city: String::new(),
            invoice_count: 0,
        };
        let failure = ensure_can_auto_send(true, &client).unwrap_err();
        assert_eq!(failure.code, ErrorCode::RecurringBillingEmailMissing);
        assert_eq!(failure.param(ErrorParam::Name), Some("Acme"));
        assert!(ensure_can_auto_send(false, &client).is_ok());
        let with_email = Client {
            billing_email: "billing@acme.test".into(),
            ..client
        };
        assert!(ensure_can_auto_send(true, &with_email).is_ok());
    }

    #[test]
    fn the_template_becomes_an_invoice_input_with_the_given_rate() {
        let draft = input().prepare(true).unwrap();
        let invoice = draft
            .template
            .to_input("000009".into(), date(2026, 12, 31), 3, 40.5);
        assert_eq!(invoice.invoice_number, "000009");
        assert_eq!(invoice.date, "2026-12-31");
        assert_eq!(invoice.exchange_rate, 40.5);
        assert_eq!(invoice.direction, InvoiceDirection::Issued);
        assert!(invoice.clone().prepare(true).is_ok());
    }

    #[test]
    fn amounts_in_defaults_to_invoice_and_rejects_unknown_values() {
        let draft = input().prepare(true).unwrap();
        assert_eq!(draft.amounts_in, AmountsIn::Invoice);
        let mut unknown = input();
        unknown.amounts_in = "other".into();
        assert_eq!(
            unknown.prepare(true).unwrap_err().code,
            ErrorCode::RecurringAmountsInInvalid
        );
    }

    #[test]
    fn base_amounts_need_two_different_currencies_ignoring_case() {
        let mut base = input();
        base.amounts_in = "base".into();
        assert_eq!(
            base.clone().prepare(true).unwrap().amounts_in,
            AmountsIn::Base
        );
        base.currency_code = "ves".into();
        base.rate_currency_code = "VES".into();
        assert_eq!(
            base.clone().prepare(true).unwrap_err().code,
            ErrorCode::RecurringBaseCurrencySame
        );
        // Invoice mode keeps accepting the same currency on both sides.
        base.amounts_in = "invoice".into();
        assert!(base.prepare(true).is_ok());
    }

    #[test]
    fn base_amounts_convert_each_unit_price_with_cent_rounding() {
        let template = InvoiceTemplate {
            items: vec![InvoiceItemInput {
                description: "Servicio mensual".into(),
                quantity: 3.0,
                unit_price: 33.333,
                base_unit_price: None,
            }],
            ..InvoiceTemplate::default()
        };
        let base = template.to_input_in(
            AmountsIn::Base,
            true,
            "1".into(),
            date(2026, 12, 7),
            1,
            36.5,
        );
        assert_eq!(base.items[0].unit_price, 1216.65);
        assert_eq!(base.items[0].quantity, 3.0);
        assert_eq!(base.exchange_rate, 36.5);
        let plain = template.to_input(String::from("1"), date(2026, 12, 7), 1, 36.5);
        assert_eq!(plain.items[0].unit_price, 33.333);
    }

    fn per_tax_input() -> RecurringInput {
        let mut value = input();
        value.taxes[0].key = Some("iva".into());
        value.withholdings = vec![InvoiceWithholdingInput {
            name: "Ret. IVA".into(),
            rate: 75.0,
            base: crate::domain::withholding::WithholdingBase::Tax,
            base_tax_key: Some("iva".into()),
            ..InvoiceWithholdingInput::default()
        }];
        value
    }

    #[test]
    fn the_template_snapshot_keeps_the_tax_keys_through_generation() {
        let draft = per_tax_input().prepare(true).unwrap();
        assert_eq!(draft.template.taxes[0].key.as_deref(), Some("iva"));
        assert_eq!(
            draft.template.withholdings[0].base_tax_key.as_deref(),
            Some("iva")
        );
        let json = serde_json::to_string(&draft.template).unwrap();
        let reloaded: InvoiceTemplate = serde_json::from_str(&json).unwrap();
        assert_eq!(reloaded, draft.template);
        let generated = reloaded.to_input("1".into(), date(2026, 12, 1), 3, 36.5);
        assert_eq!(generated.taxes[0].key.as_deref(), Some("iva"));
        assert_eq!(
            generated.withholdings[0].base_tax_key.as_deref(),
            Some("iva")
        );
        let invoice = generated.prepare(true).unwrap();
        assert_eq!(invoice.taxes[0].key, "iva");
        assert_eq!(invoice.withholdings[0].base_tax_key.as_deref(), Some("iva"));
    }

    #[test]
    fn a_template_stored_before_tax_keys_still_deserializes() {
        let old = r#"{"notes":"","currency_code":"USD","currency_symbol":"$","rate_currency_code":"VES","rate_currency_symbol":"Bs","items":[],"taxes":[{"tax_id":1,"name":"IVA","rate":16.0}],"withholdings":[{"withholding_id":null,"name":"Ret. IVA","rate":75.0,"base":"taxes","subtrahend":null,"subtrahend_currency_code":null,"subtrahend_currency_symbol":null}]}"#;
        let template: InvoiceTemplate = serde_json::from_str(old).unwrap();
        assert_eq!(template.taxes[0].key, None);
        assert_eq!(template.withholdings[0].base_tax_key, None);
    }

    #[test]
    fn a_tax_unit_withholding_is_stored_in_the_template_as_kind_and_factor_only() {
        let mut value = input();
        value.withholdings = vec![InvoiceWithholdingInput {
            name: "Ret. ISLR".into(),
            rate: 3.0,
            subtrahend_kind: Some(SubtrahendKind::TaxUnitFactor),
            subtrahend_factor: Some(83.3334),
            // A client cannot pin the U.T. or the amount of the template.
            tax_unit_value: Some(1.0),
            ..InvoiceWithholdingInput::default()
        }];
        let draft = value.prepare(true).unwrap();
        let stored = &draft.template.withholdings[0];
        assert_eq!(stored.subtrahend_factor, Some(83.3334));
        assert_eq!(stored.tax_unit_value, None);
        assert_eq!(stored.subtrahend, None);
        let json = serde_json::to_string(&draft.template).unwrap();
        let reloaded: InvoiceTemplate = serde_json::from_str(&json).unwrap();
        assert_eq!(reloaded, draft.template);
    }

    #[test]
    fn an_old_template_without_the_subtrahend_kind_keeps_its_fixed_subtrahend() {
        let old = r#"{"notes":"","currency_code":"VES","currency_symbol":"Bs","rate_currency_code":"USD","rate_currency_symbol":"$","items":[{"description":"S","quantity":1.0,"unit_price":10.0}],"taxes":[],"withholdings":[{"withholding_id":null,"name":"Ret. ISLR","rate":3.0,"base":"subtotal","subtrahend":400.0,"subtrahend_currency_code":"VES","subtrahend_currency_symbol":"Bs"}]}"#;
        let template: InvoiceTemplate = serde_json::from_str(old).unwrap();
        let stored = &template.withholdings[0];
        assert_eq!(stored.subtrahend_kind, None);
        assert_eq!(stored.subtrahend_factor, None);
        assert_eq!(stored.tax_unit_value, None);
        let input = template.to_input("1".into(), date(2026, 12, 1), 3, 36.5);
        let invoice = input.prepare(true).unwrap();
        assert_eq!(
            invoice.withholdings[0].subtrahend_kind,
            SubtrahendKind::Fixed
        );
        assert_eq!(invoice.withholdings[0].subtrahend, Some(400.0));
    }
}
