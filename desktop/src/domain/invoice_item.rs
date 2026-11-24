#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceItem {
    pub id: Option<i64>,
    pub invoice_id: Option<i64>,
    pub description: String,
    pub quantity: f64,
    pub unit_price: f64,
}

impl InvoiceItem {
    pub fn new() -> Self {
        Self {
            id: None,
            invoice_id: None,
            description: String::new(),
            quantity: 1.0,
            unit_price: 0.0,
        }
    }

    pub fn subtotal(&self) -> f64 {
        super::round_money(self.quantity * self.unit_price)
    }
}
