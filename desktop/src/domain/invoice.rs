use super::currency::{DEFAULT_CURRENCY_CODE, DEFAULT_CURRENCY_SYMBOL};
use super::format::ISO_DATE_FORMAT;
use super::{InvoiceItem, InvoiceTax};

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

#[derive(Debug, Clone, PartialEq)]
pub struct Invoice {
    pub id: Option<i64>,
    pub invoice_number: String,
    pub date: String,
    pub client_id: i64,
    pub notes: String,
    pub currency_code: String,
    pub currency_symbol: String,
    pub exchange_rate: f64,
    pub rate_currency_code: String,
    pub rate_currency_symbol: String,
    pub items: Vec<InvoiceItem>,
    pub taxes: Vec<InvoiceTax>,
    pub status: InvoiceStatus,
}

impl Invoice {
    pub fn new() -> Self {
        Self {
            id: None,
            invoice_number: String::new(),
            date: chrono::Local::now().format(ISO_DATE_FORMAT).to_string(),
            client_id: 0,
            notes: String::new(),
            currency_code: DEFAULT_CURRENCY_CODE.to_string(),
            currency_symbol: DEFAULT_CURRENCY_SYMBOL.to_string(),
            exchange_rate: 1.0,
            rate_currency_code: DEFAULT_CURRENCY_CODE.to_string(),
            rate_currency_symbol: DEFAULT_CURRENCY_SYMBOL.to_string(),
            items: Vec::new(),
            taxes: Vec::new(),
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
            match invoice.total_in(code) {
                Some(amount) => totals.converted = super::round_money(totals.converted + amount),
                None => {
                    let key = invoice.currency_code.trim().to_uppercase();
                    match totals.others.iter_mut().find(|o| o.code == key) {
                        Some(other) => {
                            other.amount = super::round_money(other.amount + invoice.total())
                        }
                        None => totals.others.push(CurrencyAmount {
                            code: key,
                            symbol: invoice.currency_symbol.clone(),
                            amount: invoice.total(),
                        }),
                    }
                }
            }
        }
        totals.others.sort_by(|a, b| a.code.cmp(&b.code));
        totals
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
                    tax_id: Some(1),
                    name: "IVA".into(),
                    rate: 16.0,
                },
                InvoiceTax {
                    id: None,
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
                    tax_id: None,
                    name: "IVA".into(),
                    rate: 16.0,
                },
                InvoiceTax {
                    id: None,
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
}
