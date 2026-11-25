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
    pub is_default: bool,
    pub active: bool,
}

impl Withholding {
    pub fn new() -> Self {
        Self {
            id: None,
            name: String::new(),
            rate: 0.0,
            base: WithholdingBase::Subtotal,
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
}

impl InvoiceWithholding {
    /// `rate%` of the invoice subtotal or of its taxes total, per `base`.
    pub fn amount(&self, subtotal: f64, taxes_total: f64) -> f64 {
        let base = match self.base {
            WithholdingBase::Subtotal => subtotal,
            WithholdingBase::Taxes => taxes_total,
        };
        super::round_money(base * self.rate / 100.0)
    }
}
