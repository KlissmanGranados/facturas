use super::InvoiceDirection;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct InvoiceFilter {
    /// Which list is searched. Not a text filter: it never makes the filter
    /// "active".
    pub direction: InvoiceDirection,
    pub invoice_number: String,
    pub client_document: String,
    pub date_from: String,
    pub date_to: String,
}

impl InvoiceFilter {
    pub fn is_active(&self) -> bool {
        !(self.invoice_number.trim().is_empty()
            && self.client_document.trim().is_empty()
            && self.date_from.trim().is_empty()
            && self.date_to.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_fields_do_not_filter() {
        assert!(!InvoiceFilter::default().is_active());
        let spaces = InvoiceFilter {
            invoice_number: "  ".into(),
            ..InvoiceFilter::default()
        };
        assert!(!spaces.is_active());
        let number = InvoiceFilter {
            invoice_number: "12".into(),
            ..InvoiceFilter::default()
        };
        assert!(number.is_active());
        let received = InvoiceFilter {
            direction: InvoiceDirection::Received,
            ..InvoiceFilter::default()
        };
        assert!(!received.is_active());
    }
}
