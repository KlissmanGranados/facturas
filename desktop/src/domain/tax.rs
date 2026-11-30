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
            key: String::new(),
            name: self.name.clone(),
            rate: self.rate,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceTax {
    pub id: Option<i64>,
    pub tax_id: Option<i64>,
    /// Document-local key (`t1`, `t2`...) a withholding on one tax points to.
    pub key: String,
    pub name: String,
    pub rate: f64,
}

/// First free `t<n>` key among `taxes` (`t1`, `t2`...).
pub fn next_tax_key(taxes: &[InvoiceTax]) -> String {
    (1..)
        .map(|n| format!("t{n}"))
        .find(|key| taxes.iter().all(|t| t.key != *key))
        .expect("an unused key always exists")
}

/// Adds `tax` to the document, giving it the first free key when it has none.
pub fn push_tax(taxes: &mut Vec<InvoiceTax>, mut tax: InvoiceTax) {
    if tax.key.trim().is_empty() {
        tax.key = next_tax_key(taxes);
    }
    taxes.push(tax);
}

impl InvoiceTax {
    pub fn amount(&self, base: f64) -> f64 {
        super::round_money(base * self.rate / 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(key: &str) -> InvoiceTax {
        InvoiceTax {
            key: key.into(),
            ..Tax::new().to_invoice_tax()
        }
    }

    #[test]
    fn new_tax_lines_get_the_first_free_key() {
        let mut taxes = Vec::new();
        push_tax(&mut taxes, line(""));
        push_tax(&mut taxes, line(""));
        push_tax(&mut taxes, line(""));
        let keys: Vec<&str> = taxes.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, ["t1", "t2", "t3"]);
        taxes.remove(1);
        push_tax(&mut taxes, line(""));
        assert_eq!(taxes[2].key, "t2");
    }

    #[test]
    fn keys_stay_unique_when_a_loaded_document_has_gaps_or_odd_keys() {
        let mut taxes = vec![line("t2"), line("custom")];
        push_tax(&mut taxes, line(""));
        push_tax(&mut taxes, line(""));
        assert_eq!(taxes[2].key, "t1");
        assert_eq!(taxes[3].key, "t3");
        push_tax(&mut taxes, line("keep"));
        assert_eq!(taxes[4].key, "keep");
    }
}
