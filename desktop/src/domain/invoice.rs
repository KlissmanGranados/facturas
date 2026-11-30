use super::currency::{DEFAULT_CURRENCY_CODE, DEFAULT_CURRENCY_SYMBOL};
use super::format::ISO_DATE_FORMAT;
use super::{InvoiceItem, InvoiceTax, InvoiceWithholding, RateContext};

pub fn billable_items(items: &[InvoiceItem]) -> Vec<InvoiceItem> {
    items
        .iter()
        .filter(|i| !i.description.trim().is_empty())
        .map(|i| InvoiceItem {
            description: i.description.trim().to_string(),
            ..i.clone()
        })
        .collect()
}

/// Payment status of an invoice. The wire values are the backend contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InvoiceStatus {
    #[default]
    Pending,
    Paid,
    Void,
}

impl InvoiceStatus {
    pub const ALL: [InvoiceStatus; 3] = [Self::Pending, Self::Paid, Self::Void];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "PENDIENTE",
            Self::Paid => "PAGADA",
            Self::Void => "ANULADA",
        }
    }

    /// Unknown or missing values (an older server) read as `Pending`.
    pub fn parse(value: &str) -> Self {
        let value = value.trim();
        Self::ALL
            .into_iter()
            .find(|status| status.as_str().eq_ignore_ascii_case(value))
            .unwrap_or_default()
    }
}

/// Currency the line prices are typed in. `Base` fixes them in the rate
/// (base) currency and the server converts them with the exchange rate. The
/// wire values are the backend contract; a missing one reads as `Invoice`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AmountsIn {
    #[default]
    Invoice,
    Base,
}

impl AmountsIn {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Invoice => "invoice",
            Self::Base => "base",
        }
    }

    pub fn parse(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case(Self::Base.as_str()) {
            Self::Base
        } else {
            Self::Invoice
        }
    }

    pub fn is_base(self) -> bool {
        self == Self::Base
    }
}

/// Which way the money flows: invoices the account issues (Cobrar,
/// receivable) or invoices a supplier sent to it (Pagar, payable). The wire
/// values are the backend contract; a missing or unknown one reads as issued.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InvoiceDirection {
    #[default]
    Issued,
    Received,
}

impl InvoiceDirection {
    pub const ALL: [InvoiceDirection; 2] = [Self::Issued, Self::Received];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Issued => "issued",
            Self::Received => "received",
        }
    }

    pub fn parse(value: &str) -> Self {
        let value = value.trim();
        Self::ALL
            .into_iter()
            .find(|direction| direction.as_str().eq_ignore_ascii_case(value))
            .unwrap_or_default()
    }

    pub fn is_received(self) -> bool {
        self == Self::Received
    }

    /// Wire value to send, `None` for the default (issued) so the requests of
    /// the issued flow stay exactly what they always were.
    pub fn wire_unless_default(self) -> Option<&'static str> {
        self.is_received().then(|| self.as_str())
    }

    /// Payment notes carry the supplier's own invoice number, typed by the
    /// user, apart from the system number.
    pub fn has_supplier_reference(self) -> bool {
        self.is_received()
    }

    /// Whether the fiscal / non-fiscal choice applies: collection notes only
    /// (payment notes are always fiscal).
    pub fn has_fiscal_choice(self) -> bool {
        !self.is_received()
    }
}

/// Bank movement that settled a paid note: date and optional reference.
#[derive(Debug, Clone, PartialEq)]
pub struct InvoicePayment {
    pub date: String,
    pub reference: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Invoice {
    pub id: Option<i64>,
    pub direction: InvoiceDirection,
    pub invoice_number: String,
    /// Payment notes only: the supplier's own invoice number, typed by the user.
    pub supplier_reference: String,
    /// Latest bank movement linked to a paid note, when reconciled.
    pub payment: Option<InvoicePayment>,
    /// Collection notes only: non-fiscal notes have their own `NF-` sequence.
    /// Payment notes are always fiscal.
    pub fiscal: bool,
    pub date: String,
    pub client_id: i64,
    pub notes: String,
    pub currency_code: String,
    pub currency_symbol: String,
    pub exchange_rate: f64,
    pub rate_currency_code: String,
    pub rate_currency_symbol: String,
    /// Wire code (`bcv`, `frankfurter`, `binance_p2p`) of the suggested quote
    /// the rate came from; `None` for a manual rate or an older server.
    pub exchange_rate_source: Option<String>,
    pub amounts_in: AmountsIn,
    pub items: Vec<InvoiceItem>,
    pub taxes: Vec<InvoiceTax>,
    pub withholdings: Vec<InvoiceWithholding>,
    pub status: InvoiceStatus,
}

impl Invoice {
    pub fn new() -> Self {
        Self {
            id: None,
            direction: InvoiceDirection::default(),
            invoice_number: String::new(),
            supplier_reference: String::new(),
            payment: None,
            fiscal: true,
            date: chrono::Local::now().format(ISO_DATE_FORMAT).to_string(),
            client_id: 0,
            notes: String::new(),
            currency_code: DEFAULT_CURRENCY_CODE.to_string(),
            currency_symbol: DEFAULT_CURRENCY_SYMBOL.to_string(),
            exchange_rate: 1.0,
            rate_currency_code: DEFAULT_CURRENCY_CODE.to_string(),
            rate_currency_symbol: DEFAULT_CURRENCY_SYMBOL.to_string(),
            exchange_rate_source: None,
            amounts_in: AmountsIn::default(),
            items: Vec::new(),
            taxes: Vec::new(),
            withholdings: Vec::new(),
            status: InvoiceStatus::default(),
        }
    }

    pub fn subtotal(&self) -> f64 {
        super::round_money(
            self.items
                .iter()
                .fold(0.0, |acc, item| acc + item.subtotal()),
        )
    }

    pub fn taxes_total(&self) -> f64 {
        let base = self.subtotal();
        super::round_money(self.taxes.iter().fold(0.0, |acc, t| acc + t.amount(base)))
    }

    pub fn total(&self) -> f64 {
        super::round_money(self.subtotal() + self.taxes_total())
    }

    /// Base mode needs two different currencies; the server refuses it
    /// otherwise.
    pub fn base_currency_conflict(&self) -> bool {
        self.amounts_in.is_base() && !self.needs_exchange_rate()
    }

    /// In base mode every price is `round_money(base * rate)`, the same as the
    /// server; invoice mode leaves the prices as typed.
    pub fn reprice_from_base(&self, items: &mut [InvoiceItem]) {
        if !self.amounts_in.is_base() {
            return;
        }
        for item in items {
            item.unit_price =
                super::round_money(item.base_unit_price.unwrap_or(0.0) * self.exchange_rate);
        }
    }

    /// Changes the mode keeping the prices on screen: base to invoice keeps
    /// the converted prices, invoice to base seeds each base price with
    /// `round(unit / rate, 2)` when a rate exists.
    pub fn set_amounts_in(&mut self, mode: AmountsIn, items: &mut [InvoiceItem]) {
        if self.amounts_in == mode {
            return;
        }
        self.amounts_in = mode;
        match mode {
            AmountsIn::Invoice => {
                for item in items {
                    item.base_unit_price = None;
                }
            }
            AmountsIn::Base => {
                for item in items {
                    item.base_unit_price = (self.exchange_rate > 0.0)
                        .then(|| super::round_money(item.unit_price / self.exchange_rate));
                }
            }
        }
    }

    pub fn rate_context(&self) -> RateContext<'_> {
        RateContext {
            currency: &self.currency_code,
            rate_currency: &self.rate_currency_code,
            exchange_rate: self.exchange_rate,
        }
    }

    pub fn withholdings_total(&self) -> f64 {
        let subtotal = self.subtotal();
        let taxes = self.taxes_total();
        let ctx = self.rate_context();
        super::round_money(self.withholdings.iter().fold(0.0, |acc, w| {
            acc + w.amount(subtotal, taxes, &self.taxes, &ctx)
        }))
    }

    /// Withholdings whose subtrahend currency is neither the invoice currency
    /// nor the rate currency.
    pub fn unconvertible_withholdings(&self) -> Vec<&InvoiceWithholding> {
        let ctx = self.rate_context();
        self.withholdings
            .iter()
            .filter(|w| w.subtrahend_unavailable(&ctx))
            .collect()
    }

    /// Removes the tax line at `index` and every withholding pointing to its
    /// key (its key may later go to a different tax). Returns the dropped
    /// withholdings; an out-of-range index changes nothing.
    pub fn remove_tax_line(&mut self, index: usize) -> Vec<InvoiceWithholding> {
        if index >= self.taxes.len() {
            return Vec::new();
        }
        let line = self.taxes.remove(index);
        let (dropped, kept) = std::mem::take(&mut self.withholdings)
            .into_iter()
            .partition(|w| w.base_tax_key.as_deref() == Some(line.key.as_str()));
        self.withholdings = kept;
        dropped
    }

    /// Withholdings on one tax whose tax line is not in this invoice.
    pub fn withholdings_missing_tax(&self) -> Vec<&InvoiceWithholding> {
        self.withholdings
            .iter()
            .filter(|w| w.base_tax_missing(&self.taxes))
            .collect()
    }

    /// Net amount to collect or pay: total minus withholdings.
    pub fn amount_due(&self) -> f64 {
        super::round_money(self.total() - self.withholdings_total())
    }

    pub fn amount_due_in_rate_currency(&self) -> f64 {
        if self.exchange_rate > 0.0 {
            super::round_money(self.amount_due() / self.exchange_rate)
        } else {
            0.0
        }
    }

    pub fn amount_due_in(&self, code: &str) -> Option<f64> {
        if self.currency_code.eq_ignore_ascii_case(code) {
            Some(self.amount_due())
        } else if self.rate_currency_code.eq_ignore_ascii_case(code) {
            Some(self.amount_due_in_rate_currency())
        } else {
            None
        }
    }

    /// `exchange_rate` is invoice-currency units per 1 rate-currency unit
    /// (1 USD = 36.50 VES), so converting divides by it.
    pub fn total_in_rate_currency(&self) -> f64 {
        if self.exchange_rate > 0.0 {
            super::round_money(self.total() / self.exchange_rate)
        } else {
            0.0
        }
    }

    pub fn needs_exchange_rate(&self) -> bool {
        !self
            .currency_code
            .eq_ignore_ascii_case(&self.rate_currency_code)
    }

    pub fn total_in(&self, code: &str) -> Option<f64> {
        if self.currency_code.eq_ignore_ascii_case(code) {
            Some(self.total())
        } else if self.rate_currency_code.eq_ignore_ascii_case(code) {
            Some(self.total_in_rate_currency())
        } else {
            None
        }
    }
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
            match invoice.amount_due_in(code) {
                Some(amount) => totals.converted = super::round_money(totals.converted + amount),
                None => {
                    let key = invoice.currency_code.trim().to_uppercase();
                    match totals.others.iter_mut().find(|o| o.code == key) {
                        Some(other) => {
                            other.amount = super::round_money(other.amount + invoice.amount_due())
                        }
                        None => totals.others.push(CurrencyAmount {
                            code: key,
                            symbol: invoice.currency_symbol.clone(),
                            amount: invoice.amount_due(),
                        }),
                    }
                }
            }
        }
        totals.others.sort_by(|a, b| a.code.cmp(&b.code));
        totals
    }
}

/// Balances of one direction, in the display currency.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DirectionSummary {
    pub month: DisplayTotals,
    pub month_count: usize,
    pub total: DisplayTotals,
    /// Invoices still `PENDIENTE`: to collect (issued) or to pay (received).
    pub pending: DisplayTotals,
}

impl DirectionSummary {
    /// `month_prefix` is `YYYY-MM`; every invoice counts for the month and
    /// the total (as the dashboard always did), only pending ones for
    /// `pending`.
    pub fn of(invoices: &[Invoice], month_prefix: &str, code: &str) -> Self {
        let in_month = || invoices.iter().filter(|i| i.date.starts_with(month_prefix));
        Self {
            month: DisplayTotals::of(in_month(), code),
            month_count: in_month().count(),
            total: DisplayTotals::of(invoices, code),
            pending: DisplayTotals::of(
                invoices
                    .iter()
                    .filter(|i| i.status == InvoiceStatus::Pending),
                code,
            ),
        }
    }
}

/// Consolidated balance: total receivable minus total payable (every status,
/// like "total billed"), in the display currency.
pub fn net_balance(receivable: &DirectionSummary, payable: &DirectionSummary) -> f64 {
    super::round_money(receivable.total.converted - payable.total.converted)
}

/// The latest `limit` invoices of both directions, newest first (date, then
/// id, descending).
pub fn recent<'a>(
    issued: &'a [Invoice],
    received: &'a [Invoice],
    limit: usize,
) -> Vec<&'a Invoice> {
    let mut all: Vec<&Invoice> = issued.iter().chain(received).collect();
    all.sort_by(|a, b| (&b.date, b.id).cmp(&(&a.date, a.id)));
    all.truncate(limit);
    all
}

/// Total per month (`YYYY-MM` prefixes) of the invoices expressible in `code`.
pub fn monthly_totals(invoices: &[Invoice], prefixes: &[String], code: &str) -> Vec<f64> {
    prefixes
        .iter()
        .map(|prefix| {
            invoices
                .iter()
                .filter(|i| i.date.starts_with(prefix.as_str()))
                .filter_map(|i| i.total_in(code))
                .fold(0.0, |acc, total| super::round_money(acc + total))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(direction: InvoiceDirection, date: &str, status: InvoiceStatus, price: f64) -> Invoice {
        Invoice {
            id: Some(1),
            direction,
            date: date.into(),
            status,
            items: vec![InvoiceItem {
                description: "x".into(),
                quantity: 1.0,
                unit_price: price,
                ..InvoiceItem::new()
            }],
            ..Invoice::new()
        }
    }

    #[test]
    fn direction_wire_values_round_trip_and_unknown_is_issued() {
        for direction in InvoiceDirection::ALL {
            assert_eq!(InvoiceDirection::parse(direction.as_str()), direction);
        }
        assert_eq!(InvoiceDirection::Issued.as_str(), "issued");
        assert_eq!(InvoiceDirection::Received.as_str(), "received");
        assert_eq!(
            InvoiceDirection::parse(" Received "),
            InvoiceDirection::Received
        );
        assert_eq!(InvoiceDirection::parse(""), InvoiceDirection::Issued);
        assert_eq!(InvoiceDirection::parse("other"), InvoiceDirection::Issued);
        assert_eq!(Invoice::new().direction, InvoiceDirection::Issued);
        assert_eq!(InvoiceDirection::Issued.wire_unless_default(), None);
        assert_eq!(
            InvoiceDirection::Received.wire_unless_default(),
            Some("received")
        );
        assert!(!InvoiceDirection::Issued.has_supplier_reference());
        assert!(InvoiceDirection::Received.has_supplier_reference());
        assert!(InvoiceDirection::Issued.has_fiscal_choice());
        assert!(!InvoiceDirection::Received.has_fiscal_choice());
    }

    #[test]
    fn summary_counts_everything_but_pending_only_counts_pending() {
        let issued = [
            flow(
                InvoiceDirection::Issued,
                "2026-11-05",
                InvoiceStatus::Pending,
                100.0,
            ),
            flow(
                InvoiceDirection::Issued,
                "2026-11-06",
                InvoiceStatus::Paid,
                50.0,
            ),
            flow(
                InvoiceDirection::Issued,
                "2026-10-06",
                InvoiceStatus::Pending,
                10.0,
            ),
        ];
        let summary = DirectionSummary::of(&issued, "2026-11", "USD");
        assert_eq!(summary.month.converted, 150.0);
        assert_eq!(summary.month_count, 2);
        assert_eq!(summary.total.converted, 160.0);
        assert_eq!(summary.pending.converted, 110.0);
    }

    #[test]
    fn net_balance_is_total_receivable_minus_total_payable() {
        let receivable = DirectionSummary::of(
            &[flow(
                InvoiceDirection::Issued,
                "2026-11-05",
                InvoiceStatus::Pending,
                100.0,
            )],
            "2026-11",
            "USD",
        );
        let payable = DirectionSummary::of(
            &[
                flow(
                    InvoiceDirection::Received,
                    "2026-11-05",
                    InvoiceStatus::Pending,
                    30.0,
                ),
                flow(
                    InvoiceDirection::Received,
                    "2026-11-05",
                    InvoiceStatus::Paid,
                    900.0,
                ),
            ],
            "2026-11",
            "USD",
        );
        assert_eq!(payable.total.converted, 930.0);
        assert_eq!(payable.pending.converted, 30.0);
        assert_eq!(net_balance(&receivable, &payable), -830.0);
        assert_eq!(net_balance(&payable, &receivable), 830.0);
    }

    #[test]
    fn recent_mixes_both_directions_newest_first() {
        let with = |direction, date: &str, id| Invoice {
            id: Some(id),
            direction,
            date: date.into(),
            ..Invoice::new()
        };
        let issued = [
            with(InvoiceDirection::Issued, "2026-11-10", 1),
            with(InvoiceDirection::Issued, "2026-11-01", 2),
        ];
        let received = [
            with(InvoiceDirection::Received, "2026-11-20", 3),
            with(InvoiceDirection::Received, "2026-11-10", 4),
        ];
        let ids: Vec<_> = recent(&issued, &received, 3)
            .iter()
            .map(|i| (i.id.unwrap(), i.direction))
            .collect();
        assert_eq!(
            ids,
            vec![
                (3, InvoiceDirection::Received),
                (4, InvoiceDirection::Received),
                (1, InvoiceDirection::Issued)
            ]
        );
    }

    #[test]
    fn monthly_totals_follow_the_given_months() {
        let invoices = [
            flow(
                InvoiceDirection::Received,
                "2026-11-05",
                InvoiceStatus::Pending,
                30.0,
            ),
            flow(
                InvoiceDirection::Received,
                "2026-10-05",
                InvoiceStatus::Paid,
                20.0,
            ),
            flow(
                InvoiceDirection::Received,
                "2026-11-20",
                InvoiceStatus::Paid,
                5.0,
            ),
        ];
        let months = [
            "2026-10".to_string(),
            "2026-11".to_string(),
            "2026-12".to_string(),
        ];
        assert_eq!(
            monthly_totals(&invoices, &months, "USD"),
            vec![20.0, 35.0, 0.0]
        );
    }

    #[test]
    fn status_wire_values_round_trip_and_unknown_is_pending() {
        for status in InvoiceStatus::ALL {
            assert_eq!(InvoiceStatus::parse(status.as_str()), status);
        }
        assert_eq!(InvoiceStatus::Pending.as_str(), "PENDIENTE");
        assert_eq!(InvoiceStatus::Paid.as_str(), "PAGADA");
        assert_eq!(InvoiceStatus::Void.as_str(), "ANULADA");
        assert_eq!(InvoiceStatus::parse(" pagada "), InvoiceStatus::Paid);
        assert_eq!(InvoiceStatus::parse(""), InvoiceStatus::Pending);
        assert_eq!(InvoiceStatus::parse("ARCHIVADA"), InvoiceStatus::Pending);
        assert_eq!(InvoiceStatus::default(), InvoiceStatus::Pending);
        assert_eq!(Invoice::new().status, InvoiceStatus::Pending);
    }

    #[test]
    fn totals_apply_taxes_on_subtotal_and_convert_to_base() {
        let invoice = Invoice {
            items: vec![
                InvoiceItem {
                    description: "a".into(),
                    quantity: 2.0,
                    unit_price: 50.0,
                    ..InvoiceItem::new()
                },
                InvoiceItem {
                    description: "b".into(),
                    quantity: 1.0,
                    unit_price: 100.0,
                    ..InvoiceItem::new()
                },
            ],
            taxes: vec![
                InvoiceTax {
                    id: None,
                    key: "t1".into(),
                    tax_id: Some(1),
                    name: "IVA".into(),
                    rate: 16.0,
                },
                InvoiceTax {
                    id: None,
                    key: "t2".into(),
                    tax_id: None,
                    name: "Otro".into(),
                    rate: 1.5,
                },
            ],
            currency_code: "USD".into(),
            exchange_rate: 1.0 / 40.0,
            rate_currency_code: "VES".into(),
            rate_currency_symbol: "Bs".into(),
            ..Invoice::new()
        };
        assert_eq!(invoice.subtotal(), 200.0);
        assert!((invoice.taxes_total() - 35.0).abs() < 1e-9);
        assert!((invoice.total() - 235.0).abs() < 1e-9);
        assert!((invoice.total_in_rate_currency() - 9400.0).abs() < 1e-9);
        assert!(invoice.needs_exchange_rate());
        assert!(
            !Invoice {
                rate_currency_code: "usd".into(),
                ..invoice.clone()
            }
            .needs_exchange_rate()
        );
    }

    fn withholding(rate: f64, base: super::super::WithholdingBase) -> InvoiceWithholding {
        InvoiceWithholding {
            id: None,
            withholding_id: None,
            name: "Ret".into(),
            rate,
            base,
            base_tax_key: None,
            subtrahend: None,
            subtrahend_currency_code: String::new(),
            subtrahend_currency_symbol: String::new(),
            subtrahend_kind: crate::domain::SubtrahendKind::None,
            subtrahend_factor: None,
            tax_unit_value: None,
        }
    }

    #[test]
    fn withholdings_use_subtotal_or_taxes_base_and_reduce_amount_due() {
        use super::super::WithholdingBase::{Subtotal, Taxes};
        let invoice = Invoice {
            taxes: vec![InvoiceTax {
                id: None,
                key: "t1".into(),
                tax_id: None,
                name: "IVA".into(),
                rate: 16.0,
            }],
            withholdings: vec![withholding(2.0, Subtotal), withholding(75.0, Taxes)],
            currency_code: "USD".into(),
            exchange_rate: 1.0 / 40.0,
            rate_currency_code: "VES".into(),
            items: vec![InvoiceItem {
                description: "a".into(),
                quantity: 1.0,
                unit_price: 100.0,
                ..InvoiceItem::new()
            }],
            ..Invoice::new()
        };
        // 2% of 100 = 2.00; 75% of 16 = 12.00
        assert_eq!(invoice.total(), 116.0);
        assert_eq!(invoice.withholdings_total(), 14.0);
        assert_eq!(invoice.amount_due(), 102.0);
        assert_eq!(invoice.amount_due_in_rate_currency(), 4080.0);
        assert_eq!(invoice.total_in_rate_currency(), 4640.0);
        assert_eq!(invoice.amount_due_in("VES"), Some(4080.0));
        assert_eq!(invoice.amount_due_in("usd"), Some(102.0));
        assert_eq!(invoice.amount_due_in("EUR"), None);
    }

    #[test]
    fn without_withholdings_amount_due_equals_total() {
        let invoice = priced(("USD", "$"), 1.0, "USD", 50.0);
        assert_eq!(invoice.withholdings_total(), 0.0);
        assert_eq!(invoice.amount_due(), invoice.total());
    }

    #[test]
    fn balances_use_the_net_amount_due() {
        use super::super::WithholdingBase::Subtotal;
        let mut invoice = priced(("USD", "$"), 1.0 / 40.0, "VES", 100.0);
        invoice.withholdings = vec![withholding(10.0, Subtotal)];
        let mut other = priced(("EUR", "€"), 1.0 / 45.0, "VES", 100.0);
        other.withholdings = vec![withholding(10.0, Subtotal)];
        let in_rate = DisplayTotals::of([&invoice], "VES");
        assert_eq!(in_rate.converted, 3600.0);
        let own = DisplayTotals::of([&invoice], "USD");
        assert_eq!(own.converted, 90.0);
        let unknown = DisplayTotals::of([&other], "USD");
        assert_eq!(unknown.others[0].amount, 90.0);
    }

    #[test]
    fn a_ves_note_referenced_to_usdt_totals_in_usdt_like_usd() {
        for code in ["USD", "USDT"] {
            let note = priced(("VES", "Bs"), 40.0, code, 1000.0);
            assert!(note.needs_exchange_rate());
            assert_eq!(note.total_in_rate_currency(), 25.0);
            assert_eq!(note.total_in(code), Some(25.0));
            assert_eq!(note.total_in("VES"), Some(1000.0));
        }
        let usdt = priced(("USDT", "USDT"), 1.0, "USDT", 10.0);
        assert!(!usdt.needs_exchange_rate());
        assert!(
            priced(("VES", "Bs"), 40.0, "usdt", 1.0)
                .total_in("USDT")
                .is_some()
        );
    }

    fn priced(currency: (&str, &str), rate: f64, rate_currency: &str, price: f64) -> Invoice {
        Invoice {
            currency_code: currency.0.into(),
            currency_symbol: currency.1.into(),
            exchange_rate: rate,
            rate_currency_code: rate_currency.into(),
            items: vec![InvoiceItem {
                description: "x".into(),
                quantity: 1.0,
                unit_price: price,
                ..InvoiceItem::new()
            }],
            ..Invoice::new()
        }
    }

    #[test]
    fn rate_is_invoice_units_per_one_reference_unit() {
        let bolivars = priced(("VES", "Bs"), 36.5, "USD", 3650.0);
        assert_eq!(bolivars.total_in_rate_currency(), 100.0);
        assert_eq!(
            priced(("EUR", "€"), 0.92, "USD", 92.0).total_in_rate_currency(),
            100.0
        );
        assert_eq!(
            priced(("VES", "Bs"), 0.0, "USD", 10.0).total_in_rate_currency(),
            0.0
        );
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
        let others = |t: &DisplayTotals| -> Vec<(String, f64)> {
            t.others
                .iter()
                .map(|o| (o.code.clone(), o.amount))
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
        let listed: f64 = fx.iter().map(|i| i.total_in("VES").unwrap()).sum();
        assert_eq!(
            DisplayTotals::of(&fx, "VES").converted,
            super::super::round_money(listed)
        );
    }

    #[test]
    fn printed_lines_add_up_to_printed_total() {
        let invoice = Invoice {
            items: vec![InvoiceItem {
                description: "x".into(),
                quantity: 1.0,
                unit_price: 10.03,
                ..InvoiceItem::new()
            }],
            taxes: vec![
                InvoiceTax {
                    id: None,
                    key: "t2".into(),
                    tax_id: None,
                    name: "IVA".into(),
                    rate: 16.0,
                },
                InvoiceTax {
                    id: None,
                    key: "t2".into(),
                    tax_id: None,
                    name: "IGTF".into(),
                    rate: 3.0,
                },
            ],
            exchange_rate: 1.0 / 36.5,
            ..Invoice::new()
        };
        let amount = crate::domain::format::amount;
        let subtotal = invoice.subtotal();
        let lines: Vec<String> = invoice
            .taxes
            .iter()
            .map(|t| amount(t.amount(subtotal)))
            .collect();
        assert_eq!(
            (amount(subtotal), lines),
            (
                "10,03".to_string(),
                vec!["1,60".to_string(), "0,30".to_string()]
            )
        );
        assert_eq!(amount(invoice.total()), "11,93");
        assert_eq!(
            amount(invoice.total_in_rate_currency()),
            amount(11.93 * 36.5)
        );
        let fractional = InvoiceItem {
            description: "y".into(),
            quantity: 0.333,
            unit_price: 10.0,
            ..InvoiceItem::new()
        };
        assert_eq!(fractional.subtotal(), 3.33);
    }

    #[test]
    fn billable_items_drop_blank_rows_and_trim() {
        let items = vec![
            InvoiceItem {
                description: "  Service  ".into(),
                quantity: 2.0,
                unit_price: 5.0,
                ..InvoiceItem::new()
            },
            InvoiceItem {
                description: "   ".into(),
                ..InvoiceItem::new()
            },
        ];
        let billable = billable_items(&items);
        assert_eq!(billable.len(), 1);
        assert_eq!(billable[0].description, "Service");
        assert_eq!(billable[0].subtotal(), 10.0);
    }

    #[test]
    fn empty_invoice_totals_are_positive_zero() {
        let invoice = Invoice::new();
        assert_eq!(format!("{:.2}", invoice.subtotal()), "0.00");
        assert_eq!(format!("{:.2}", invoice.taxes_total()), "0.00");
        assert_eq!(format!("{:.2}", invoice.total_in_rate_currency()), "0.00");
    }

    #[test]
    fn removing_a_tax_line_drops_only_the_withholdings_that_point_to_it() {
        use super::super::WithholdingBase::{Subtotal, Tax};
        let line = |key: &str| InvoiceTax {
            id: None,
            key: key.into(),
            tax_id: None,
            name: key.into(),
            rate: 16.0,
        };
        let on = |key: &str| InvoiceWithholding {
            base_tax_key: Some(key.into()),
            name: format!("on {key}"),
            ..withholding(100.0, Tax)
        };
        let mut invoice = Invoice {
            taxes: vec![line("t1"), line("t2")],
            withholdings: vec![on("t1"), withholding(2.0, Subtotal), on("t2")],
            ..Invoice::new()
        };
        let dropped = invoice.remove_tax_line(0);
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].name, "on t1");
        assert_eq!(invoice.taxes.len(), 1);
        assert_eq!(invoice.taxes[0].key, "t2");
        assert_eq!(invoice.withholdings.len(), 2);
        assert_eq!(invoice.withholdings[0].base, Subtotal);
        assert_eq!(invoice.withholdings[1].base_tax_key.as_deref(), Some("t2"));
        assert!(invoice.remove_tax_line(9).is_empty());
        assert_eq!(invoice.taxes.len(), 1);
    }

    fn base_note(rate: f64) -> Invoice {
        Invoice {
            amounts_in: AmountsIn::Base,
            currency_code: "VES".into(),
            rate_currency_code: "USD".into(),
            exchange_rate: rate,
            ..Invoice::new()
        }
    }

    fn base_item(unit: f64, base: Option<f64>) -> InvoiceItem {
        InvoiceItem {
            description: "x".into(),
            unit_price: unit,
            base_unit_price: base,
            ..InvoiceItem::new()
        }
    }

    #[test]
    fn base_mode_converts_each_price_and_totals_use_the_converted_ones() {
        let invoice = base_note(40.0);
        let mut items = vec![base_item(0.0, Some(10.0)), base_item(0.0, Some(0.333))];
        invoice.reprice_from_base(&mut items);
        assert_eq!(items[0].unit_price, 400.0);
        assert_eq!(items[1].unit_price, 13.32);
        let note = Invoice { items, ..invoice };
        assert_eq!(note.subtotal(), 413.32);
    }

    #[test]
    fn invoice_mode_leaves_prices_untouched() {
        let invoice = Invoice {
            exchange_rate: 40.0,
            ..Invoice::new()
        };
        let mut items = vec![base_item(7.5, Some(10.0))];
        invoice.reprice_from_base(&mut items);
        assert_eq!(items[0].unit_price, 7.5);
        assert_eq!(Invoice::new().amounts_in, AmountsIn::Invoice);
    }

    #[test]
    fn switching_base_to_invoice_keeps_converted_prices_and_drops_base() {
        let mut invoice = base_note(40.0);
        let mut items = vec![base_item(400.0, Some(10.0))];
        invoice.set_amounts_in(AmountsIn::Invoice, &mut items);
        assert_eq!(invoice.amounts_in, AmountsIn::Invoice);
        assert_eq!(items[0].unit_price, 400.0);
        assert_eq!(items[0].base_unit_price, None);
    }

    #[test]
    fn switching_invoice_to_base_seeds_base_from_the_rate() {
        let mut invoice = Invoice {
            currency_code: "VES".into(),
            rate_currency_code: "USD".into(),
            exchange_rate: 40.0,
            ..Invoice::new()
        };
        let mut items = vec![base_item(400.0, None)];
        invoice.set_amounts_in(AmountsIn::Base, &mut items);
        assert_eq!(invoice.amounts_in, AmountsIn::Base);
        assert_eq!(items[0].base_unit_price, Some(10.0));
        assert_eq!(items[0].unit_price, 400.0);
        let mut no_rate = Invoice {
            exchange_rate: 0.0,
            ..Invoice::new()
        };
        let mut items = vec![base_item(400.0, None)];
        no_rate.set_amounts_in(AmountsIn::Base, &mut items);
        assert_eq!(items[0].base_unit_price, None);
    }

    #[test]
    fn base_mode_with_equal_currencies_is_a_conflict() {
        let same = Invoice {
            amounts_in: AmountsIn::Base,
            ..Invoice::new()
        };
        assert!(same.base_currency_conflict());
        assert!(!base_note(40.0).base_currency_conflict());
        let invoice_mode = Invoice::new();
        assert!(!invoice_mode.base_currency_conflict());
    }
}
