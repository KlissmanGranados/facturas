//! Localized texts and number/date formats of the invoice PDF. Formats mirror
//! the web client (`Intl` with `es-VE` and `en-US`).

use chrono::NaiveDate;

use crate::domain::invoice::InvoiceDirection;
use crate::domain::settings::Language;

const MONEY_DECIMALS: usize = 2;
const RATE_MIN_DECIMALS: usize = 2;
const RATE_MAX_DECIMALS: usize = 4;
const QUANTITY_MAX_DECIMALS: usize = 4;
const PERCENT_MAX_DECIMALS: usize = 2;
const DIGIT_GROUP: usize = 3;
const MINUS: char = '-';

#[derive(Clone, Copy)]
pub struct DirectionTexts {
    pub title: &'static str,
    pub supplier: Option<&'static str>,
    pub recipient: &'static str,
    pub unknown_counterparty: &'static str,
    pub footer: &'static str,
    pub file_name: &'static str,
}

pub struct Labels {
    pub title: &'static str,
    pub number: &'static str,
    pub no_number: &'static str,
    pub issue_date: &'static str,
    pub issuer_missing: &'static str,
    pub bill_to: &'static str,
    pub unknown_client: &'static str,
    pub currency: &'static str,
    pub exchange_rate: &'static str,
    pub rate_value: &'static str,
    pub col_index: &'static str,
    pub col_description: &'static str,
    pub col_quantity: &'static str,
    pub col_unit_price: &'static str,
    pub col_amount: &'static str,
    pub no_items: &'static str,
    pub subtotal: &'static str,
    pub total: &'static str,
    pub total_row: &'static str,
    pub net_due: &'static str,
    pub withheld_by: &'static str,
    pub withholding_on_taxes: &'static str,
    pub subtrahend: &'static str,
    pub equivalent: &'static str,
    pub notes: &'static str,
    pub page: &'static str,
    pub footer: &'static str,
    pub footer_unnumbered: &'static str,
    pub file_name: &'static str,
    received: DirectionTexts,
    decimal: char,
    group: char,
    percent_suffix: &'static str,
    day_first: bool,
}

const SPANISH: Labels = Labels {
    title: "Recibo de pago",
    number: "N.º {number}",
    no_number: "Sin número",
    issue_date: "Fecha de emisión",
    issuer_missing: "Datos del emisor sin configurar",
    bill_to: "FACTURAR A",
    unknown_client: "Cliente #{id}",
    currency: "DIVISA",
    exchange_rate: "Tasa de cambio",
    rate_value: "1 {reference} = {rate} {currency}",
    col_index: "#",
    col_description: "DESCRIPCIÓN",
    col_quantity: "CANT.",
    col_unit_price: "PRECIO UNIT.",
    col_amount: "IMPORTE",
    no_items: "Esta factura no tiene conceptos.",
    subtotal: "Subtotal",
    total: "TOTAL {code}",
    total_row: "Total",
    net_due: "NETO A PAGAR {code}",
    withheld_by: "Retenido por: {name}",
    withholding_on_taxes: "{name} ({percent} de impuestos)",
    subtrahend: "sustraendo",
    equivalent: "Equivalente en {code}",
    notes: "NOTAS",
    page: "Página {page} de {pages}",
    footer: "Recibo de pago {number} · Generado con Facturador",
    footer_unnumbered: "Generado con Facturador",
    file_name: "factura-{number}.pdf",
    received: DirectionTexts {
        title: "Factura recibida",
        supplier: Some("PROVEEDOR"),
        recipient: "FACTURADO A",
        unknown_counterparty: "Proveedor #{id}",
        footer: "Factura recibida {number} · Generado con Facturador",
        file_name: "factura-recibida-{number}.pdf",
    },
    decimal: ',',
    group: '.',
    percent_suffix: "\u{a0}%",
    day_first: true,
};

const ENGLISH: Labels = Labels {
    title: "Payment receipt",
    number: "No. {number}",
    no_number: "No number",
    issue_date: "Issue date",
    issuer_missing: "Issuer details not configured",
    bill_to: "BILL TO",
    unknown_client: "Client #{id}",
    currency: "CURRENCY",
    exchange_rate: "Exchange rate",
    rate_value: "1 {reference} = {rate} {currency}",
    col_index: "#",
    col_description: "DESCRIPTION",
    col_quantity: "QTY",
    col_unit_price: "UNIT PRICE",
    col_amount: "AMOUNT",
    no_items: "This invoice has no line items.",
    subtotal: "Subtotal",
    total: "TOTAL {code}",
    total_row: "Total",
    net_due: "NET DUE {code}",
    withheld_by: "Withheld by: {name}",
    withholding_on_taxes: "{name} ({percent} of taxes)",
    subtrahend: "subtrahend",
    equivalent: "Equivalent in {code}",
    notes: "NOTES",
    page: "Page {page} of {pages}",
    footer: "Payment receipt {number} · Generated with Facturador",
    footer_unnumbered: "Generated with Facturador",
    file_name: "invoice-{number}.pdf",
    received: DirectionTexts {
        title: "Received invoice",
        supplier: Some("SUPPLIER"),
        recipient: "BILLED TO",
        unknown_counterparty: "Supplier #{id}",
        footer: "Received invoice {number} · Generated with Facturador",
        file_name: "received-invoice-{number}.pdf",
    },
    decimal: '.',
    group: ',',
    percent_suffix: "%",
    day_first: false,
};

pub fn fill(template: &str, values: &[(&str, &str)]) -> String {
    values
        .iter()
        .fold(template.to_string(), |text, (key, value)| {
            text.replace(&format!("{{{key}}}"), value)
        })
}

impl Labels {
    pub fn of(language: Language) -> &'static Labels {
        match language {
            Language::Es => &SPANISH,
            Language::En => &ENGLISH,
        }
    }

    pub fn direction(&self, direction: InvoiceDirection) -> DirectionTexts {
        match direction {
            InvoiceDirection::Issued => DirectionTexts {
                title: self.title,
                supplier: None,
                recipient: self.bill_to,
                unknown_counterparty: self.unknown_client,
                footer: self.footer,
                file_name: self.file_name,
            },
            InvoiceDirection::Received => self.received,
        }
    }

    /// Formats `value` with between `min` and `max` decimals and digit grouping.
    fn decimal_number(&self, value: f64, min: usize, max: usize) -> String {
        let fixed = format!("{:.max$}", value.abs());
        let (integer, fraction) = fixed.split_once('.').unwrap_or((&fixed, ""));
        let mut fraction = fraction.trim_end_matches('0').to_string();
        while fraction.len() < min {
            fraction.push('0');
        }
        let digits: Vec<char> = integer.chars().collect();
        let mut grouped = String::new();
        for (index, digit) in digits.iter().enumerate() {
            if index > 0 && (digits.len() - index).is_multiple_of(DIGIT_GROUP) {
                grouped.push(self.group);
            }
            grouped.push(*digit);
        }
        let negative = value < 0.0
            && (grouped.chars().any(|c| c != '0' && c != self.group)
                || fraction.chars().any(|c| c != '0'));
        let mut text = String::new();
        if negative {
            text.push(MINUS);
        }
        text.push_str(&grouped);
        if !fraction.is_empty() {
            text.push(self.decimal);
            text.push_str(&fraction);
        }
        text
    }

    pub fn amount(&self, value: f64) -> String {
        self.decimal_number(value, MONEY_DECIMALS, MONEY_DECIMALS)
    }

    /// Symbol plus amount; multi-character symbols ("Bs", "USD") get a space.
    pub fn money(&self, value: f64, symbol: &str) -> String {
        let symbol = symbol.trim();
        let separator = if symbol.chars().count() > 1 { " " } else { "" };
        format!("{symbol}{separator}{}", self.amount(value))
    }

    pub fn rate(&self, value: f64) -> String {
        self.decimal_number(value, RATE_MIN_DECIMALS, RATE_MAX_DECIMALS)
    }

    pub fn quantity(&self, value: f64) -> String {
        self.decimal_number(value, 0, QUANTITY_MAX_DECIMALS)
    }

    pub fn percent(&self, rate: f64) -> String {
        format!(
            "{}{}",
            self.decimal_number(rate, 0, PERCENT_MAX_DECIMALS),
            self.percent_suffix
        )
    }

    pub fn date(&self, date: NaiveDate) -> String {
        let pattern = if self.day_first {
            "%d/%m/%Y"
        } else {
            "%m/%d/%Y"
        };
        date.format(pattern).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_follow_the_language_conventions() {
        let es = Labels::of(Language::Es);
        let en = Labels::of(Language::En);
        assert_eq!(es.money(1234567.891, "Bs"), "Bs 1.234.567,89");
        assert_eq!(en.money(1234567.891, "$"), "$1,234,567.89");
        assert_eq!(es.amount(-0.001), "0,00");
        assert_eq!(es.amount(-12.5), "-12,50");
        assert_eq!(es.rate(36.5), "36,50");
        assert_eq!(en.rate(0.027397), "0.0274");
        assert_eq!(es.quantity(2.0), "2");
        assert_eq!(en.quantity(1234.125), "1,234.125");
        assert_eq!(es.percent(16.0), "16\u{a0}%");
        assert_eq!(en.percent(1.5), "1.5%");
        let date = NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
        assert_eq!(es.date(date), "05/11/2026");
        assert_eq!(en.date(date), "11/05/2026");
    }

    #[test]
    fn templates_are_filled() {
        assert_eq!(
            fill(
                Labels::of(Language::Es).rate_value,
                &[("reference", "USD"), ("rate", "36,50"), ("currency", "VES")]
            ),
            "1 USD = 36,50 VES"
        );
    }
}
