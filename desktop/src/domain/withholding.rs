use super::InvoiceTax;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WithholdingBase {
    #[default]
    Subtotal,
    Taxes,
    /// One specific tax line of the document, through its local key.
    Tax,
}

impl WithholdingBase {
    pub fn as_str(self) -> &'static str {
        match self {
            WithholdingBase::Subtotal => "subtotal",
            WithholdingBase::Taxes => "taxes",
            WithholdingBase::Tax => "tax",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "taxes" => WithholdingBase::Taxes,
            "tax" => WithholdingBase::Tax,
            _ => WithholdingBase::Subtotal,
        }
    }
}

/// How a withholding computes its subtrahend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubtrahendKind {
    #[default]
    None,
    /// A typed amount in `subtrahend_currency_code`.
    Fixed,
    /// `U.T. x rate / 100 x factor`, in bolivares, with the U.T. in force on
    /// the issue date.
    TaxUnitFactor,
}

impl SubtrahendKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SubtrahendKind::None => "none",
            SubtrahendKind::Fixed => "fixed",
            SubtrahendKind::TaxUnitFactor => "tax_unit_factor",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "fixed" => SubtrahendKind::Fixed,
            "tax_unit_factor" => SubtrahendKind::TaxUnitFactor,
            _ => SubtrahendKind::None,
        }
    }

    /// Kind of a stored row that predates the field: an amount means `Fixed`.
    pub fn infer_legacy(amount: Option<f64>) -> Self {
        if amount.is_some_and(|value| value > 0.0) {
            SubtrahendKind::Fixed
        } else {
            SubtrahendKind::None
        }
    }
}

/// Default factor of the ISLR subtrahend.
pub const DEFAULT_TAX_UNIT_FACTOR: f64 = 83.3334;

/// Currency the tax unit subtrahend is always expressed in.
const TAX_UNIT_CURRENCY: &str = "VES";
const TAX_UNIT_SYMBOL: &str = "Bs";

/// Tax unit (U.T.) in force on a date, in bolivares.
#[derive(Debug, Clone, PartialEq)]
pub struct TaxUnit {
    pub valid_from: String,
    pub value: f64,
    pub gazette_ref: Option<String>,
}

/// What the editor knows about the U.T. of the issue date.
#[derive(Debug, Clone, PartialEq)]
pub enum TaxUnitFill {
    Value(TaxUnit),
    /// No value for the date (or the lookup failed): warn, never assume 0.
    Unavailable,
}

/// A factor must be a finite number greater than zero.
pub fn valid_factor(factor: f64) -> bool {
    factor.is_finite() && factor > 0.0
}

/// `round(U.T. x rate / 100 x factor, 2)`; the server computes the same.
pub fn tax_unit_subtrahend(tax_unit: f64, rate: f64, factor: f64) -> f64 {
    super::round_money(tax_unit * rate / 100.0 * factor)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Withholding {
    pub id: Option<i64>,
    pub name: String,
    pub rate: f64,
    pub base: WithholdingBase,
    /// Catalog tax a `Tax` base points to.
    pub base_tax_id: Option<i64>,
    /// Optional amount in `subtrahend_currency_code`; `None` when absent.
    pub subtrahend: Option<f64>,
    pub subtrahend_currency_code: String,
    pub subtrahend_currency_symbol: String,
    pub subtrahend_kind: SubtrahendKind,
    /// Factor of a `TaxUnitFactor` subtrahend.
    pub subtrahend_factor: Option<f64>,
    pub is_default: bool,
    pub active: bool,
}

impl Withholding {
    /// The subtrahend when it actually subtracts something (zero means none).
    pub fn effective_subtrahend(&self) -> Option<f64> {
        self.subtrahend.filter(|value| *value > 0.0)
    }

    /// A tax unit subtrahend needs a valid factor to be saved.
    pub fn factor_invalid(&self) -> bool {
        self.subtrahend_kind == SubtrahendKind::TaxUnitFactor
            && !self.subtrahend_factor.is_some_and(valid_factor)
    }

    /// Switches the kind, giving a tax unit subtrahend its default factor.
    pub fn set_kind(&mut self, kind: SubtrahendKind) {
        self.subtrahend_kind = kind;
        if kind == SubtrahendKind::TaxUnitFactor && self.subtrahend_factor.is_none() {
            self.subtrahend_factor = Some(DEFAULT_TAX_UNIT_FACTOR);
        }
    }

    pub fn new() -> Self {
        Self {
            id: None,
            name: String::new(),
            rate: 0.0,
            base: WithholdingBase::Subtotal,
            base_tax_id: None,
            subtrahend: None,
            subtrahend_currency_code: DEFAULT_SUBTRAHEND_CURRENCY.into(),
            subtrahend_currency_symbol: DEFAULT_SUBTRAHEND_SYMBOL.into(),
            subtrahend_kind: SubtrahendKind::None,
            subtrahend_factor: None,
            is_default: false,
            active: true,
        }
    }

    /// Snapshot of this catalog withholding for a document with `taxes`. A
    /// `Tax` base needs the document to carry that catalog tax; its
    /// `base_tax_id` becomes the key of that document tax line.
    pub fn to_invoice_withholding(
        &self,
        taxes: &[InvoiceTax],
    ) -> Result<InvoiceWithholding, BaseTaxMissing> {
        let base_tax_key = match self.base {
            WithholdingBase::Tax => {
                let tax_id = self.base_tax_id.ok_or(BaseTaxMissing)?;
                let line = taxes
                    .iter()
                    .find(|t| t.tax_id == Some(tax_id))
                    .ok_or(BaseTaxMissing)?;
                Some(line.key.clone())
            }
            _ => None,
        };
        Ok(InvoiceWithholding {
            id: None,
            withholding_id: self.id,
            name: self.name.clone(),
            rate: self.rate,
            base: self.base,
            base_tax_key,
            subtrahend: self.subtrahend,
            subtrahend_currency_code: self.subtrahend_currency_code.clone(),
            subtrahend_currency_symbol: self.subtrahend_currency_symbol.clone(),
            subtrahend_kind: self.subtrahend_kind,
            subtrahend_factor: self.subtrahend_factor,
            tax_unit_value: None,
        })
    }
}

/// A `Tax`-base withholding cannot be applied: the document has no line of
/// its tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BaseTaxMissing;

/// Currency a new catalog withholding subtrahend starts in.
pub const DEFAULT_SUBTRAHEND_CURRENCY: &str = "VES";
/// Symbol of `DEFAULT_SUBTRAHEND_CURRENCY`.
pub const DEFAULT_SUBTRAHEND_SYMBOL: &str = "Bs";

/// Prefix every withholding row label carries.
pub const NAME_PREFIX: &str = "Ret.";

/// `Ret. {name}`, unless the trimmed name already starts with `Ret.`
/// (case-insensitive). Mirrors the backend `prefixed_name`.
pub fn prefixed_name(name: &str) -> String {
    let name = name.trim();
    let has_prefix = name
        .get(..NAME_PREFIX.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(NAME_PREFIX));
    if has_prefix {
        name.to_string()
    } else {
        format!("{NAME_PREFIX} {name}")
    }
}

/// Invoice currencies needed to convert a subtrahend. `exchange_rate` is
/// invoice-currency units per 1 rate-currency unit.
#[derive(Debug, Clone, Copy)]
pub struct RateContext<'a> {
    pub currency: &'a str,
    pub rate_currency: &'a str,
    pub exchange_rate: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceWithholding {
    pub id: Option<i64>,
    pub withholding_id: Option<i64>,
    pub name: String,
    pub rate: f64,
    pub base: WithholdingBase,
    /// Key of the document tax line a `Tax` base points to.
    pub base_tax_key: Option<String>,
    /// Amount in `subtrahend_currency_code`, whatever the invoice currency is.
    pub subtrahend: Option<f64>,
    pub subtrahend_currency_code: String,
    pub subtrahend_currency_symbol: String,
    pub subtrahend_kind: SubtrahendKind,
    /// Factor snapshot of a `TaxUnitFactor` subtrahend.
    pub subtrahend_factor: Option<f64>,
    /// U.T. in force on the issue date; `None` until it is known.
    pub tax_unit_value: Option<f64>,
}

impl InvoiceWithholding {
    /// The subtrahend when it actually subtracts something (zero means none).
    /// A tax unit subtrahend is computed from the U.T.; the others are the
    /// stored amount.
    pub fn effective_subtrahend(&self) -> Option<f64> {
        match self.subtrahend_kind {
            SubtrahendKind::TaxUnitFactor => {
                self.tax_unit_subtrahend().filter(|value| *value > 0.0)
            }
            _ => self.subtrahend.filter(|value| *value > 0.0),
        }
    }

    /// `U.T. x rate / 100 x factor` once both the U.T. and a valid factor are
    /// known.
    pub fn tax_unit_subtrahend(&self) -> Option<f64> {
        let factor = self.subtrahend_factor.filter(|f| valid_factor(*f))?;
        Some(tax_unit_subtrahend(self.tax_unit_value?, self.rate, factor))
    }

    /// Symbol of the currency the subtrahend is expressed in.
    pub fn subtrahend_symbol(&self) -> &str {
        match self.subtrahend_kind {
            SubtrahendKind::TaxUnitFactor => TAX_UNIT_SYMBOL,
            _ => &self.subtrahend_currency_symbol,
        }
    }

    /// Currency the subtrahend is expressed in.
    pub fn subtrahend_currency(&self) -> &str {
        match self.subtrahend_kind {
            SubtrahendKind::TaxUnitFactor => TAX_UNIT_CURRENCY,
            _ => self.subtrahend_currency_code.trim(),
        }
    }

    /// Subtrahend in the invoice currency: as is when it is in the invoice
    /// currency, times the exchange rate when it is in the rate currency,
    /// otherwise not convertible.
    pub fn converted_subtrahend(&self, ctx: &RateContext) -> Option<f64> {
        let subtrahend = self.effective_subtrahend()?;
        let code = self.subtrahend_currency();
        if code.eq_ignore_ascii_case(ctx.currency.trim()) {
            Some(subtrahend)
        } else if code.eq_ignore_ascii_case(ctx.rate_currency.trim()) {
            Some(subtrahend * ctx.exchange_rate)
        } else {
            None
        }
    }

    /// Has a subtrahend whose currency neither the invoice currency nor the
    /// rate currency matches.
    pub fn subtrahend_unavailable(&self, ctx: &RateContext) -> bool {
        self.effective_subtrahend().is_some() && self.converted_subtrahend(ctx).is_none()
    }

    /// The document tax line this `Tax`-base withholding points to.
    pub fn base_tax<'a>(&self, taxes: &'a [InvoiceTax]) -> Option<&'a InvoiceTax> {
        let key = self.base_tax_key.as_deref()?;
        taxes.iter().find(|t| t.key == key)
    }

    /// A `Tax` base whose tax line is not in the document.
    pub fn base_tax_missing(&self, taxes: &[InvoiceTax]) -> bool {
        self.base == WithholdingBase::Tax && self.base_tax(taxes).is_none()
    }

    /// `rate%` of the invoice subtotal, of its taxes total or of one tax line
    /// (rounded as printed), per `base`, minus the converted subtrahend (never
    /// below zero); one final rounding. A missing tax line withholds nothing.
    pub fn amount(
        &self,
        subtotal: f64,
        taxes_total: f64,
        taxes: &[InvoiceTax],
        ctx: &RateContext,
    ) -> f64 {
        let base = match self.base {
            WithholdingBase::Subtotal => subtotal,
            WithholdingBase::Taxes => taxes_total,
            WithholdingBase::Tax => match self.base_tax(taxes) {
                Some(line) => line.amount(subtotal),
                None => return 0.0,
            },
        };
        let converted = self.converted_subtrahend(ctx).unwrap_or(0.0);
        super::round_money((base * self.rate / 100.0 - converted).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Invoice, InvoiceItem};

    fn islr_in(subtrahend: Option<f64>, code: &str, symbol: &str) -> InvoiceWithholding {
        InvoiceWithholding {
            id: None,
            withholding_id: Some(1),
            name: "Ret. ISLR".into(),
            rate: 3.0,
            base: WithholdingBase::Subtotal,
            base_tax_key: None,
            subtrahend,
            subtrahend_currency_code: code.into(),
            subtrahend_currency_symbol: symbol.into(),
            subtrahend_kind: SubtrahendKind::infer_legacy(subtrahend),
            subtrahend_factor: None,
            tax_unit_value: None,
        }
    }

    fn islr(subtrahend: Option<f64>) -> InvoiceWithholding {
        islr_in(subtrahend, "VES", "Bs")
    }

    fn ctx<'a>(currency: &'a str, rate_currency: &'a str, rate: f64) -> RateContext<'a> {
        RateContext {
            currency,
            rate_currency,
            exchange_rate: rate,
        }
    }

    #[test]
    fn ves_invoice_subtracts_the_subtrahend_as_is() {
        let w = islr(Some(400.0));
        let c = ctx("ves", "USD", 40.0);
        assert_eq!(w.converted_subtrahend(&c), Some(400.0));
        // 3% of 20000 = 600 - 400
        assert_eq!(w.amount(20000.0, 0.0, &[], &c), 200.0);
    }

    #[test]
    fn usd_invoice_with_ves_rate_converts_with_the_invoice_rate() {
        let w = islr(Some(400.0));
        let c = ctx("USD", "VES", 0.025);
        assert_eq!(w.converted_subtrahend(&c), Some(10.0));
        assert_eq!(w.amount(1000.0, 0.0, &[], &c), 20.0);
        let other = ctx("USD", "VES", 0.02);
        assert_eq!(w.amount(1000.0, 0.0, &[], &other), 22.0);
    }

    #[test]
    fn usd_subtrahend_on_a_ves_invoice_uses_the_rate_currency() {
        let w = islr_in(Some(10.0), "usd", "$");
        let c = ctx("VES", "USD", 40.0);
        assert_eq!(w.converted_subtrahend(&c), Some(400.0));
        // 3% of 100000 = 3000 - 400
        assert_eq!(w.amount(100000.0, 0.0, &[], &c), 2600.0);
        assert!(!w.subtrahend_unavailable(&c));
    }

    #[test]
    fn same_currency_as_the_invoice_is_used_as_is() {
        let w = islr_in(Some(5.0), "EUR", "€");
        let c = ctx("eur", "USD", 1.1);
        assert_eq!(w.converted_subtrahend(&c), Some(5.0));
        assert_eq!(w.amount(1000.0, 0.0, &[], &c), 25.0);
    }

    #[test]
    fn not_convertible_when_the_currency_is_neither_invoice_nor_rate() {
        let w = islr_in(Some(5.0), "EUR", "€");
        for c in [ctx("USD", "VES", 0.025), ctx("USD", "EUR2", 1.1)] {
            assert_eq!(w.converted_subtrahend(&c), None);
            assert!(w.subtrahend_unavailable(&c));
        }
        assert!(!islr_in(None, "EUR", "€").subtrahend_unavailable(&ctx("USD", "VES", 1.0)));
        assert!(!islr_in(Some(0.0), "EUR", "€").subtrahend_unavailable(&ctx("USD", "VES", 1.0)));
    }

    #[test]
    fn subtrahend_larger_than_the_amount_floors_at_zero() {
        let w = islr(Some(5000.0));
        assert_eq!(w.amount(1000.0, 0.0, &[], &ctx("VES", "USD", 40.0)), 0.0);
    }

    #[test]
    fn without_subtrahend_the_amount_is_unchanged() {
        let w = islr(None);
        assert_eq!(w.amount(1000.0, 0.0, &[], &ctx("USD", "EUR", 1.1)), 30.0);
        assert_eq!(
            islr(Some(0.0)).amount(1000.0, 0.0, &[], &ctx("USD", "VES", 0.025)),
            30.0
        );
    }

    #[test]
    fn invoice_totals_and_blocking_use_the_rule() {
        let mut invoice = Invoice {
            currency_code: "USD".into(),
            rate_currency_code: "VES".into(),
            exchange_rate: 0.025,
            items: vec![InvoiceItem {
                description: "a".into(),
                quantity: 1.0,
                unit_price: 1000.0,
                ..InvoiceItem::new()
            }],
            withholdings: vec![islr(Some(400.0))],
            ..Invoice::new()
        };
        assert_eq!(invoice.withholdings_total(), 20.0);
        assert_eq!(invoice.amount_due(), 980.0);
        assert!(invoice.unconvertible_withholdings().is_empty());
        invoice.rate_currency_code = "EUR".into();
        assert_eq!(invoice.unconvertible_withholdings().len(), 1);
    }

    #[test]
    fn snapshot_keeps_the_catalog_subtrahend_and_its_currency() {
        let catalog = Withholding {
            subtrahend: Some(10.0),
            subtrahend_currency_code: "USD".into(),
            subtrahend_currency_symbol: "$".into(),
            ..Withholding::new()
        };
        let snapshot = catalog.to_invoice_withholding(&[]).unwrap();
        assert_eq!(snapshot.subtrahend, Some(10.0));
        assert_eq!(snapshot.subtrahend_currency_code, "USD");
        assert_eq!(snapshot.subtrahend_currency_symbol, "$");
        let fresh = Withholding::new();
        assert_eq!(fresh.subtrahend_currency_code, "VES");
        assert_eq!(fresh.subtrahend_currency_symbol, "Bs");
    }

    fn iva(key: &str, rate: f64) -> InvoiceTax {
        InvoiceTax {
            id: None,
            tax_id: Some(7),
            key: key.into(),
            name: "IVA".into(),
            rate,
        }
    }

    fn on_tax(rate: f64, key: Option<&str>, subtrahend: Option<f64>) -> InvoiceWithholding {
        InvoiceWithholding {
            base: WithholdingBase::Tax,
            base_tax_key: key.map(String::from),
            rate,
            subtrahend,
            ..islr(None)
        }
    }

    #[test]
    fn tax_base_withholds_a_share_of_the_matching_tax_line() {
        let taxes = [iva("t1", 16.0)];
        let c = ctx("VES", "USD", 40.0);
        let amount = |rate| on_tax(rate, Some("t1"), None).amount(1000.0, 160.0, &taxes, &c);
        assert_eq!(amount(75.0), 120.0);
        assert_eq!(amount(100.0), 160.0);
        assert_eq!(amount(0.0), 0.0);
    }

    #[test]
    fn tax_base_picks_the_line_by_key_not_by_position_or_catalog_id() {
        let mut other = iva("t2", 8.0);
        other.tax_id = Some(7);
        let taxes = [other, iva("t1", 16.0)];
        let c = ctx("VES", "USD", 40.0);
        let w = on_tax(100.0, Some("t1"), None);
        assert_eq!(w.amount(1000.0, 240.0, &taxes, &c), 160.0);
    }

    #[test]
    fn tax_base_subtracts_the_subtrahend_and_clamps_at_zero() {
        let taxes = [iva("t1", 16.0)];
        let c = ctx("VES", "USD", 40.0);
        assert_eq!(
            on_tax(100.0, Some("t1"), Some(60.0)).amount(1000.0, 160.0, &taxes, &c),
            100.0
        );
        assert_eq!(
            on_tax(75.0, Some("t1"), Some(500.0)).amount(1000.0, 160.0, &taxes, &c),
            0.0
        );
    }

    #[test]
    fn tax_base_rounds_the_tax_line_before_applying_the_rate() {
        let taxes = [iva("t1", 16.0)];
        let c = ctx("VES", "USD", 40.0);
        // 16% of 10.05 = 1.608 -> 1.61; 1.61 * 50% = 0.805 -> 0.81 (0.8)
        let w = on_tax(50.0, Some("t1"), None);
        assert_eq!(w.amount(10.05, 1.61, &taxes, &c), 0.81);
    }

    #[test]
    fn tax_base_without_a_matching_line_is_unresolved_and_amounts_to_zero() {
        let taxes = [iva("t1", 16.0)];
        let c = ctx("VES", "USD", 40.0);
        for key in [Some("t9"), None] {
            let w = on_tax(100.0, key, None);
            assert!(w.base_tax_missing(&taxes));
            assert_eq!(w.amount(1000.0, 160.0, &taxes, &c), 0.0);
        }
        assert!(!on_tax(100.0, Some("t1"), None).base_tax_missing(&taxes));
        assert!(!islr(None).base_tax_missing(&[]));
    }

    #[test]
    fn subtotal_and_taxes_bases_are_unchanged_by_the_tax_lines() {
        let taxes = [iva("t1", 16.0)];
        let c = ctx("VES", "USD", 40.0);
        let sub = InvoiceWithholding {
            rate: 2.0,
            ..islr(None)
        };
        assert_eq!(sub.amount(1000.0, 160.0, &taxes, &c), 20.0);
        let on_taxes = InvoiceWithholding {
            base: WithholdingBase::Taxes,
            rate: 75.0,
            ..islr(Some(30.0))
        };
        assert_eq!(on_taxes.amount(1000.0, 160.0, &taxes, &c), 90.0);
        assert_eq!(
            WithholdingBase::parse("subtotal"),
            WithholdingBase::Subtotal
        );
        assert_eq!(WithholdingBase::parse("taxes"), WithholdingBase::Taxes);
        assert_eq!(WithholdingBase::parse("tax"), WithholdingBase::Tax);
        assert_eq!(WithholdingBase::Tax.as_str(), "tax");
    }

    #[test]
    fn applying_a_catalog_tax_withholding_maps_the_catalog_id_to_the_document_key() {
        let catalog = Withholding {
            id: Some(3),
            rate: 100.0,
            base: WithholdingBase::Tax,
            base_tax_id: Some(7),
            ..Withholding::new()
        };
        let taxes = [
            InvoiceTax {
                tax_id: Some(1),
                ..iva("t1", 8.0)
            },
            iva("t2", 16.0),
        ];
        let applied = catalog.to_invoice_withholding(&taxes).unwrap();
        assert_eq!(applied.base, WithholdingBase::Tax);
        assert_eq!(applied.base_tax_key.as_deref(), Some("t2"));
        assert_eq!(applied.withholding_id, Some(3));
    }

    #[test]
    fn applying_a_catalog_tax_withholding_without_its_tax_in_the_document_is_rejected() {
        let catalog = Withholding {
            base: WithholdingBase::Tax,
            base_tax_id: Some(7),
            ..Withholding::new()
        };
        assert_eq!(catalog.to_invoice_withholding(&[]), Err(BaseTaxMissing));
        let unrelated = [InvoiceTax {
            tax_id: Some(1),
            ..iva("t1", 16.0)
        }];
        assert_eq!(
            catalog.to_invoice_withholding(&unrelated),
            Err(BaseTaxMissing)
        );
        let orphan = Withholding {
            base_tax_id: None,
            ..catalog
        };
        assert_eq!(
            orphan.to_invoice_withholding(&[iva("t1", 16.0)]),
            Err(BaseTaxMissing)
        );
    }

    #[test]
    fn other_bases_apply_without_any_tax_and_drop_the_tax_reference() {
        let catalog = Withholding {
            base: WithholdingBase::Taxes,
            base_tax_id: Some(7),
            ..Withholding::new()
        };
        let applied = catalog.to_invoice_withholding(&[]).unwrap();
        assert_eq!(applied.base_tax_key, None);
    }

    fn tuf(ut: Option<f64>, factor: Option<f64>, rate: f64) -> InvoiceWithholding {
        InvoiceWithholding {
            rate,
            subtrahend_kind: SubtrahendKind::TaxUnitFactor,
            subtrahend_factor: factor,
            tax_unit_value: ut,
            ..islr(None)
        }
    }

    #[test]
    fn tax_unit_factor_subtrahend_comes_from_the_tax_unit_value() {
        let w = tuf(Some(43.0), Some(83.3334), 3.0);
        assert_eq!(w.effective_subtrahend(), Some(107.5));
        let c = ctx("VES", "USD", 40.0);
        // 3% of 10000 = 300 - 107.50
        assert_eq!(w.amount(10000.0, 0.0, &[], &c), 192.5);
    }

    #[test]
    fn tax_unit_factor_clamps_a_small_base_to_zero() {
        let w = tuf(Some(43.0), Some(83.3334), 3.0);
        assert_eq!(w.amount(1000.0, 0.0, &[], &ctx("VES", "USD", 40.0)), 0.0);
    }

    #[test]
    fn tax_unit_factor_converts_the_ves_subtrahend_to_the_invoice_currency() {
        let w = tuf(Some(43.0), Some(83.3334), 3.0);
        let c = ctx("USD", "VES", 0.025);
        assert_eq!(w.converted_subtrahend(&c), Some(107.5 * 0.025));
        assert!(!w.subtrahend_unavailable(&c));
        assert!(w.subtrahend_unavailable(&ctx("USD", "EUR", 1.1)));
    }

    #[test]
    fn tax_unit_factor_without_the_value_subtracts_nothing_and_is_flagged() {
        let w = tuf(None, Some(83.3334), 3.0);
        assert_eq!(w.effective_subtrahend(), None);
        assert_eq!(w.amount(1000.0, 0.0, &[], &ctx("VES", "USD", 40.0)), 30.0);
    }

    #[test]
    fn fixed_and_none_compute_exactly_as_before() {
        let c = ctx("VES", "USD", 40.0);
        let fixed = InvoiceWithholding {
            subtrahend_kind: SubtrahendKind::Fixed,
            // A stray factor and U.T. never change a fixed subtrahend.
            subtrahend_factor: Some(83.3334),
            tax_unit_value: Some(43.0),
            ..islr(Some(400.0))
        };
        assert_eq!(fixed.effective_subtrahend(), Some(400.0));
        assert_eq!(fixed.amount(20000.0, 0.0, &[], &c), 200.0);
        let none = InvoiceWithholding {
            subtrahend_kind: SubtrahendKind::None,
            tax_unit_value: Some(43.0),
            ..islr(None)
        };
        assert_eq!(none.effective_subtrahend(), None);
        assert_eq!(none.amount(20000.0, 0.0, &[], &c), 600.0);
    }

    #[test]
    fn factor_validation_accepts_only_finite_positive_numbers() {
        assert!(valid_factor(83.3334));
        assert!(valid_factor(0.0001));
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(!valid_factor(bad), "{bad}");
        }
        assert_eq!(DEFAULT_TAX_UNIT_FACTOR, 83.3334);
    }

    #[test]
    fn kind_parses_the_wire_names_and_falls_back_to_none() {
        assert_eq!(SubtrahendKind::parse("fixed"), SubtrahendKind::Fixed);
        assert_eq!(
            SubtrahendKind::parse("tax_unit_factor"),
            SubtrahendKind::TaxUnitFactor
        );
        assert_eq!(SubtrahendKind::parse("none"), SubtrahendKind::None);
        assert_eq!(SubtrahendKind::parse(""), SubtrahendKind::None);
        assert_eq!(SubtrahendKind::TaxUnitFactor.as_str(), "tax_unit_factor");
    }

    #[test]
    fn snapshot_of_a_tax_unit_catalog_withholding_keeps_kind_and_factor_without_a_value() {
        let catalog = Withholding {
            subtrahend_kind: SubtrahendKind::TaxUnitFactor,
            subtrahend_factor: Some(83.3334),
            ..Withholding::new()
        };
        let applied = catalog.to_invoice_withholding(&[]).unwrap();
        assert_eq!(applied.subtrahend_kind, SubtrahendKind::TaxUnitFactor);
        assert_eq!(applied.subtrahend_factor, Some(83.3334));
        assert_eq!(applied.tax_unit_value, None);
    }
}
