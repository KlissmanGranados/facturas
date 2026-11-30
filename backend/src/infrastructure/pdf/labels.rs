//! Localized texts and number/date formats of the invoice PDF. Formats mirror
//! the web client (`Intl` with `es-VE` and `en-US`).

use chrono::NaiveDate;

use crate::domain::format::Separators;
use crate::domain::invoice::InvoiceDirection;
use crate::domain::settings::Language;

const RATE_MIN_DECIMALS: usize = 2;
const RATE_MAX_DECIMALS: usize = 4;
const QUANTITY_MAX_DECIMALS: usize = 4;
const PERCENT_MAX_DECIMALS: usize = 2;

#[derive(Clone, Copy)]
pub struct DirectionTexts {
    pub title: &'static str,
    /// Caption of the counterparty block.
    pub recipient: &'static str,
    /// Line under the number carrying the supplier's reference.
    pub reference_line: Option<&'static str>,
    /// Footer variant that names the supplier's reference.
    pub footer_referenced: &'static str,
    /// Word of the paid stamp.
    pub paid: &'static str,
    pub unknown_counterparty: &'static str,
    pub footer: &'static str,
    pub file_name: &'static str,
}

pub struct Labels {
    pub title: &'static str,
    /// Mark drawn under the title of non-fiscal collection notes.
    pub non_fiscal: &'static str,
    pub number: &'static str,
    pub no_number: &'static str,
    pub issue_date: &'static str,
    pub issuer_missing: &'static str,
    pub bill_to: &'static str,
    /// Word of the diagonal watermark of voided notes.
    pub voided: &'static str,
    /// Word of the paid stamp on collection notes.
    pub issued_paid: &'static str,
    /// Second line of the paid stamp: the bank movement's reference.
    pub payment_reference: &'static str,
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
    pub withholding_on_tax: &'static str,
    pub subtrahend: &'static str,
    /// The subtrahend computed from the U.T., spelled out with its figures.
    pub subtrahend_tax_unit: &'static str,
    pub equivalent: &'static str,
    pub notes: &'static str,
    pub page: &'static str,
    pub footer: &'static str,
    pub footer_unnumbered: &'static str,
    pub file_name: &'static str,
    received: DirectionTexts,
    separators: Separators,
    percent_suffix: &'static str,
    day_first: bool,
}

const SPANISH: Labels = Labels {
    title: "Nota de cobro",
    non_fiscal: "NO FISCAL",
    number: "N.º {number}",
    no_number: "Sin número",
    issue_date: "Fecha de emisión",
    issuer_missing: "Datos del emisor sin configurar",
    bill_to: "COBRADO A",
    voided: "ANULADA",
    issued_paid: "COBRADA",
    payment_reference: "Ref. {reference}",
    unknown_client: "Cliente #{id}",
    currency: "DIVISA",
    exchange_rate: "Tasa de cambio",
    rate_value: "1 {reference} = {rate} {currency}",
    col_index: "#",
    col_description: "DESCRIPCIÓN",
    col_quantity: "CANT.",
    col_unit_price: "PRECIO UNIT.",
    col_amount: "IMPORTE",
    no_items: "Esta nota no tiene conceptos.",
    subtotal: "Subtotal",
    total: "TOTAL {code}",
    total_row: "Total",
    net_due: "NETO A PAGAR {code}",
    withheld_by: "Retenido por: {name}",
    withholding_on_taxes: "{name} ({percent} de impuestos)",
    withholding_on_tax: "{name} ({percent} de {tax})",
    subtrahend: "sustraendo",
    subtrahend_tax_unit: "sustraendo U.T. {unit} × {percent} × {factor} = {amount}",
    equivalent: "Equivalente en {code}",
    notes: "NOTAS",
    page: "Página {page} de {pages}",
    footer: "Nota de cobro {number} · Generado con Facturador",
    footer_unnumbered: "Generado con Facturador",
    file_name: "nota-de-cobro-{number}.pdf",
    received: DirectionTexts {
        title: "Nota de pago",
        recipient: "PAGADO A",
        reference_line: Some("REF. PROVEEDOR {reference}"),
        footer_referenced: "Nota de pago {number} · Ref. proveedor {reference} · Generado con Facturador",
        paid: "PAGADA",
        unknown_counterparty: "Proveedor #{id}",
        footer: "Nota de pago {number} · Generado con Facturador",
        file_name: "nota-de-pago-{number}.pdf",
    },
    separators: Separators::ES,
    percent_suffix: "\u{a0}%",
    day_first: true,
};

const ENGLISH: Labels = Labels {
    title: "Collection note",
    non_fiscal: "NON-FISCAL",
    number: "No. {number}",
    no_number: "No number",
    issue_date: "Issue date",
    issuer_missing: "Issuer details not configured",
    bill_to: "COLLECTED FROM",
    voided: "VOID",
    issued_paid: "COLLECTED",
    payment_reference: "Ref. {reference}",
    unknown_client: "Client #{id}",
    currency: "CURRENCY",
    exchange_rate: "Exchange rate",
    rate_value: "1 {reference} = {rate} {currency}",
    col_index: "#",
    col_description: "DESCRIPTION",
    col_quantity: "QTY",
    col_unit_price: "UNIT PRICE",
    col_amount: "AMOUNT",
    no_items: "This note has no items.",
    subtotal: "Subtotal",
    total: "TOTAL {code}",
    total_row: "Total",
    net_due: "NET DUE {code}",
    withheld_by: "Withheld by: {name}",
    withholding_on_taxes: "{name} ({percent} of taxes)",
    withholding_on_tax: "{name} ({percent} of {tax})",
    subtrahend: "subtrahend",
    subtrahend_tax_unit: "subtrahend T.U. {unit} × {percent} × {factor} = {amount}",
    equivalent: "Equivalent in {code}",
    notes: "NOTES",
    page: "Page {page} of {pages}",
    footer: "Collection note {number} · Generated with Facturador",
    footer_unnumbered: "Generated with Facturador",
    file_name: "collection-note-{number}.pdf",
    received: DirectionTexts {
        title: "Payment note",
        recipient: "PAID TO",
        reference_line: Some("SUPPLIER REF. {reference}"),
        footer_referenced: "Payment note {number} · Supplier ref. {reference} · Generated with Facturador",
        paid: "PAID",
        unknown_counterparty: "Supplier #{id}",
        footer: "Payment note {number} · Generated with Facturador",
        file_name: "payment-note-{number}.pdf",
    },
    separators: Separators::EN,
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
                recipient: self.bill_to,
                reference_line: None,
                footer_referenced: self.footer,
                paid: self.issued_paid,
                unknown_counterparty: self.unknown_client,
                footer: self.footer,
                file_name: self.file_name,
            },
            InvoiceDirection::Received => self.received,
        }
    }

    /// Formats `value` with between `min` and `max` decimals and digit grouping.
    fn decimal_number(&self, value: f64, min: usize, max: usize) -> String {
        self.separators.decimal_number(value, min, max)
    }

    pub fn amount(&self, value: f64) -> String {
        self.separators.amount(value)
    }

    /// Symbol plus amount; multi-character symbols ("Bs", "USD") get a space.
    pub fn money(&self, value: f64, symbol: &str) -> String {
        self.separators.money(value, symbol)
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
    fn direction_texts_follow_the_language() {
        use InvoiceDirection::{Issued, Received};
        let es = Labels::of(Language::Es);
        let en = Labels::of(Language::En);
        assert_eq!(es.direction(Issued).recipient, "COBRADO A");
        assert_eq!(es.direction(Received).recipient, "PAGADO A");
        assert_eq!(en.direction(Issued).recipient, "COLLECTED FROM");
        assert_eq!(en.direction(Received).recipient, "PAID TO");
        assert_eq!(es.direction(Issued).paid, "COBRADA");
        assert_eq!(es.direction(Received).paid, "PAGADA");
        assert_eq!(en.direction(Issued).paid, "COLLECTED");
        assert_eq!(en.direction(Received).paid, "PAID");
        assert_eq!((es.voided, en.voided), ("ANULADA", "VOID"));
        assert!(es.direction(Issued).reference_line.is_none());
        assert_eq!(
            fill(
                es.direction(Received).reference_line.unwrap(),
                &[("reference", "F-7781")]
            ),
            "REF. PROVEEDOR F-7781"
        );
        assert_eq!(
            fill(
                en.direction(Received).footer_referenced,
                &[("number", "000012"), ("reference", "F-7781")]
            ),
            "Payment note 000012 · Supplier ref. F-7781 · Generated with Facturador"
        );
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
