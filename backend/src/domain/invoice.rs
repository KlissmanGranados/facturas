use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use super::amounts_in::{AmountsIn, convert_base_price};
use super::client::normalize_document;
use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use super::exchange_rate::RateSource;
use super::money::{AmountsVersion, round_sum};
use super::withholding::{
    SubtrahendFault, SubtrahendKind, SubtrahendParts, TAX_UNIT_CURRENCY_CODE,
    TAX_UNIT_CURRENCY_SYMBOL, WithholdingBase, is_valid_factor, normalize_subtrahend,
    resolve_subtrahend, tax_unit_subtrahend,
};

pub const DATE_FORMAT: &str = "%Y-%m-%d";
pub const SAME_CURRENCY_RATE: f64 = 1.0;
pub const TAX_RATE_MIN: f64 = 0.0;
pub const TAX_RATE_MAX: f64 = 100.0;
const PERCENT: f64 = 100.0;

pub fn parse_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value.trim(), DATE_FORMAT).ok()
}

pub fn is_valid_tax_rate(rate: f64) -> bool {
    rate.is_finite() && (TAX_RATE_MIN..=TAX_RATE_MAX).contains(&rate)
}

#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceItem {
    pub id: Option<i64>,
    pub description: String,
    pub quantity: f64,
    pub unit_price: f64,
    /// The price in the base currency (`rate_currency_code`); only notes
    /// with `AmountsIn::Base` carry it, and `unit_price` derives from it.
    pub base_unit_price: Option<f64>,
}

impl InvoiceItem {
    pub fn new(description: impl Into<String>, quantity: f64, unit_price: f64) -> Self {
        Self {
            id: None,
            description: description.into(),
            quantity,
            unit_price,
            base_unit_price: None,
        }
    }

    pub fn subtotal(&self, version: AmountsVersion) -> f64 {
        version.round(self.quantity * self.unit_price)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceTax {
    pub id: Option<i64>,
    pub tax_id: Option<i64>,
    /// Document-local identifier a withholding on this tax points to, so
    /// that the document never depends on the catalog id. Unique within the
    /// document; empty only before `InvoiceInput::prepare` assigns it.
    pub key: String,
    pub name: String,
    pub rate: f64,
}

impl InvoiceTax {
    pub fn new(tax_id: Option<i64>, name: impl Into<String>, rate: f64) -> Self {
        Self {
            id: None,
            tax_id,
            key: String::new(),
            name: name.into(),
            rate,
        }
    }

    pub fn with_key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    pub fn amount(&self, base: f64, version: AmountsVersion) -> f64 {
        version.round(base * self.rate / PERCENT)
    }
}

/// How an invoice is priced and rounded: its currencies, its exchange rate
/// and the version of the rounding rule its amounts are computed with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pricing<'a> {
    pub currency_code: &'a str,
    pub rate_currency_code: &'a str,
    pub exchange_rate: f64,
    pub version: AmountsVersion,
}

impl<'a> Pricing<'a> {
    pub fn new(
        currency_code: &'a str,
        rate_currency_code: &'a str,
        exchange_rate: f64,
        version: AmountsVersion,
    ) -> Self {
        Self {
            currency_code,
            rate_currency_code,
            exchange_rate,
            version,
        }
    }

    pub fn subtrahend_in_currency(&self, subtrahend: f64, currency_code: &str) -> Option<f64> {
        if self.currency_code.eq_ignore_ascii_case(currency_code) {
            Some(subtrahend)
        } else if self.rate_currency_code.eq_ignore_ascii_case(currency_code) {
            Some(subtrahend * self.exchange_rate)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceWithholding {
    pub id: Option<i64>,
    pub withholding_id: Option<i64>,
    pub name: String,
    pub rate: f64,
    pub base: WithholdingBase,
    /// The `key` of the tax line of the same document a `tax` base applies
    /// to; `Some` exactly when `base` is `tax`.
    pub base_tax_key: Option<String>,
    pub subtrahend: Option<f64>,
    pub subtrahend_currency_code: Option<String>,
    pub subtrahend_currency_symbol: Option<String>,
    pub subtrahend_kind: SubtrahendKind,
    /// Present exactly when `subtrahend_kind` is `tax_unit_factor`.
    pub subtrahend_factor: Option<f64>,
    /// The U.T. (bolivares) in force on the issue date that `subtrahend` was
    /// computed with; present exactly when the kind is `tax_unit_factor`.
    pub tax_unit_value: Option<f64>,
}

impl InvoiceWithholding {
    pub fn new(
        withholding_id: Option<i64>,
        name: impl Into<String>,
        rate: f64,
        base: WithholdingBase,
    ) -> Self {
        Self {
            id: None,
            withholding_id,
            name: name.into(),
            rate,
            base,
            base_tax_key: None,
            subtrahend: None,
            subtrahend_currency_code: None,
            subtrahend_currency_symbol: None,
            subtrahend_kind: SubtrahendKind::None,
            subtrahend_factor: None,
            tax_unit_value: None,
        }
    }

    pub fn on_tax(mut self, key: impl Into<String>) -> Self {
        self.base = WithholdingBase::Tax;
        self.base_tax_key = Some(key.into());
        self
    }

    pub fn with_subtrahend(mut self, subtrahend: Option<f64>, code: &str, symbol: &str) -> Self {
        self.subtrahend = subtrahend;
        self.subtrahend_currency_code = subtrahend.map(|_| code.to_uppercase());
        self.subtrahend_currency_symbol = subtrahend.map(|_| symbol.to_string());
        self.subtrahend_kind = if subtrahend.is_some() {
            SubtrahendKind::Fixed
        } else {
            SubtrahendKind::None
        };
        self
    }

    /// A subtrahend computed from the U.T.: `ut x rate / 100 x factor` in
    /// bolivares, with the figures it came from kept as the snapshot.
    pub fn with_tax_unit(
        mut self,
        tax_unit_value: f64,
        factor: f64,
        version: AmountsVersion,
    ) -> Self {
        let amount = tax_unit_subtrahend(tax_unit_value, self.rate, factor, version);
        self = self.with_subtrahend(
            Some(amount),
            TAX_UNIT_CURRENCY_CODE,
            TAX_UNIT_CURRENCY_SYMBOL,
        );
        self.subtrahend_kind = SubtrahendKind::TaxUnitFactor;
        self.subtrahend_factor = Some(factor);
        self.tax_unit_value = Some(tax_unit_value);
        self
    }

    fn deduction(&self, pricing: Pricing) -> Option<f64> {
        let amount = self.subtrahend?;
        let code = self.subtrahend_currency_code.as_deref()?;
        pricing.subtrahend_in_currency(amount, code)
    }

    pub fn subtrahend_converted(&self, pricing: Pricing) -> Option<f64> {
        self.deduction(pricing)
            .map(|deduction| pricing.version.round(deduction))
    }

    /// `taxes` are the tax lines of the same document, which a `tax` base
    /// looks its line up in by key.
    pub fn amount(
        &self,
        subtotal: f64,
        taxes_total: f64,
        taxes: &[InvoiceTax],
        pricing: Pricing,
    ) -> f64 {
        let base = match self.base {
            WithholdingBase::Subtotal => subtotal,
            WithholdingBase::Taxes => taxes_total,
            WithholdingBase::Tax => self
                .base_tax_key
                .as_deref()
                .and_then(|key| taxes.iter().find(|tax| tax.key == key))
                .map_or(0.0, |tax| tax.amount(subtotal, pricing.version)),
        };
        let gross = base * self.rate / PERCENT;
        match self.deduction(pricing) {
            // The error of the difference comes from the two large operands,
            // not from the small net: the rounding is told their size (an
            // explicit comparison, never a max function).
            Some(deduction) => {
                let magnitude = if deduction.abs() > gross.abs() {
                    deduction.abs()
                } else {
                    gross.abs()
                };
                pricing
                    .version
                    .round_near((gross - deduction).max(0.0), magnitude)
            }
            None => pricing.version.round(gross),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InvoiceTotals {
    pub subtotal: f64,
    pub taxes_total: f64,
    pub total: f64,
    pub total_in_rate_currency: f64,
    pub withholdings_total: f64,
    pub amount_due: f64,
    pub amount_due_in_rate_currency: f64,
}

impl InvoiceTotals {
    pub fn of(
        items: &[InvoiceItem],
        taxes: &[InvoiceTax],
        withholdings: &[InvoiceWithholding],
        pricing: Pricing,
    ) -> Self {
        let exchange_rate = pricing.exchange_rate;
        let version = pricing.version;
        let subtotal = version.round(
            items
                .iter()
                .fold(0.0, |acc, item| acc + item.subtotal(version)),
        );
        let taxes_total = version.round(
            taxes
                .iter()
                .fold(0.0, |acc, tax| acc + tax.amount(subtotal, version)),
        );
        let total = version.round(subtotal + taxes_total);
        let withholdings_total =
            version.round(withholdings.iter().fold(0.0, |acc, withholding| {
                acc + withholding.amount(subtotal, taxes_total, taxes, pricing)
            }));
        let amount_due = version.round(total - withholdings_total);
        Self {
            subtotal,
            taxes_total,
            total,
            total_in_rate_currency: version.round(total / exchange_rate),
            withholdings_total,
            amount_due,
            amount_due_in_rate_currency: version.round(amount_due / exchange_rate),
        }
    }
}

/// Payment state of an invoice. The wire and storage values are the Spanish
/// upper-case words the business uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InvoiceStatus {
    #[default]
    Pending,
    Paid,
    Voided,
}

impl InvoiceStatus {
    pub const ALL: [Self; 3] = [Self::Pending, Self::Paid, Self::Voided];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "PENDIENTE",
            Self::Paid => "PAGADA",
            Self::Voided => "ANULADA",
        }
    }

    /// Exact match on the stored value; anything else is rejected.
    pub fn parse(value: &str) -> DomainResult<Self> {
        Self::ALL
            .into_iter()
            .find(|status| status.as_str() == value)
            .ok_or(Failure::new(ErrorCode::InvoiceStatusInvalid))
    }
}

/// Who triggered the email of an invoice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailMode {
    Manual,
    Automatic,
}

impl EmailMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Automatic => "automatic",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "manual" => Some(Self::Manual),
            "automatic" => Some(Self::Automatic),
            _ => None,
        }
    }
}

/// Outcome of emailing an invoice to the client's billing address. A failed
/// attempt leaves `emailed_at` empty and the reason in `error`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InvoiceEmail {
    pub emailed_at: Option<DateTime<Utc>>,
    pub emailed_to: Option<String>,
    pub mode: Option<EmailMode>,
    pub error: Option<String>,
    /// The mail sender it went out through; `None` for the server's own
    /// SMTP (or when that sender was deleted since).
    pub sender_id: Option<i64>,
    /// The mail template it was sent with; `None` for the generic text (or
    /// when that template was deleted since).
    pub template_id: Option<i64>,
    /// Read side only (never written through [`InvoiceEmail`]): when the
    /// last attempt to send started. Cleared once the outcome is known for
    /// sure; kept when the message may have left without being recorded.
    pub attempt_started_at: Option<DateTime<Utc>>,
    /// Read side only: when the claim of the send in progress lapses.
    pub claim_until: Option<DateTime<Utc>>,
}

impl InvoiceEmail {
    /// A previous attempt may have been delivered without anyone recording
    /// it: not emailed, an attempt marker left behind and no send under way
    /// at `now`.
    pub fn is_unconfirmed(&self, now: DateTime<Utc>) -> bool {
        self.emailed_at.is_none()
            && self.attempt_started_at.is_some()
            && self.claim_until.is_none_or(|until| until < now)
    }
}

/// Which side of the business an invoice belongs to: `issued` invoices are
/// receivables (Cobrar), `received` invoices are payables (Pagar).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InvoiceDirection {
    #[default]
    Issued,
    Received,
}

impl InvoiceDirection {
    pub const ALL: [Self; 2] = [Self::Issued, Self::Received];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Issued => "issued",
            Self::Received => "received",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|direction| direction.as_str() == value)
    }
}

/// The bank movement that settled an invoice (the latest linked one).
#[derive(Debug, Clone, PartialEq)]
pub struct InvoicePayment {
    /// Day the movement was booked.
    pub date: NaiveDate,
    /// The bank's reference of the movement, when it has one.
    pub reference: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Invoice {
    pub id: i64,
    pub direction: InvoiceDirection,
    pub invoice_number: String,
    /// The supplier's own invoice number: payment notes only (`None` on
    /// collection notes).
    pub supplier_reference: Option<String>,
    /// Whether the number comes from the fiscal sequence. Only collection
    /// notes (issued) can be non-fiscal; payment notes are always fiscal.
    pub fiscal: bool,
    pub date: NaiveDate,
    pub client_id: i64,
    pub notes: String,
    pub currency_code: String,
    pub currency_symbol: String,
    pub exchange_rate: f64,
    /// `bcv`, `frankfurter` or `binance_p2p` when the rate was suggested.
    pub exchange_rate_source: Option<String>,
    pub rate_currency_code: String,
    pub rate_currency_symbol: String,
    /// What the item prices were fixed in; see `AmountsIn`.
    pub amounts_in: AmountsIn,
    /// Whether the note PDF goes in its email, besides the attachments
    /// marked to be emailed.
    pub attach_pdf: bool,
    /// Which rounding rule computes every amount of this invoice. Set when it
    /// is created or edited; nothing else changes it.
    pub amounts_version: AmountsVersion,
    pub status: InvoiceStatus,
    pub items: Vec<InvoiceItem>,
    pub taxes: Vec<InvoiceTax>,
    pub withholdings: Vec<InvoiceWithholding>,
}

impl Invoice {
    pub fn totals(&self) -> InvoiceTotals {
        InvoiceTotals::of(&self.items, &self.taxes, &self.withholdings, self.pricing())
    }

    pub fn pricing(&self) -> Pricing<'_> {
        Pricing::new(
            &self.currency_code,
            &self.rate_currency_code,
            self.exchange_rate,
            self.amounts_version,
        )
    }

    pub fn withholding_amount(
        &self,
        withholding: &InvoiceWithholding,
        totals: &InvoiceTotals,
    ) -> f64 {
        withholding.amount(
            totals.subtotal,
            totals.taxes_total,
            &self.taxes,
            self.pricing(),
        )
    }

    pub fn subtrahend_converted(&self, withholding: &InvoiceWithholding) -> Option<f64> {
        withholding.subtrahend_converted(self.pricing())
    }

    /// The subtotal of one line, with this invoice's rounding version.
    pub fn item_subtotal(&self, item: &InvoiceItem) -> f64 {
        item.subtotal(self.amounts_version)
    }

    /// The amount of one tax line, with this invoice's rounding version.
    pub fn tax_amount(&self, tax: &InvoiceTax, totals: &InvoiceTotals) -> f64 {
        tax.amount(totals.subtotal, self.amounts_version)
    }

    pub fn needs_exchange_rate(&self) -> bool {
        needs_exchange_rate(&self.currency_code, &self.rate_currency_code)
    }

    pub fn total_in(&self, code: &str) -> Option<f64> {
        let totals = self.totals();
        if self.currency_code.eq_ignore_ascii_case(code) {
            Some(totals.amount_due)
        } else if self.rate_currency_code.eq_ignore_ascii_case(code) {
            Some(totals.amount_due_in_rate_currency)
        } else {
            None
        }
    }
}

pub fn needs_exchange_rate(currency_code: &str, rate_currency_code: &str) -> bool {
    !currency_code.eq_ignore_ascii_case(rate_currency_code)
}

#[derive(Debug, Clone, PartialEq)]
pub struct CurrencyAmount {
    pub code: String,
    pub symbol: String,
    pub amount: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DisplayTotals {
    pub converted: f64,
    pub others: Vec<CurrencyAmount>,
}

impl DisplayTotals {
    pub fn of<'a>(invoices: impl IntoIterator<Item = &'a Invoice>, code: &str) -> Self {
        let mut totals = Self::default();
        for invoice in invoices {
            match invoice.total_in(code) {
                Some(amount) => totals.converted = round_sum(totals.converted + amount),
                None => {
                    let key = invoice.currency_code.trim().to_uppercase();
                    let total = invoice.totals().amount_due;
                    match totals.others.iter_mut().find(|other| other.code == key) {
                        Some(other) => other.amount = round_sum(other.amount + total),
                        None => totals.others.push(CurrencyAmount {
                            code: key,
                            symbol: invoice.currency_symbol.clone(),
                            amount: total,
                        }),
                    }
                }
            }
        }
        totals.others.sort_by(|a, b| a.code.cmp(&b.code));
        totals
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct InvoiceItemInput {
    pub description: String,
    pub quantity: f64,
    pub unit_price: f64,
    /// The price in the base currency: required for `AmountsIn::Base` notes
    /// (the server then derives `unit_price` from it) and dropped otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_unit_price: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct InvoiceTaxInput {
    pub tax_id: Option<i64>,
    /// Document-local key; the server assigns `t1`, `t2`... when missing.
    pub key: Option<String>,
    pub name: String,
    pub rate: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct InvoiceWithholdingInput {
    pub withholding_id: Option<i64>,
    pub name: String,
    pub rate: f64,
    pub base: WithholdingBase,
    /// Required when `base` is `tax`: the `key` of one of the document's taxes.
    pub base_tax_key: Option<String>,
    pub subtrahend: Option<f64>,
    pub subtrahend_currency_code: Option<String>,
    pub subtrahend_currency_symbol: Option<String>,
    /// `None` infers it from `subtrahend` (fixed when sent, else none), for
    /// clients and stored templates that predate the kind.
    pub subtrahend_kind: Option<SubtrahendKind>,
    /// Required (finite, greater than 0) for `tax_unit_factor`.
    pub subtrahend_factor: Option<f64>,
    /// Set by the server only: the U.T. on the issue date. Whatever a client
    /// sends is overwritten, and a `tax_unit_factor` subtrahend is always
    /// computed from it, never taken from `subtrahend`.
    pub tax_unit_value: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct InvoiceInput {
    pub direction: InvoiceDirection,
    /// Ignored: the server numbers every note; kept so older clients that
    /// still send it keep working.
    pub invoice_number: String,
    /// The supplier's invoice number: required for payment notes, ignored
    /// for collection notes.
    pub supplier_reference: String,
    /// Collection notes only (`None` means fiscal); ignored for payment notes.
    pub fiscal: Option<bool>,
    /// What the item prices are written in (default: the invoice currency).
    pub amounts_in: AmountsIn,
    /// Whether the PDF goes in the note's email. `None` is `true` on create
    /// and keeps the stored value on update.
    pub attach_pdf: Option<bool>,
    pub date: String,
    pub client_id: i64,
    pub notes: String,
    pub currency_code: String,
    pub currency_symbol: String,
    pub exchange_rate: f64,
    /// Optional: the source code of the suggested quote the rate came from.
    pub exchange_rate_source: Option<String>,
    pub rate_currency_code: String,
    pub rate_currency_symbol: String,
    pub items: Vec<InvoiceItemInput>,
    pub taxes: Vec<InvoiceTaxInput>,
    pub withholdings: Vec<InvoiceWithholdingInput>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceDraft {
    pub direction: InvoiceDirection,
    /// Empty until the repository assigns it.
    pub invoice_number: String,
    /// Payment notes only: trimmed and non-empty.
    pub supplier_reference: Option<String>,
    pub fiscal: bool,
    pub amounts_in: AmountsIn,
    pub attach_pdf: bool,
    /// The rounding rule the stored amounts and the amounts it will show are
    /// computed with: always `AmountsVersion::CURRENT`, whatever the client
    /// sent, because saving a draft (a creation or an edit) recomputes the
    /// document.
    pub amounts_version: AmountsVersion,
    pub date: NaiveDate,
    pub client_id: i64,
    pub notes: String,
    pub currency_code: String,
    pub currency_symbol: String,
    pub exchange_rate: f64,
    pub exchange_rate_source: Option<String>,
    pub rate_currency_code: String,
    pub rate_currency_symbol: String,
    pub items: Vec<InvoiceItem>,
    pub taxes: Vec<InvoiceTax>,
    pub withholdings: Vec<InvoiceWithholding>,
    /// The recurring template that generates this invoice, if any.
    pub recurring_invoice_id: Option<i64>,
}

impl InvoiceDraft {
    pub fn totals(&self) -> InvoiceTotals {
        InvoiceTotals::of(
            &self.items,
            &self.taxes,
            &self.withholdings,
            Pricing::new(
                &self.currency_code,
                &self.rate_currency_code,
                self.exchange_rate,
                self.amounts_version,
            ),
        )
    }
}

/// The non-blank items of a note. With `AmountsIn::Base` each unit price is
/// derived from its base price (a missing one is
/// `invoice.base_price_required`, a negative or non-finite one
/// `invoice.unit_price_invalid`) and whatever `unit_price` was sent is
/// ignored; otherwise the base price is dropped.
pub fn billable_items(
    items: &[InvoiceItemInput],
    amounts_in: AmountsIn,
    exchange_rate: f64,
    version: AmountsVersion,
) -> DomainResult<Vec<InvoiceItem>> {
    items
        .iter()
        .filter(|item| !item.description.trim().is_empty())
        .map(|item| {
            let description = item.description.trim();
            let mut row = InvoiceItem::new(description, item.quantity, item.unit_price);
            if amounts_in == AmountsIn::Base {
                let base = item.base_unit_price.ok_or_else(|| {
                    Failure::new(ErrorCode::InvoiceBasePriceRequired)
                        .with(ErrorParam::Description, description)
                })?;
                let base = Some(base)
                    .filter(|price| price.is_finite() && *price >= 0.0)
                    .ok_or_else(|| {
                        Failure::new(ErrorCode::InvoiceUnitPriceInvalid)
                            .with(ErrorParam::Description, description)
                    })?;
                row.base_unit_price = Some(base);
                row.unit_price = convert_base_price(base, exchange_rate, version);
            }
            Ok(row)
        })
        .collect()
}

const MAX_TAX_KEY_LEN: usize = 64;

/// The document-local key of every tax line: the client's (trimmed) when
/// sent, else the first free `t<position>`. Keys must be unique.
fn tax_keys(taxes: &[InvoiceTaxInput]) -> DomainResult<Vec<String>> {
    let sent: Vec<Option<&str>> = taxes
        .iter()
        .map(|tax| {
            tax.key
                .as_deref()
                .map(str::trim)
                .filter(|key| !key.is_empty())
        })
        .collect();
    let mut used = HashSet::new();
    for (tax, key) in taxes.iter().zip(&sent) {
        if let Some(key) = key
            && (key.chars().count() > MAX_TAX_KEY_LEN || !used.insert(key.to_string()))
        {
            return Err(
                Failure::new(ErrorCode::InvoiceTaxKeyInvalid).with(ErrorParam::Name, &tax.name)
            );
        }
    }
    let mut keys = Vec::with_capacity(taxes.len());
    for (position, key) in sent.iter().enumerate() {
        let key = match key {
            Some(key) => key.to_string(),
            None => {
                let mut number = position + 1;
                while used.contains(&format!("t{number}")) {
                    number += 1;
                }
                let key = format!("t{number}");
                used.insert(key.clone());
                key
            }
        };
        keys.push(key);
    }
    Ok(keys)
}

fn currency_pair(code: &str, symbol: &str) -> (String, String) {
    let code = code.trim().to_uppercase();
    let symbol = symbol.trim();
    let symbol = if symbol.is_empty() {
        code.clone()
    } else {
        symbol.to_string()
    };
    (code, symbol)
}

impl InvoiceInput {
    pub fn prepare(self, client_belongs_to_account: bool) -> DomainResult<InvoiceDraft> {
        // Saving recomputes the document, so it always takes the current
        // rounding rule; nothing the client sent can choose another.
        let version = AmountsVersion::CURRENT;
        let issued = self.direction == InvoiceDirection::Issued;
        let supplier_reference = self.supplier_reference.trim().to_string();
        let fiscal = !issued || self.fiscal.unwrap_or(true);
        let notes = self.notes.trim().to_string();
        if !issued && supplier_reference.is_empty() {
            return Err(ErrorCode::SupplierReferenceRequired.into());
        }
        let date = parse_date(&self.date).ok_or(Failure::new(ErrorCode::InvoiceDateInvalid))?;
        if self.client_id <= 0 || !client_belongs_to_account {
            return Err(ErrorCode::InvoiceClientInvalid.into());
        }
        let (currency_code, currency_symbol) =
            currency_pair(&self.currency_code, &self.currency_symbol);
        if currency_code.is_empty() {
            return Err(ErrorCode::InvoiceCurrencyRequired.into());
        }
        let (rate_currency_code, rate_currency_symbol) =
            currency_pair(&self.rate_currency_code, &self.rate_currency_symbol);
        if rate_currency_code.is_empty() {
            return Err(ErrorCode::InvoiceRateCurrencyRequired.into());
        }
        let exchange_rate = if needs_exchange_rate(&currency_code, &rate_currency_code) {
            self.exchange_rate
        } else {
            SAME_CURRENCY_RATE
        };
        if !exchange_rate.is_finite() || exchange_rate <= 0.0 {
            return Err(ErrorCode::InvoiceExchangeRateInvalid.into());
        }
        if self.amounts_in == AmountsIn::Base
            && !needs_exchange_rate(&currency_code, &rate_currency_code)
        {
            return Err(ErrorCode::InvoiceBaseCurrencySame.into());
        }
        let exchange_rate_source = match self.exchange_rate_source.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(code) => Some(
                RateSource::from_api_code(code)
                    .ok_or(ErrorCode::InvoiceExchangeRateInvalid)?
                    .api_code()
                    .to_string(),
            ),
        }
        .filter(|_| needs_exchange_rate(&currency_code, &rate_currency_code));
        if let Some(bad) = self
            .taxes
            .iter()
            .find(|tax| tax.name.trim().is_empty() || !is_valid_tax_rate(tax.rate))
        {
            return Err(
                Failure::new(ErrorCode::InvoiceTaxInvalid).with(ErrorParam::Name, &bad.name)
            );
        }
        let tax_keys = tax_keys(&self.taxes)?;
        let mut base_tax_keys = Vec::with_capacity(self.withholdings.len());
        let mut subtrahends = Vec::with_capacity(self.withholdings.len());
        for withholding in &self.withholdings {
            let invalid = || {
                Failure::new(ErrorCode::InvoiceWithholdingInvalid)
                    .with(ErrorParam::Name, &withholding.name)
            };
            if withholding.name.trim().is_empty() || !is_valid_tax_rate(withholding.rate) {
                return Err(invalid());
            }
            base_tax_keys.push(match withholding.base {
                WithholdingBase::Tax => {
                    let key = withholding
                        .base_tax_key
                        .as_deref()
                        .map(str::trim)
                        .filter(|key| tax_keys.iter().any(|tax_key| tax_key == key))
                        .ok_or_else(|| {
                            Failure::new(ErrorCode::InvoiceWithholdingBaseTaxInvalid)
                                .with(ErrorParam::Name, &withholding.name)
                        })?;
                    Some(key.to_string())
                }
                WithholdingBase::Subtotal | WithholdingBase::Taxes => None,
            });
            subtrahends.push(
                match SubtrahendKind::infer(withholding.subtrahend_kind, withholding.subtrahend) {
                    SubtrahendKind::None => {
                        (SubtrahendKind::None, SubtrahendParts::default(), None)
                    }
                    SubtrahendKind::Fixed => {
                        let parts = resolve_subtrahend(
                            withholding.subtrahend,
                            withholding.subtrahend_currency_code.as_deref(),
                            withholding.subtrahend_currency_symbol.as_deref(),
                        )
                        .map_err(|fault| match fault {
                            SubtrahendFault::Invalid | SubtrahendFault::CurrencyRequired => {
                                invalid()
                            }
                        })?;
                        let kind = if parts.amount.is_some() {
                            SubtrahendKind::Fixed
                        } else {
                            SubtrahendKind::None
                        };
                        (kind, parts, None)
                    }
                    SubtrahendKind::TaxUnitFactor => {
                        let factor = withholding
                            .subtrahend_factor
                            .filter(|factor| is_valid_factor(*factor))
                            .ok_or_else(invalid)?;
                        // The U.T. is resolved by the application on the issue
                        // date; a template is validated before there is one.
                        let unit = withholding
                            .tax_unit_value
                            .filter(|value| is_valid_factor(*value));
                        let parts = match unit
                            .map(|unit| {
                                tax_unit_subtrahend(unit, withholding.rate, factor, version)
                            })
                            .and_then(|amount| normalize_subtrahend(Some(amount)))
                        {
                            Some(amount) => SubtrahendParts {
                                amount: Some(amount),
                                currency_code: Some(TAX_UNIT_CURRENCY_CODE.to_string()),
                                currency_symbol: Some(TAX_UNIT_CURRENCY_SYMBOL.to_string()),
                            },
                            None => SubtrahendParts::default(),
                        };
                        (SubtrahendKind::TaxUnitFactor, parts, Some((factor, unit)))
                    }
                },
            );
        }
        let pricing = Pricing::new(&currency_code, &rate_currency_code, exchange_rate, version);
        for (withholding, (kind, subtrahend, _)) in self.withholdings.iter().zip(&subtrahends) {
            let code = match (&subtrahend.currency_code, kind) {
                (Some(code), _) => Some(code.as_str()),
                (None, SubtrahendKind::TaxUnitFactor) => Some(TAX_UNIT_CURRENCY_CODE),
                (None, _) => None,
            };
            if let Some(code) = code
                && pricing.subtrahend_in_currency(0.0, code).is_none()
            {
                return Err(
                    Failure::new(ErrorCode::InvoiceSubtrahendCurrencyUnavailable)
                        .with(ErrorParam::Name, &withholding.name)
                        .with(ErrorParam::Currency, code),
                );
            }
        }
        let items = billable_items(&self.items, self.amounts_in, exchange_rate, version)?;
        if items.is_empty() {
            return Err(ErrorCode::InvoiceItemsRequired.into());
        }
        if let Some(bad) = items
            .iter()
            .find(|item| !item.quantity.is_finite() || item.quantity <= 0.0)
        {
            return Err(Failure::new(ErrorCode::InvoiceQuantityInvalid)
                .with(ErrorParam::Description, &bad.description));
        }
        if let Some(bad) = items
            .iter()
            .find(|item| !item.unit_price.is_finite() || item.unit_price < 0.0)
        {
            return Err(Failure::new(ErrorCode::InvoiceUnitPriceInvalid)
                .with(ErrorParam::Description, &bad.description));
        }
        let taxes = self
            .taxes
            .into_iter()
            .zip(tax_keys)
            .map(|(tax, key)| InvoiceTax::new(tax.tax_id, tax.name, tax.rate).with_key(key))
            .collect();
        let withholdings = self
            .withholdings
            .into_iter()
            .zip(subtrahends)
            .zip(base_tax_keys)
            .map(
                |((withholding, (kind, subtrahend, tax_unit)), base_tax_key)| {
                    let mut row = InvoiceWithholding::new(
                        withholding.withholding_id,
                        withholding.name,
                        withholding.rate,
                        withholding.base,
                    );
                    row.base_tax_key = base_tax_key;
                    row.subtrahend = subtrahend.amount;
                    row.subtrahend_currency_code = subtrahend.currency_code;
                    row.subtrahend_currency_symbol = subtrahend.currency_symbol;
                    row.subtrahend_kind = kind;
                    if let Some((factor, unit)) = tax_unit {
                        row.subtrahend_factor = Some(factor);
                        row.tax_unit_value = unit;
                    }
                    row
                },
            )
            .collect();
        Ok(InvoiceDraft {
            direction: self.direction,
            invoice_number: String::new(),
            supplier_reference: (!issued).then_some(supplier_reference),
            fiscal,
            amounts_in: self.amounts_in,
            attach_pdf: self.attach_pdf.unwrap_or(true),
            amounts_version: version,
            date,
            client_id: self.client_id,
            notes,
            currency_code,
            currency_symbol,
            exchange_rate,
            exchange_rate_source,
            rate_currency_code,
            rate_currency_symbol,
            items,
            taxes,
            withholdings,
            recurring_invoice_id: None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct InvoiceFilter {
    pub direction: InvoiceDirection,
    pub number: Option<String>,
    pub client_document: Option<String>,
    pub date_from: Option<NaiveDate>,
    pub date_to: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct InvoiceFilterInput {
    pub direction: InvoiceDirection,
    pub number: String,
    pub client_document: String,
    pub date_from: String,
    pub date_to: String,
}

fn non_empty(value: String) -> Option<String> {
    if value.is_empty() { None } else { Some(value) }
}

fn optional_date(value: &str, invalid: ErrorCode) -> DomainResult<Option<NaiveDate>> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    parse_date(value).map(Some).ok_or(Failure::new(invalid))
}

impl InvoiceFilterInput {
    pub fn prepare(&self) -> DomainResult<InvoiceFilter> {
        let date_from = optional_date(&self.date_from, ErrorCode::InvoiceFilterDateFromInvalid)?;
        let date_to = optional_date(&self.date_to, ErrorCode::InvoiceFilterDateToInvalid)?;
        if let (Some(from), Some(to)) = (date_from, date_to)
            && from > to
        {
            return Err(ErrorCode::InvoiceFilterDateRangeInvalid.into());
        }
        Ok(InvoiceFilter {
            direction: self.direction,
            number: non_empty(self.number.trim().to_string()),
            client_document: non_empty(normalize_document(&self.client_document)),
            date_from,
            date_to,
        })
    }
}

/// Prefix of the non-fiscal sequence, which keeps it from ever clashing with
/// the fiscal one.
pub const NON_FISCAL_PREFIX: &str = "NF-";

/// The number of a note: `000001` in the fiscal sequence (collection and
/// payment notes alike), `NF-000001` in the non-fiscal one of collection
/// notes (wider once past 999999).
pub fn format_invoice_number(fiscal: bool, sequence: i64) -> String {
    if fiscal {
        format!("{sequence:06}")
    } else {
        format!("{NON_FISCAL_PREFIX}{sequence:06}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule the fixtures of this module were written with.
    fn round_money(value: f64) -> f64 {
        AmountsVersion::V1.round(value)
    }

    fn invoice(
        currency: (&str, &str),
        rate: f64,
        rate_currency: &str,
        items: Vec<InvoiceItem>,
        taxes: Vec<InvoiceTax>,
    ) -> Invoice {
        Invoice {
            id: 1,
            direction: InvoiceDirection::Issued,
            invoice_number: "000001".into(),
            supplier_reference: None,
            fiscal: true,
            date: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
            client_id: 1,
            notes: String::new(),
            currency_code: currency.0.into(),
            currency_symbol: currency.1.into(),
            exchange_rate: rate,
            exchange_rate_source: None,
            rate_currency_code: rate_currency.into(),
            rate_currency_symbol: rate_currency.into(),
            amounts_in: AmountsIn::Invoice,
            attach_pdf: true,
            amounts_version: AmountsVersion::V1,
            status: InvoiceStatus::default(),
            items,
            taxes,
            withholdings: vec![],
        }
    }

    fn priced(currency: (&str, &str), rate: f64, rate_currency: &str, price: f64) -> Invoice {
        invoice(
            currency,
            rate,
            rate_currency,
            vec![InvoiceItem::new("x", 1.0, price)],
            vec![],
        )
    }

    fn amount(value: f64) -> String {
        format!("{:.2}", round_money(value))
    }

    #[test]
    fn totals_apply_taxes_on_subtotal_and_convert_to_base() {
        let invoice = invoice(
            ("USD", "$"),
            1.0 / 40.0,
            "VES",
            vec![
                InvoiceItem::new("a", 2.0, 50.0),
                InvoiceItem::new("b", 1.0, 100.0),
            ],
            vec![
                InvoiceTax::new(Some(1), "IVA", 16.0),
                InvoiceTax::new(None, "Otro", 1.5),
            ],
        );
        let totals = invoice.totals();
        assert_eq!(totals.subtotal, 200.0);
        assert!((totals.taxes_total - 35.0).abs() < 1e-9);
        assert!((totals.total - 235.0).abs() < 1e-9);
        assert!((totals.total_in_rate_currency - 9400.0).abs() < 1e-9);
        assert!(invoice.needs_exchange_rate());
        assert!(
            !Invoice {
                rate_currency_code: "usd".into(),
                ..invoice.clone()
            }
            .needs_exchange_rate()
        );
    }

    #[test]
    fn rate_is_invoice_units_per_one_reference_unit() {
        let bolivars = priced(("VES", "Bs"), 36.5, "USD", 3650.0);
        assert_eq!(bolivars.totals().total_in_rate_currency, 100.0);
        assert_eq!(bolivars.total_in("USD"), Some(100.0));
        let euros = priced(("EUR", "€"), 0.92, "USD", 92.0);
        assert_eq!(euros.total_in("usd"), Some(100.0));
    }

    #[test]
    fn total_in_is_only_known_for_the_invoice_or_rate_currency() {
        let usd_in_ves = priced(("USD", "$"), 1.0 / 40.0, "VES", 10.0);
        assert_eq!(usd_in_ves.total_in("usd"), Some(10.0));
        assert_eq!(usd_in_ves.total_in("VES"), Some(400.0));
        assert_eq!(usd_in_ves.total_in("EUR"), None);
    }

    #[test]
    fn display_totals_convert_what_is_known_and_keep_the_rest_apart() {
        let invoices = [
            priced(("VES", "Bs"), 1.0, "VES", 100.0),
            priced(("USD", "$"), 1.0 / 40.0, "VES", 10.0),
            priced(("EUR", "€"), 1.0 / 45.0, "VES", 2.0),
            priced(("EUR", "€"), 1.0 / 45.0, "VES", 3.0),
        ];
        assert_eq!(
            DisplayTotals::of(&invoices, "VES"),
            DisplayTotals {
                converted: 100.0 + 400.0 + 90.0 + 135.0,
                others: vec![],
            }
        );
        assert_eq!(
            DisplayTotals::of(&invoices, "USD"),
            DisplayTotals {
                converted: 10.0,
                others: vec![
                    CurrencyAmount {
                        code: "EUR".into(),
                        symbol: "€".into(),
                        amount: 5.0,
                    },
                    CurrencyAmount {
                        code: "VES".into(),
                        symbol: "Bs".into(),
                        amount: 100.0,
                    },
                ],
            }
        );
        assert_eq!(DisplayTotals::of(&[], "USD"), DisplayTotals::default());
    }

    #[test]
    fn display_totals_ignore_code_case_and_round_like_the_list() {
        let invoices = [
            priced(("EUR", "€"), 1.0 / 1.1, "USD", 10.0),
            priced(("eur", "€"), 1.0 / 45.0, "VES", 2.0),
            priced(("VES", "Bs"), 1.0, "VES", 100.0),
            priced(("USD", "$"), 1.0, "usd", 3.333),
        ];
        let others = |totals: &DisplayTotals| -> Vec<(String, f64)> {
            totals
                .others
                .iter()
                .map(|other| (other.code.clone(), other.amount))
                .collect()
        };
        let usd = DisplayTotals::of(&invoices, "usd");
        assert_eq!(usd.converted, 14.33);
        assert_eq!(
            others(&usd),
            vec![("EUR".into(), 2.0), ("VES".into(), 100.0)]
        );
        let eur = DisplayTotals::of(&invoices, "EUR");
        assert_eq!(eur.converted, 12.0);
        assert_eq!(
            others(&eur),
            vec![("USD".into(), 3.33), ("VES".into(), 100.0)]
        );
        let ves = DisplayTotals::of(&invoices, "VES");
        assert_eq!(ves.converted, 190.0);
        assert_eq!(
            others(&ves),
            vec![("EUR".into(), 10.0), ("USD".into(), 3.33)]
        );

        let fx = [
            priced(("USD", "$"), 1.0 / 36.555, "VES", 1.01),
            priced(("USD", "$"), 1.0 / 36.555, "VES", 1.01),
        ];
        let listed: f64 = fx
            .iter()
            .map(|invoice| invoice.total_in("VES").unwrap())
            .sum();
        assert_eq!(DisplayTotals::of(&fx, "VES").converted, round_money(listed));
    }

    #[test]
    fn printed_lines_add_up_to_printed_total() {
        let invoice = invoice(
            ("USD", "$"),
            1.0 / 36.5,
            "VES",
            vec![InvoiceItem::new("x", 1.0, 10.03)],
            vec![
                InvoiceTax::new(None, "IVA", 16.0),
                InvoiceTax::new(None, "IGTF", 3.0),
            ],
        );
        let totals = invoice.totals();
        let lines: Vec<String> = invoice
            .taxes
            .iter()
            .map(|tax| amount(tax.amount(totals.subtotal, AmountsVersion::V1)))
            .collect();
        assert_eq!(
            (amount(totals.subtotal), lines),
            (
                "10.03".to_string(),
                vec!["1.60".to_string(), "0.30".to_string()]
            )
        );
        assert_eq!(amount(totals.total), "11.93");
        assert_eq!(amount(totals.total_in_rate_currency), amount(11.93 * 36.5));
        assert_eq!(
            InvoiceItem::new("y", 0.333, 10.0).subtotal(AmountsVersion::V1),
            3.33
        );
    }

    #[test]
    fn empty_invoice_totals_are_positive_zero() {
        let totals = InvoiceTotals::of(
            &[],
            &[],
            &[],
            Pricing::new("USD", "USD", 1.0, AmountsVersion::V1),
        );
        assert_eq!(format!("{:.2}", totals.subtotal), "0.00");
        assert_eq!(format!("{:.2}", totals.taxes_total), "0.00");
        assert_eq!(format!("{:.2}", totals.total_in_rate_currency), "0.00");
    }

    fn withheld(
        currency: (&str, &str),
        rate: f64,
        rate_currency: &str,
        withholdings: Vec<InvoiceWithholding>,
    ) -> Invoice {
        Invoice {
            withholdings,
            ..invoice(
                currency,
                rate,
                rate_currency,
                vec![InvoiceItem::new("x", 1.0, 200.0)],
                vec![InvoiceTax::new(None, "IVA", 16.0)],
            )
        }
    }

    #[test]
    fn withholdings_apply_on_subtotal_or_on_taxes_and_reduce_the_amount_due() {
        let totals = withheld(
            ("USD", "$"),
            1.0 / 40.0,
            "VES",
            vec![
                InvoiceWithholding::new(Some(1), "Ret. IVA", 75.0, WithholdingBase::Taxes),
                InvoiceWithholding::new(None, "Ret. ISLR", 2.0, WithholdingBase::Subtotal),
            ],
        )
        .totals();
        assert_eq!(totals.subtotal, 200.0);
        assert_eq!(totals.taxes_total, 32.0);
        assert_eq!(totals.total, 232.0);
        assert_eq!(totals.withholdings_total, 28.0);
        assert_eq!(totals.amount_due, 204.0);
        assert_eq!(totals.total_in_rate_currency, 9280.0);
        assert_eq!(totals.amount_due_in_rate_currency, 8160.0);
    }

    #[test]
    fn withholding_amount_uses_its_base_and_rounds_like_taxes() {
        let on_taxes = InvoiceWithholding::new(None, "A", 33.333, WithholdingBase::Taxes);
        let on_subtotal = InvoiceWithholding::new(None, "B", 33.333, WithholdingBase::Subtotal);
        let pricing = Pricing::new("USD", "USD", 1.0, AmountsVersion::V1);
        assert_eq!(on_taxes.amount(100.0, 16.0, &[], pricing), 5.33);
        assert_eq!(on_subtotal.amount(100.0, 16.0, &[], pricing), 33.33);
    }

    fn with_subtrahend(subtrahend: f64, rate: f64) -> InvoiceWithholding {
        in_currency(subtrahend, rate, "VES", "Bs")
    }

    fn in_currency(subtrahend: f64, rate: f64, code: &str, symbol: &str) -> InvoiceWithholding {
        InvoiceWithholding::new(None, "Ret. ISLR", rate, WithholdingBase::Subtotal).with_subtrahend(
            Some(subtrahend),
            code,
            symbol,
        )
    }

    fn single(
        currency: (&str, &str),
        rate: f64,
        rate_currency: &str,
        w: InvoiceWithholding,
    ) -> Invoice {
        Invoice {
            withholdings: vec![w],
            ..priced(currency, rate, rate_currency, 1000.0)
        }
    }

    #[test]
    fn subtrahend_in_a_ves_invoice_is_taken_as_is() {
        let invoice = single(("VES", "Bs"), 36.5, "USD", with_subtrahend(400.0, 3.0));
        assert_eq!(
            invoice.subtrahend_converted(&invoice.withholdings[0]),
            Some(400.0)
        );
        let totals = invoice.totals();
        assert_eq!(totals.withholdings_total, 0.0);
        assert_eq!(totals.amount_due, 1000.0);
        let invoice = single(("VES", "Bs"), 36.5, "USD", with_subtrahend(10.0, 3.0));
        assert_eq!(invoice.totals().withholdings_total, 20.0);
        assert_eq!(invoice.totals().amount_due, 980.0);
    }

    #[test]
    fn subtrahend_is_converted_with_the_invoice_rate_when_the_rate_currency_is_ves() {
        let invoice = single(("USD", "$"), 0.025, "VES", with_subtrahend(400.0, 3.0));
        let withholding = &invoice.withholdings[0];
        assert_eq!(invoice.subtrahend_converted(withholding), Some(10.0));
        let totals = invoice.totals();
        assert_eq!(invoice.withholding_amount(withholding, &totals), 20.0);
        assert_eq!(totals.withholdings_total, 20.0);
        assert_eq!(totals.amount_due, 980.0);
        let repriced = Invoice {
            exchange_rate: 0.02,
            ..invoice.clone()
        };
        let totals = repriced.totals();
        assert_eq!(repriced.subtrahend_converted(withholding), Some(8.0));
        assert_eq!(totals.withholdings_total, 22.0);
    }

    #[test]
    fn subtrahend_larger_than_the_withholding_leaves_zero() {
        let invoice = single(("USD", "$"), 0.025, "VES", with_subtrahend(5000.0, 3.0));
        let totals = invoice.totals();
        assert_eq!(
            invoice.withholding_amount(&invoice.withholdings[0], &totals),
            0.0
        );
        assert!(totals.withholdings_total.is_sign_positive());
        assert_eq!(totals.amount_due, 1000.0);
    }

    #[test]
    fn subtrahend_is_not_convertible_when_its_currency_is_neither_the_invoice_nor_the_rate_one() {
        let invoice = single(("USD", "$"), 0.9, "EUR", with_subtrahend(400.0, 3.0));
        assert_eq!(invoice.subtrahend_converted(&invoice.withholdings[0]), None);
        let plain = single(
            ("USD", "$"),
            0.9,
            "EUR",
            InvoiceWithholding::new(None, "Ret", 3.0, WithholdingBase::Subtotal),
        );
        assert_eq!(plain.subtrahend_converted(&plain.withholdings[0]), None);
        assert_eq!(plain.totals().withholdings_total, 30.0);
    }

    #[test]
    fn subtrahend_in_the_rate_currency_is_multiplied_by_the_rate() {
        let invoice = single(
            ("VES", "Bs"),
            40.0,
            "USD",
            in_currency(10.0, 3.0, "USD", "$"),
        );
        let invoice = Invoice {
            items: vec![InvoiceItem::new("x", 1.0, 100000.0)],
            taxes: vec![],
            ..invoice
        };
        let withholding = &invoice.withholdings[0];
        assert_eq!(invoice.subtrahend_converted(withholding), Some(400.0));
        assert_eq!(invoice.totals().withholdings_total, 2600.0);
    }

    #[test]
    fn subtrahend_in_the_invoice_currency_is_taken_as_is_whatever_it_is() {
        let invoice = single(("EUR", "E"), 1.1, "USD", in_currency(5.0, 3.0, "EUR", "E"));
        assert_eq!(
            invoice.subtrahend_converted(&invoice.withholdings[0]),
            Some(5.0)
        );
        assert_eq!(invoice.totals().withholdings_total, 25.0);
    }

    #[test]
    fn subtrahend_applies_before_the_single_final_rounding() {
        let invoice = single(("USD", "$"), 0.0333, "VES", with_subtrahend(1.0, 3.333));
        let totals = invoice.totals();
        let expected = round_money(1000.0 * 3.333 / 100.0 - 1.0 * 0.0333);
        assert_eq!(totals.withholdings_total, expected);
    }

    #[test]
    fn prepare_rejects_a_subtrahend_currency_the_invoice_cannot_convert_and_validates_it() {
        let with = |subtrahend: Option<f64>,
                    sub_code: Option<&str>,
                    currency: &str,
                    rate_currency: &str| InvoiceInput {
            currency_code: currency.into(),
            rate_currency_code: rate_currency.into(),
            exchange_rate: 36.5,
            withholdings: vec![InvoiceWithholdingInput {
                withholding_id: None,
                name: "Ret. ISLR".into(),
                rate: 3.0,
                base: WithholdingBase::Subtotal,
                base_tax_key: None,
                subtrahend,
                subtrahend_currency_code: sub_code.map(Into::into),
                subtrahend_currency_symbol: sub_code.map(|_| "S".into()),
                subtrahend_kind: None,
                subtrahend_factor: None,
                tax_unit_value: None,
            }],
            ..valid_input()
        };
        let failure = with(Some(400.0), Some("VES"), "USD", "EUR")
            .prepare(true)
            .unwrap_err();
        assert_eq!(
            failure.code,
            ErrorCode::InvoiceSubtrahendCurrencyUnavailable
        );
        assert_eq!(
            failure.params,
            vec![
                (ErrorParam::Name, "Ret. ISLR".to_string()),
                (ErrorParam::Currency, "VES".to_string())
            ]
        );
        assert!(
            with(Some(400.0), Some("VES"), "VES", "USD")
                .prepare(true)
                .is_ok()
        );
        assert!(
            with(Some(400.0), Some("usd"), "USD", "EUR")
                .prepare(true)
                .is_ok()
        );
        assert!(
            with(Some(400.0), Some("eur"), "USD", "EUR")
                .prepare(true)
                .is_ok()
        );
        assert!(
            with(Some(400.0), Some("ves"), "usd", "ves")
                .prepare(true)
                .is_ok()
        );
        assert!(with(None, Some("EUR"), "USD", "VES").prepare(true).is_ok());
        assert!(
            with(Some(0.0), Some("EUR"), "USD", "VES")
                .prepare(true)
                .is_ok()
        );
        for bad in [-1.0, f64::NAN] {
            assert_eq!(
                code(with(Some(bad), Some("VES"), "VES", "USD"), true),
                ErrorCode::InvoiceWithholdingInvalid
            );
        }
        assert_eq!(
            code(with(Some(5.0), None, "VES", "USD"), true),
            ErrorCode::InvoiceWithholdingInvalid
        );
        let draft = with(Some(0.0), Some("VES"), "VES", "USD")
            .prepare(true)
            .unwrap();
        assert_eq!(draft.withholdings[0].subtrahend, None);
        assert_eq!(draft.withholdings[0].subtrahend_currency_code, None);
        let draft = with(Some(5.0), Some(" eur "), "EUR", "USD")
            .prepare(true)
            .unwrap();
        assert_eq!(
            draft.withholdings[0].subtrahend_currency_code.as_deref(),
            Some("EUR")
        );
    }

    #[test]
    fn without_withholdings_the_amount_due_is_the_total() {
        let totals = withheld(("USD", "$"), 1.0 / 40.0, "VES", vec![]).totals();
        assert_eq!(totals.withholdings_total, 0.0);
        assert_eq!(totals.amount_due, totals.total);
        assert_eq!(
            totals.amount_due_in_rate_currency,
            totals.total_in_rate_currency
        );
    }

    #[test]
    fn balances_use_the_amount_due() {
        let invoices = [
            withheld(
                ("VES", "Bs"),
                1.0,
                "VES",
                vec![InvoiceWithholding::new(
                    None,
                    "Ret. IVA",
                    75.0,
                    WithholdingBase::Taxes,
                )],
            ),
            withheld(
                ("USD", "$"),
                0.025,
                "VES",
                vec![InvoiceWithholding::new(
                    None,
                    "Ret. ISLR",
                    10.0,
                    WithholdingBase::Subtotal,
                )],
            ),
            withheld(
                ("EUR", "€"),
                0.5,
                "USD",
                vec![InvoiceWithholding::new(
                    None,
                    "Ret. ISLR",
                    10.0,
                    WithholdingBase::Subtotal,
                )],
            ),
        ];
        assert_eq!(invoices[0].total_in("VES"), Some(208.0));
        assert_eq!(invoices[1].total_in("VES"), Some(212.0 / 0.025));
        assert_eq!(invoices[1].total_in("USD"), Some(212.0));
        let ves = DisplayTotals::of(&invoices, "VES");
        assert_eq!(ves.converted, 208.0 + 212.0 / 0.025);
        assert_eq!(
            ves.others,
            vec![CurrencyAmount {
                code: "EUR".into(),
                symbol: "€".into(),
                amount: 212.0,
            }]
        );
    }

    #[test]
    fn prepare_validates_withholdings_like_taxes() {
        let withheld = |name: &str, rate: f64| InvoiceInput {
            withholdings: vec![InvoiceWithholdingInput {
                withholding_id: None,
                name: name.into(),
                rate,
                base: WithholdingBase::Taxes,
                base_tax_key: None,
                subtrahend: None,
                subtrahend_currency_code: None,
                subtrahend_currency_symbol: None,
                subtrahend_kind: None,
                subtrahend_factor: None,
                tax_unit_value: None,
            }],
            ..valid_input()
        };
        assert_eq!(
            code(withheld(" ", 5.0), true),
            ErrorCode::InvoiceWithholdingInvalid
        );
        assert_eq!(
            code(withheld("R", 100.5), true),
            ErrorCode::InvoiceWithholdingInvalid
        );
        let draft = withheld("Ret", 75.0).prepare(true).unwrap();
        assert_eq!(draft.withholdings.len(), 1);
        assert_eq!(draft.withholdings[0].base, WithholdingBase::Taxes);
        assert!(valid_input().prepare(true).unwrap().withholdings.is_empty());
    }

    #[test]
    fn status_round_trips_its_exact_stored_value() {
        for status in InvoiceStatus::ALL {
            assert_eq!(InvoiceStatus::parse(status.as_str()), Ok(status));
        }
        assert_eq!(InvoiceStatus::default(), InvoiceStatus::Pending);
        assert_eq!(InvoiceStatus::Pending.as_str(), "PENDIENTE");
        assert_eq!(InvoiceStatus::Paid.as_str(), "PAGADA");
        assert_eq!(InvoiceStatus::Voided.as_str(), "ANULADA");
        for bad in ["", "pagada", " PAGADA", "PAID"] {
            assert_eq!(
                InvoiceStatus::parse(bad).unwrap_err().code,
                ErrorCode::InvoiceStatusInvalid
            );
        }
    }

    #[test]
    fn collection_note_numbers_are_formatted_per_sequence() {
        assert_eq!(format_invoice_number(true, 1), "000001");
        assert_eq!(format_invoice_number(true, 43), "000043");
        assert_eq!(format_invoice_number(true, 1_234_567), "1234567");
        assert_eq!(format_invoice_number(false, 1), "NF-000001");
        assert_eq!(format_invoice_number(false, 2), "NF-000002");
        assert_eq!(format_invoice_number(false, 1_000_000), "NF-1000000");
    }

    #[test]
    fn issued_input_ignores_the_number_and_defaults_to_fiscal() {
        let mut input = valid_input();
        input.invoice_number = "HAND-1".into();
        let draft = input.clone().prepare(true).unwrap();
        assert_eq!(draft.invoice_number, "");
        assert!(draft.fiscal);
        input.fiscal = Some(false);
        assert!(!input.prepare(true).unwrap().fiscal);
    }

    #[test]
    fn received_input_keeps_its_supplier_reference_and_is_always_fiscal() {
        let mut input = valid_input();
        input.direction = InvoiceDirection::Received;
        input.fiscal = Some(false);
        let draft = input.clone().prepare(true).unwrap();
        assert_eq!(draft.invoice_number, "", "the server numbers payment notes");
        assert_eq!(draft.supplier_reference.as_deref(), Some("SUP-1"));
        assert!(draft.fiscal);
        input.supplier_reference = " ".into();
        assert_eq!(code(input, true), ErrorCode::SupplierReferenceRequired);
    }

    fn valid_input() -> InvoiceInput {
        InvoiceInput {
            direction: InvoiceDirection::Issued,
            invoice_number: "  000001 ".into(),
            supplier_reference: " SUP-1 ".into(),
            fiscal: None,
            amounts_in: AmountsIn::Invoice,
            attach_pdf: None,
            date: "2026-11-20".into(),
            client_id: 7,
            notes: "  note ".into(),
            currency_code: " usd ".into(),
            currency_symbol: " ".into(),
            exchange_rate: 1.0 / 40.0,
            exchange_rate_source: None,
            rate_currency_code: "ves".into(),
            rate_currency_symbol: "Bs".into(),
            items: vec![
                InvoiceItemInput {
                    description: "  Service ".into(),
                    quantity: 2.0,
                    unit_price: 50.0,
                    base_unit_price: None,
                },
                InvoiceItemInput {
                    description: "   ".into(),
                    quantity: 0.0,
                    unit_price: -1.0,
                    base_unit_price: None,
                },
            ],
            taxes: vec![InvoiceTaxInput {
                tax_id: Some(1),
                key: None,
                name: "IVA".into(),
                rate: 16.0,
            }],
            withholdings: vec![],
        }
    }

    fn code(input: InvoiceInput, client_ok: bool) -> ErrorCode {
        input.prepare(client_ok).unwrap_err().code
    }

    #[test]
    fn prepare_normalizes_and_drops_blank_items() {
        let draft = valid_input().prepare(true).unwrap();
        assert_eq!(
            draft.invoice_number, "",
            "the server numbers issued invoices"
        );
        assert_eq!(draft.notes, "note");
        assert_eq!(draft.currency_code, "USD");
        assert_eq!(draft.currency_symbol, "USD");
        assert_eq!(draft.rate_currency_code, "VES");
        assert_eq!(draft.items, vec![InvoiceItem::new("Service", 2.0, 50.0)]);
        assert_eq!(draft.totals().total_in_rate_currency, 4640.0);
    }

    #[test]
    fn direction_defaults_to_issued_and_round_trips_lowercase() {
        assert_eq!(InvoiceDirection::default(), InvoiceDirection::Issued);
        assert_eq!(InvoiceFilter::default().direction, InvoiceDirection::Issued);
        assert_eq!(
            valid_input().prepare(true).unwrap().direction,
            InvoiceDirection::Issued
        );
        for direction in InvoiceDirection::ALL {
            assert_eq!(InvoiceDirection::parse(direction.as_str()), Some(direction));
            let json = serde_json::to_string(&direction).unwrap();
            assert_eq!(json, format!("\"{}\"", direction.as_str()));
            assert_eq!(
                serde_json::from_str::<InvoiceDirection>(&json).unwrap(),
                direction
            );
        }
        assert_eq!(InvoiceDirection::parse("Issued"), None);
        assert!(serde_json::from_str::<InvoiceDirection>("\"other\"").is_err());
    }

    #[test]
    fn received_invoices_require_the_supplier_number() {
        let received = InvoiceInput {
            direction: InvoiceDirection::Received,
            ..valid_input()
        };
        let draft = received.clone().prepare(true).unwrap();
        assert_eq!(draft.direction, InvoiceDirection::Received);
        assert_eq!(
            code(
                InvoiceInput {
                    supplier_reference: "  ".into(),
                    fiscal: None,
                    ..received
                },
                true
            ),
            ErrorCode::SupplierReferenceRequired
        );
    }

    #[test]
    fn prepare_forces_rate_one_for_the_same_currency() {
        let draft = InvoiceInput {
            rate_currency_code: "USD".into(),
            exchange_rate: -5.0,
            ..valid_input()
        }
        .prepare(true)
        .unwrap();
        assert_eq!(draft.exchange_rate, 1.0);
    }

    #[test]
    fn prepare_applies_rules_in_order() {
        assert_eq!(
            code(
                InvoiceInput {
                    direction: InvoiceDirection::Received,
                    supplier_reference: " ".into(),
                    fiscal: None,
                    date: "bad".into(),
                    ..valid_input()
                },
                false
            ),
            ErrorCode::SupplierReferenceRequired
        );
        assert_eq!(
            code(
                InvoiceInput {
                    date: "2026-13-01".into(),
                    ..valid_input()
                },
                false
            ),
            ErrorCode::InvoiceDateInvalid
        );
        assert_eq!(code(valid_input(), false), ErrorCode::InvoiceClientInvalid);
        assert_eq!(
            code(
                InvoiceInput {
                    client_id: 0,
                    ..valid_input()
                },
                true
            ),
            ErrorCode::InvoiceClientInvalid
        );
        assert_eq!(
            code(
                InvoiceInput {
                    currency_code: " ".into(),
                    ..valid_input()
                },
                true
            ),
            ErrorCode::InvoiceCurrencyRequired
        );
        assert_eq!(
            code(
                InvoiceInput {
                    rate_currency_code: "".into(),
                    ..valid_input()
                },
                true
            ),
            ErrorCode::InvoiceRateCurrencyRequired
        );
        for rate in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                code(
                    InvoiceInput {
                        exchange_rate: rate,
                        ..valid_input()
                    },
                    true
                ),
                ErrorCode::InvoiceExchangeRateInvalid
            );
        }
        let bad_tax = InvoiceInput {
            taxes: vec![InvoiceTaxInput {
                tax_id: None,
                key: None,
                name: "X".into(),
                rate: 101.0,
            }],
            ..valid_input()
        }
        .prepare(true)
        .unwrap_err();
        assert_eq!(bad_tax.code, ErrorCode::InvoiceTaxInvalid);
        assert_eq!(bad_tax.param(ErrorParam::Name), Some("X"));
        assert_eq!(
            code(
                InvoiceInput {
                    taxes: vec![InvoiceTaxInput {
                        tax_id: None,
                        key: None,
                        name: " ".into(),
                        rate: 1.0,
                    }],
                    ..valid_input()
                },
                true
            ),
            ErrorCode::InvoiceTaxInvalid
        );
        assert_eq!(
            code(
                InvoiceInput {
                    items: vec![],
                    ..valid_input()
                },
                true
            ),
            ErrorCode::InvoiceItemsRequired
        );
        let quantity = InvoiceInput {
            items: vec![InvoiceItemInput {
                description: "Q".into(),
                quantity: 0.0,
                unit_price: 1.0,
                base_unit_price: None,
            }],
            ..valid_input()
        }
        .prepare(true)
        .unwrap_err();
        assert_eq!(quantity.code, ErrorCode::InvoiceQuantityInvalid);
        assert_eq!(quantity.param(ErrorParam::Description), Some("Q"));
        assert_eq!(
            code(
                InvoiceInput {
                    items: vec![InvoiceItemInput {
                        description: "P".into(),
                        quantity: 1.0,
                        unit_price: -0.01,
                        base_unit_price: None,
                    }],
                    ..valid_input()
                },
                true
            ),
            ErrorCode::InvoiceUnitPriceInvalid
        );
    }

    #[test]
    fn filter_ignores_empty_values_and_normalizes_the_document() {
        let filter = InvoiceFilterInput {
            direction: InvoiceDirection::Received,
            number: " 0001 ".into(),
            client_document: "j-12.345 678".into(),
            date_from: "".into(),
            date_to: " ".into(),
        }
        .prepare()
        .unwrap();
        assert_eq!(filter.direction, InvoiceDirection::Received);
        assert_eq!(filter.number.as_deref(), Some("0001"));
        assert_eq!(filter.client_document.as_deref(), Some("J12345678"));
        assert_eq!(filter.date_from, None);
        assert_eq!(
            InvoiceFilterInput::default().prepare().unwrap(),
            InvoiceFilter::default()
        );
    }

    #[test]
    fn filter_rejects_bad_dates_and_inverted_ranges() {
        let with = |from: &str, to: &str| {
            InvoiceFilterInput {
                date_from: from.into(),
                date_to: to.into(),
                ..InvoiceFilterInput::default()
            }
            .prepare()
        };
        assert_eq!(
            with("x", "").unwrap_err().code,
            ErrorCode::InvoiceFilterDateFromInvalid
        );
        assert_eq!(
            with("", "2026-02-30").unwrap_err().code,
            ErrorCode::InvoiceFilterDateToInvalid
        );
        assert_eq!(
            with("2026-02-01", "2026-01-01").unwrap_err().code,
            ErrorCode::InvoiceFilterDateRangeInvalid
        );
        assert!(with("2026-01-01", "2026-01-01").is_ok());
    }

    fn tax_input(key: Option<&str>, name: &str, rate: f64) -> InvoiceTaxInput {
        InvoiceTaxInput {
            tax_id: None,
            key: key.map(Into::into),
            name: name.into(),
            rate,
        }
    }

    fn on_tax_input(rate: f64, base_tax_key: Option<&str>) -> InvoiceWithholdingInput {
        InvoiceWithholdingInput {
            name: "Ret. IVA".into(),
            rate,
            base: WithholdingBase::Tax,
            base_tax_key: base_tax_key.map(Into::into),
            ..InvoiceWithholdingInput::default()
        }
    }

    fn per_tax_invoice(withholding: InvoiceWithholding) -> Invoice {
        Invoice {
            withholdings: vec![withholding],
            ..invoice(
                ("USD", "$"),
                1.0,
                "USD",
                vec![InvoiceItem::new("x", 1.0, 1000.0)],
                vec![
                    InvoiceTax::new(None, "IVA", 16.0).with_key("t1"),
                    InvoiceTax::new(None, "IGTF", 3.0).with_key("t2"),
                ],
            )
        }
    }

    #[test]
    fn a_withholding_on_one_tax_takes_its_rate_of_that_tax_line_only() {
        let on = |rate: f64| {
            per_tax_invoice(
                InvoiceWithholding::new(None, "Ret. IVA", rate, WithholdingBase::Tax).on_tax("t1"),
            )
            .totals()
        };
        assert_eq!(on(75.0).withholdings_total, 120.0);
        assert_eq!(on(100.0).withholdings_total, 160.0);
        assert_eq!(on(100.0).amount_due, 1190.0 - 160.0);
        let igtf = per_tax_invoice(
            InvoiceWithholding::new(None, "Ret. IGTF", 100.0, WithholdingBase::Tax).on_tax("t2"),
        );
        assert_eq!(igtf.totals().withholdings_total, 30.0);
    }

    #[test]
    fn a_withholding_on_one_tax_keeps_the_subtrahend_and_never_goes_below_zero() {
        let subtract = |subtrahend: f64| {
            per_tax_invoice(
                InvoiceWithholding::new(None, "Ret. IVA", 75.0, WithholdingBase::Tax)
                    .on_tax("t1")
                    .with_subtrahend(Some(subtrahend), "USD", "$"),
            )
            .totals()
            .withholdings_total
        };
        assert_eq!(subtract(20.0), 100.0);
        assert_eq!(subtract(500.0), 0.0);
    }

    #[test]
    fn the_existing_bases_ignore_the_tax_lines_of_the_document() {
        let pricing = Pricing::new("USD", "USD", 1.0, AmountsVersion::V1);
        let lines = [InvoiceTax::new(None, "IVA", 16.0).with_key("t1")];
        let on_taxes = InvoiceWithholding::new(None, "A", 75.0, WithholdingBase::Taxes);
        let on_subtotal = InvoiceWithholding::new(None, "B", 2.0, WithholdingBase::Subtotal);
        assert_eq!(on_taxes.amount(1000.0, 160.0, &lines, pricing), 120.0);
        assert_eq!(on_subtotal.amount(1000.0, 160.0, &lines, pricing), 20.0);
        assert_eq!(on_taxes.base_tax_key, None);
    }

    fn prepared(
        taxes: Vec<InvoiceTaxInput>,
        withholdings: Vec<InvoiceWithholdingInput>,
    ) -> DomainResult<InvoiceDraft> {
        InvoiceInput {
            taxes,
            withholdings,
            ..valid_input()
        }
        .prepare(true)
    }

    #[test]
    fn prepare_assigns_stable_unique_keys_to_the_taxes_without_one() {
        let draft = prepared(
            vec![
                tax_input(None, "IVA", 16.0),
                tax_input(Some(" t1 "), "IGTF", 3.0),
                tax_input(None, "X", 1.0),
            ],
            vec![],
        )
        .unwrap();
        let keys: Vec<&str> = draft.taxes.iter().map(|tax| tax.key.as_str()).collect();
        assert_eq!(keys, ["t2", "t1", "t3"]);
        let plain = prepared(
            vec![tax_input(None, "IVA", 16.0), tax_input(None, "IGTF", 3.0)],
            vec![],
        )
        .unwrap();
        let keys: Vec<&str> = plain.taxes.iter().map(|tax| tax.key.as_str()).collect();
        assert_eq!(keys, ["t1", "t2"]);
    }

    #[test]
    fn prepare_rejects_repeated_or_oversized_tax_keys() {
        let long = "k".repeat(65);
        for taxes in [
            vec![
                tax_input(Some("a"), "IVA", 16.0),
                tax_input(Some("a"), "IGTF", 3.0),
            ],
            vec![tax_input(Some(&long), "IVA", 16.0)],
        ] {
            assert_eq!(
                prepared(taxes, vec![]).unwrap_err().code,
                ErrorCode::InvoiceTaxKeyInvalid
            );
        }
    }

    #[test]
    fn prepare_links_a_withholding_on_a_tax_to_a_line_of_the_same_document() {
        let taxes = || vec![tax_input(Some("iva"), "IVA", 16.0)];
        let draft = prepared(taxes(), vec![on_tax_input(75.0, Some(" iva "))]).unwrap();
        assert_eq!(draft.withholdings[0].base_tax_key.as_deref(), Some("iva"));
        assert_eq!(draft.totals().withholdings_total, 12.0);
        for key in [None, Some("  "), Some("nope")] {
            let failure = prepared(taxes(), vec![on_tax_input(75.0, key)]).unwrap_err();
            assert_eq!(failure.code, ErrorCode::InvoiceWithholdingBaseTaxInvalid);
            assert_eq!(failure.param(ErrorParam::Name), Some("Ret. IVA"));
        }
        let stray = InvoiceWithholdingInput {
            base: WithholdingBase::Subtotal,
            ..on_tax_input(2.0, Some("iva"))
        };
        assert_eq!(
            prepared(taxes(), vec![stray]).unwrap().withholdings[0].base_tax_key,
            None
        );
    }

    fn tax_unit_input(
        currency: &str,
        rate_currency: &str,
        unit: Option<f64>,
        factor: Option<f64>,
    ) -> InvoiceInput {
        InvoiceInput {
            currency_code: currency.into(),
            rate_currency_code: rate_currency.into(),
            exchange_rate: 36.5,
            withholdings: vec![InvoiceWithholdingInput {
                name: "Ret. ISLR".into(),
                rate: 3.0,
                base: WithholdingBase::Subtotal,
                // What a client sends is never used for this kind.
                subtrahend: Some(999.0),
                subtrahend_currency_code: Some("USD".into()),
                subtrahend_currency_symbol: Some("$".into()),
                subtrahend_kind: Some(SubtrahendKind::TaxUnitFactor),
                subtrahend_factor: factor,
                tax_unit_value: unit,
                ..InvoiceWithholdingInput::default()
            }],
            ..valid_input()
        }
    }

    #[test]
    fn a_tax_unit_subtrahend_comes_from_the_tax_unit_and_ignores_the_client_amount() {
        let draft = tax_unit_input("VES", "USD", Some(43.0), Some(83.3334))
            .prepare(true)
            .unwrap();
        let row = &draft.withholdings[0];
        assert_eq!(row.subtrahend_kind, SubtrahendKind::TaxUnitFactor);
        assert_eq!(row.subtrahend_factor, Some(83.3334));
        assert_eq!(row.tax_unit_value, Some(43.0));
        assert_eq!(row.subtrahend, Some(107.5));
        assert_eq!(row.subtrahend_currency_code.as_deref(), Some("VES"));
        assert_eq!(row.subtrahend_currency_symbol.as_deref(), Some("Bs"));
    }

    #[test]
    fn a_tax_unit_withholding_of_10000_bs_withholds_300_less_107_50() {
        let invoice = Invoice {
            withholdings: vec![
                InvoiceWithholding::new(None, "Ret. ISLR", 3.0, WithholdingBase::Subtotal)
                    .with_tax_unit(43.0, 83.3334, AmountsVersion::V1),
            ],
            ..priced(("VES", "Bs"), 1.0, "VES", 10_000.0)
        };
        let withholding = &invoice.withholdings[0];
        assert_eq!(withholding.subtrahend, Some(107.5));
        assert_eq!(invoice.subtrahend_converted(withholding), Some(107.5));
        assert_eq!(invoice.totals().withholdings_total, 192.5);
    }

    #[test]
    fn a_base_too_small_to_cover_the_tax_unit_subtrahend_withholds_zero() {
        let invoice = Invoice {
            withholdings: vec![
                InvoiceWithholding::new(None, "Ret. ISLR", 3.0, WithholdingBase::Subtotal)
                    .with_tax_unit(43.0, 83.3334, AmountsVersion::V1),
            ],
            ..priced(("VES", "Bs"), 1.0, "VES", 1_000.0)
        };
        assert_eq!(invoice.totals().withholdings_total, 0.0);
        assert_eq!(
            invoice.totals().amount_due,
            1_000.0 + invoice.totals().taxes_total
        );
    }

    #[test]
    fn the_tax_unit_subtrahend_follows_the_ut_it_was_computed_with() {
        let on = |unit: f64| {
            tax_unit_input("VES", "USD", Some(unit), Some(83.3334))
                .prepare(true)
                .unwrap()
                .withholdings[0]
                .subtrahend
        };
        assert_eq!(on(9.0), Some(22.5));
        assert_eq!(on(43.0), Some(107.5));
    }

    #[test]
    fn a_tax_unit_withholding_needs_a_valid_factor_and_a_convertible_ves() {
        for bad in [
            None,
            Some(0.0),
            Some(-1.0),
            Some(f64::NAN),
            Some(f64::INFINITY),
        ] {
            assert_eq!(
                tax_unit_input("VES", "USD", Some(43.0), bad)
                    .prepare(true)
                    .unwrap_err()
                    .code,
                ErrorCode::InvoiceWithholdingInvalid,
                "{bad:?}"
            );
        }
        // VES is neither the invoice currency nor the rate currency.
        let failure = tax_unit_input("USD", "EUR", Some(43.0), Some(83.3334))
            .prepare(true)
            .unwrap_err();
        assert_eq!(
            failure.code,
            ErrorCode::InvoiceSubtrahendCurrencyUnavailable
        );
        // A template is saved before any U.T. is known; it still validates.
        let template = tax_unit_input("USD", "VES", None, Some(83.3334))
            .prepare(true)
            .unwrap();
        assert_eq!(template.withholdings[0].subtrahend, None);
        assert_eq!(template.withholdings[0].tax_unit_value, None);
        assert_eq!(
            template.withholdings[0].subtrahend_kind,
            SubtrahendKind::TaxUnitFactor
        );
    }

    #[test]
    fn fixed_and_none_withholdings_compute_exactly_as_before() {
        let with = |kind: Option<SubtrahendKind>, amount: Option<f64>| InvoiceInput {
            currency_code: "VES".into(),
            rate_currency_code: "USD".into(),
            exchange_rate: 36.5,
            withholdings: vec![InvoiceWithholdingInput {
                name: "Ret. ISLR".into(),
                rate: 3.0,
                subtrahend: amount,
                subtrahend_currency_code: amount.map(|_| "ves".into()),
                subtrahend_currency_symbol: amount.map(|_| "Bs".into()),
                subtrahend_kind: kind,
                // Ignored by these kinds.
                subtrahend_factor: Some(83.3334),
                tax_unit_value: Some(43.0),
                ..InvoiceWithholdingInput::default()
            }],
            ..valid_input()
        };
        for kind in [None, Some(SubtrahendKind::Fixed)] {
            let row = &with(kind, Some(400.0)).prepare(true).unwrap().withholdings[0].clone();
            assert_eq!(row.subtrahend_kind, SubtrahendKind::Fixed);
            assert_eq!(row.subtrahend, Some(400.0));
            assert_eq!(row.subtrahend_currency_code.as_deref(), Some("VES"));
            assert_eq!((row.subtrahend_factor, row.tax_unit_value), (None, None));
        }
        let row = &with(None, None).prepare(true).unwrap().withholdings[0].clone();
        assert_eq!(row.subtrahend_kind, SubtrahendKind::None);
        assert_eq!(row.subtrahend, None);
        assert_eq!((row.subtrahend_factor, row.tax_unit_value), (None, None));
    }

    fn base_input(rate: f64, sent_price: f64, base: Option<f64>) -> InvoiceInput {
        InvoiceInput {
            amounts_in: AmountsIn::Base,
            currency_code: "VES".into(),
            rate_currency_code: "USD".into(),
            exchange_rate: rate,
            items: vec![InvoiceItemInput {
                description: "Service".into(),
                quantity: 2.0,
                unit_price: sent_price,
                base_unit_price: base,
            }],
            ..valid_input()
        }
    }

    #[test]
    fn a_base_note_converts_the_base_price_and_ignores_the_sent_unit_price() {
        let draft = base_input(40.0, 1.0, Some(10.0)).prepare(true).unwrap();
        assert_eq!(draft.amounts_in, AmountsIn::Base);
        assert_eq!(draft.items[0].base_unit_price, Some(10.0));
        assert_eq!(draft.items[0].unit_price, 400.0);
        assert_eq!(draft.totals().subtotal, 800.0);
        // A new rate recomputes from the same base price.
        let draft = base_input(50.0, 400.0, Some(10.0)).prepare(true).unwrap();
        assert_eq!(draft.items[0].unit_price, 500.0);
    }

    #[test]
    fn a_base_note_rejects_a_missing_or_invalid_base_price() {
        assert_eq!(
            code(base_input(40.0, 5.0, None), true),
            ErrorCode::InvoiceBasePriceRequired
        );
        for base in [Some(-1.0), Some(f64::NAN), Some(f64::INFINITY)] {
            assert_eq!(
                code(base_input(40.0, 5.0, base), true),
                ErrorCode::InvoiceUnitPriceInvalid
            );
        }
        assert!(base_input(40.0, 5.0, Some(0.0)).prepare(true).is_ok());
    }

    #[test]
    fn a_base_note_needs_two_different_currencies_ignoring_case() {
        let mut input = base_input(40.0, 0.0, Some(10.0));
        input.rate_currency_code = "ves".into();
        assert_eq!(code(input, true), ErrorCode::InvoiceBaseCurrencySame);
    }

    #[test]
    fn an_invoice_mode_note_clears_the_base_price_and_keeps_the_unit_price() {
        let mut input = base_input(40.0, 77.0, Some(10.0));
        input.amounts_in = AmountsIn::Invoice;
        let draft = input.prepare(true).unwrap();
        assert_eq!(draft.amounts_in, AmountsIn::Invoice);
        assert_eq!(draft.items[0].base_unit_price, None);
        assert_eq!(draft.items[0].unit_price, 77.0);
        // The default is invoice mode.
        assert_eq!(
            valid_input().prepare(true).unwrap().amounts_in,
            AmountsIn::Invoice
        );
    }

    /// `2.90` at 5 %: the tax is an exact half cent.
    fn half_cent_note(version: AmountsVersion) -> Invoice {
        Invoice {
            amounts_version: version,
            ..invoice(
                ("USD", "$"),
                40.0,
                "VES",
                vec![InvoiceItem::new("x", 1.0, 2.90)],
                vec![InvoiceTax::new(None, "IVA", 5.0)],
            )
        }
    }

    #[test]
    fn every_amount_of_an_invoice_follows_its_own_rounding_version() {
        let old = half_cent_note(AmountsVersion::V1);
        let totals = old.totals();
        assert_eq!(old.tax_amount(&old.taxes[0], &totals), 0.14);
        assert_eq!(totals.taxes_total, 0.14);
        assert_eq!(totals.total, 3.04);
        assert_eq!(totals.amount_due, 3.04);
        assert_eq!(totals.total_in_rate_currency, round_money(3.04 / 40.0));
        assert_eq!(old.total_in("USD"), Some(3.04));

        let new = half_cent_note(AmountsVersion::V2);
        let totals = new.totals();
        assert_eq!(new.tax_amount(&new.taxes[0], &totals), 0.15);
        assert_eq!(totals.taxes_total, 0.15);
        assert_eq!(totals.total, 3.05);
        assert_eq!(totals.amount_due, 3.05);
        assert_eq!(new.total_in("USD"), Some(3.05));
        assert_eq!(new.item_subtotal(&new.items[0]), 2.9);
    }

    #[test]
    fn a_withholding_and_its_converted_subtrahend_follow_the_version_too() {
        // 2.90 at 5 % of the subtotal: 0.145, a half cent.
        for (version, amount) in [(AmountsVersion::V1, 0.14), (AmountsVersion::V2, 0.15)] {
            let mut note = half_cent_note(version);
            note.taxes.clear();
            note.withholdings = vec![InvoiceWithholding::new(
                None,
                "Ret",
                5.0,
                WithholdingBase::Subtotal,
            )];
            let totals = note.totals();
            assert_eq!(
                note.withholding_amount(&note.withholdings[0], &totals),
                amount
            );
            assert_eq!(totals.withholdings_total, amount);
        }
        // A subtrahend of 0.145 USD converted at rate 1 (rate currency USD).
        for (version, converted) in [(AmountsVersion::V1, 0.14), (AmountsVersion::V2, 0.15)] {
            let note = Invoice {
                amounts_version: version,
                exchange_rate: 1.0,
                rate_currency_code: "USD".into(),
                ..half_cent_note(version)
            };
            let withholding = InvoiceWithholding::new(None, "Ret", 5.0, WithholdingBase::Subtotal)
                .with_subtrahend(Some(2.9 * 5.0 / 100.0), "USD", "$");
            assert_eq!(note.subtrahend_converted(&withholding), Some(converted));
        }
    }

    #[test]
    fn saving_prepares_the_current_version_and_a_base_price_is_converted_with_it() {
        let draft = valid_input().prepare(true).unwrap();
        assert_eq!(draft.amounts_version, AmountsVersion::CURRENT);
        assert_eq!(AmountsVersion::CURRENT, AmountsVersion::V2);
        let mut half_cent = valid_input();
        half_cent.items[0].quantity = 1.0;
        half_cent.items[0].unit_price = 2.90;
        half_cent.taxes = vec![InvoiceTaxInput {
            rate: 5.0,
            ..tax_input(None, "IVA", 5.0)
        }];
        let draft = half_cent.prepare(true).unwrap();
        assert_eq!(draft.totals().taxes_total, 0.15);
        assert_eq!(draft.totals().total, 3.05);

        // 1.005 USD at rate 1 is a half cent of the invoice currency.
        let items = [InvoiceItemInput {
            description: "x".into(),
            quantity: 1.0,
            unit_price: 0.0,
            base_unit_price: Some(1.005),
        }];
        for (version, price) in [(AmountsVersion::V1, 1.0), (AmountsVersion::V2, 1.01)] {
            let rows = billable_items(&items, AmountsIn::Base, 1.0, version).unwrap();
            assert_eq!(rows[0].unit_price, price);
        }
    }

    #[test]
    fn display_totals_add_whole_cents_so_no_version_changes_them() {
        let old = half_cent_note(AmountsVersion::V1);
        let new = half_cent_note(AmountsVersion::V2);
        let totals = DisplayTotals::of([&old, &new, &old], "USD");
        assert_eq!(totals.converted, 9.13);
    }

    #[test]
    fn a_withholding_with_a_fixed_subtrahend_rounds_the_exact_half_cent_up_in_version_2() {
        // 16583.00 x 7.5 % = 1243.725; less 1212.17 is exactly 31.555.
        for (version, expected) in [(AmountsVersion::V1, 31.55), (AmountsVersion::V2, 31.56)] {
            let note = Invoice {
                amounts_version: version,
                withholdings: vec![
                    InvoiceWithholding::new(None, "Ret", 7.5, WithholdingBase::Subtotal)
                        .with_subtrahend(Some(1212.17), "USD", "$"),
                ],
                ..invoice(
                    ("USD", "$"),
                    1.0,
                    "USD",
                    vec![InvoiceItem::new("x", 1.0, 16583.0)],
                    vec![],
                )
            };
            let totals = note.totals();
            assert_eq!(
                note.withholding_amount(&note.withholdings[0], &totals),
                expected,
                "{version:?}"
            );
            assert_eq!(totals.withholdings_total, expected, "{version:?}");
        }
    }
}
