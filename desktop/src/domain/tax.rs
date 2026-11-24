#[derive(Debug, Clone, PartialEq)]
pub struct Tax {
    pub id: Option<i64>,
    pub name: String,
    pub rate: f64,
    pub is_default: bool,
    pub active: bool,
}

impl Tax {
    pub fn new() -> Self {
        Self {
            id: None,
            name: String::new(),
            rate: 0.0,
            is_default: false,
            active: true,
        }
    }

    pub fn to_invoice_tax(&self) -> InvoiceTax {
        InvoiceTax {
            id: None,
            tax_id: self.id,
            name: self.name.clone(),
            rate: self.rate,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceTax {
    pub id: Option<i64>,
    pub tax_id: Option<i64>,
    pub name: String,
    pub rate: f64,
}

impl InvoiceTax {
    pub fn amount(&self, base: f64) -> f64 {
        super::round_money(base * self.rate / 100.0)
    }
}
