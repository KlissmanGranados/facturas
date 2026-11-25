#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WithholdingBase {
    #[default]
    Subtotal,
    Taxes,
}

impl WithholdingBase {
    pub fn as_str(self) -> &'static str {
        match self {
            WithholdingBase::Subtotal => "subtotal",
            WithholdingBase::Taxes => "taxes",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "taxes" => WithholdingBase::Taxes,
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
            subtrahend: None,
            subtrahend_currency_code: DEFAULT_SUBTRAHEND_CURRENCY.into(),
            subtrahend_currency_symbol: DEFAULT_SUBTRAHEND_SYMBOL.into(),
            is_default: false,
            active: true,
        }
    }

    pub fn to_invoice_withholding(&self) -> InvoiceWithholding {
        InvoiceWithholding {
            id: None,
            withholding_id: self.id,
            name: self.name.clone(),
            rate: self.rate,
            base: self.base,
            subtrahend: self.subtrahend,
            subtrahend_currency_code: self.subtrahend_currency_code.clone(),
            subtrahend_currency_symbol: self.subtrahend_currency_symbol.clone(),
        }
    }
}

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

    /// `rate%` of the invoice subtotal or of its taxes total, per `base`,
    /// minus the converted subtrahend (never below zero); one final rounding.
    pub fn amount(&self, subtotal: f64, taxes_total: f64, ctx: &RateContext) -> f64 {
        let base = match self.base {
            WithholdingBase::Subtotal => subtotal,
            WithholdingBase::Taxes => taxes_total,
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
        assert_eq!(w.amount(20000.0, 0.0, &c), 200.0);
    }

    #[test]
    fn usd_invoice_with_ves_rate_converts_with_the_invoice_rate() {
        let w = islr(Some(400.0));
        let c = ctx("USD", "VES", 0.025);
        assert_eq!(w.converted_subtrahend(&c), Some(10.0));
        assert_eq!(w.amount(1000.0, 0.0, &c), 20.0);
        let other = ctx("USD", "VES", 0.02);
        assert_eq!(w.amount(1000.0, 0.0, &other), 22.0);
    }

    #[test]
    fn usd_subtrahend_on_a_ves_invoice_uses_the_rate_currency() {
        let w = islr_in(Some(10.0), "usd", "$");
        let c = ctx("VES", "USD", 40.0);
        assert_eq!(w.converted_subtrahend(&c), Some(400.0));
        // 3% of 100000 = 3000 - 400
        assert_eq!(w.amount(100000.0, 0.0, &c), 2600.0);
        assert!(!w.subtrahend_unavailable(&c));
    }

    #[test]
    fn same_currency_as_the_invoice_is_used_as_is() {
        let w = islr_in(Some(5.0), "EUR", "€");
        let c = ctx("eur", "USD", 1.1);
        assert_eq!(w.converted_subtrahend(&c), Some(5.0));
        assert_eq!(w.amount(1000.0, 0.0, &c), 25.0);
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
        assert_eq!(w.amount(1000.0, 0.0, &ctx("VES", "USD", 40.0)), 0.0);
    }

    #[test]
    fn without_subtrahend_the_amount_is_unchanged() {
        let w = islr(None);
        assert_eq!(w.amount(1000.0, 0.0, &ctx("USD", "EUR", 1.1)), 30.0);
        assert_eq!(
            islr(Some(0.0)).amount(1000.0, 0.0, &ctx("USD", "VES", 0.025)),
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
        let snapshot = catalog.to_invoice_withholding();
        assert_eq!(snapshot.subtrahend, Some(10.0));
        assert_eq!(snapshot.subtrahend_currency_code, "USD");
        assert_eq!(snapshot.subtrahend_currency_symbol, "$");
        let fresh = Withholding::new();
        assert_eq!(fresh.subtrahend_currency_code, "VES");
        assert_eq!(fresh.subtrahend_currency_symbol, "Bs");
    }
}
