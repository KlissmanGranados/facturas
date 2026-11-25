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
    /// Optional amount in VES (`SUBTRAHEND_CURRENCY`); `None` when absent.
    pub subtrahend: Option<f64>,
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
        }
    }
}

/// Currency the withholding subtrahend is always expressed in.
pub const SUBTRAHEND_CURRENCY: &str = "VES";
/// Symbol shown next to a subtrahend amount.
pub const SUBTRAHEND_SYMBOL: &str = "Bs";

/// Invoice currencies needed to convert a VES subtrahend. `exchange_rate` is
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
    /// Amount in VES (`SUBTRAHEND_CURRENCY`), whatever the invoice currency is.
    pub subtrahend: Option<f64>,
}

impl InvoiceWithholding {
    /// The subtrahend when it actually subtracts something (zero means none).
    pub fn effective_subtrahend(&self) -> Option<f64> {
        self.subtrahend.filter(|value| *value > 0.0)
    }

    /// Subtrahend in the invoice currency: as is for a VES invoice, times the
    /// exchange rate when the rate currency is VES, otherwise not convertible.
    pub fn converted_subtrahend(&self, ctx: &RateContext) -> Option<f64> {
        let subtrahend = self.effective_subtrahend()?;
        if ctx
            .currency
            .trim()
            .eq_ignore_ascii_case(SUBTRAHEND_CURRENCY)
        {
            Some(subtrahend)
        } else if ctx
            .rate_currency
            .trim()
            .eq_ignore_ascii_case(SUBTRAHEND_CURRENCY)
        {
            Some(subtrahend * ctx.exchange_rate)
        } else {
            None
        }
    }

    /// Has a subtrahend that neither invoice currency can convert.
    pub fn subtrahend_needs_ves(&self, ctx: &RateContext) -> bool {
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

    fn islr(subtrahend: Option<f64>) -> InvoiceWithholding {
        InvoiceWithholding {
            id: None,
            withholding_id: Some(1),
            name: "Ret. ISLR".into(),
            rate: 3.0,
            base: WithholdingBase::Subtotal,
            subtrahend,
        }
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
        // A different rate recalculates; the stored VES subtrahend is untouched.
        let other = ctx("USD", "VES", 0.02);
        assert_eq!(w.amount(1000.0, 0.0, &other), 22.0);
    }

    #[test]
    fn not_convertible_without_ves_on_either_side() {
        let w = islr(Some(400.0));
        let c = ctx("USD", "EUR", 1.1);
        assert_eq!(w.converted_subtrahend(&c), None);
        assert!(w.subtrahend_needs_ves(&c));
        assert!(!islr(None).subtrahend_needs_ves(&c));
        assert!(!islr(Some(0.0)).subtrahend_needs_ves(&c));
        assert!(!w.subtrahend_needs_ves(&ctx("USD", "VES", 0.025)));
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
    fn snapshot_keeps_the_catalog_subtrahend() {
        let catalog = Withholding {
            subtrahend: Some(400.0),
            ..Withholding::new()
        };
        assert_eq!(catalog.to_invoice_withholding().subtrahend, Some(400.0));
    }
}
