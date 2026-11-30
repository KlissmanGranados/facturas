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
    pub is_default: bool,
    pub active: bool,
}

impl Withholding {
    /// The subtrahend when it actually subtracts something (zero means none).
    pub fn effective_subtrahend(&self) -> Option<f64> {
        self.subtrahend.filter(|value| *value > 0.0)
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
}

impl InvoiceWithholding {
    /// The subtrahend when it actually subtracts something (zero means none).
    pub fn effective_subtrahend(&self) -> Option<f64> {
        self.subtrahend.filter(|value| *value > 0.0)
    }

    /// Subtrahend in the invoice currency: as is when it is in the invoice
    /// currency, times the exchange rate when it is in the rate currency,
    /// otherwise not convertible.
    pub fn converted_subtrahend(&self, ctx: &RateContext) -> Option<f64> {
        let subtrahend = self.effective_subtrahend()?;
        let code = self.subtrahend_currency_code.trim();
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
        let sub = InvoiceWithholding { rate: 2.0, ..islr(None) };
        assert_eq!(sub.amount(1000.0, 160.0, &taxes, &c), 20.0);
        let on_taxes = InvoiceWithholding {
            base: WithholdingBase::Taxes,
            rate: 75.0,
            ..islr(Some(30.0))
        };
        assert_eq!(on_taxes.amount(1000.0, 160.0, &taxes, &c), 90.0);
        assert_eq!(WithholdingBase::parse("subtotal"), WithholdingBase::Subtotal);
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
            InvoiceTax { tax_id: Some(1), ..iva("t1", 8.0) },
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
        let unrelated = [InvoiceTax { tax_id: Some(1), ..iva("t1", 16.0) }];
        assert_eq!(catalog.to_invoice_withholding(&unrelated), Err(BaseTaxMissing));
        let orphan = Withholding { base_tax_id: None, ..catalog };
        assert_eq!(orphan.to_invoice_withholding(&[iva("t1", 16.0)]), Err(BaseTaxMissing));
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
}
