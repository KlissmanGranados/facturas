use std::collections::HashMap;
use std::io::{self, Write};

use crate::domain::bank::BankAccount;
use crate::domain::client::Client;
use crate::domain::invoice::{Invoice, InvoiceDirection};
use crate::domain::settings::Language;
use crate::domain::statement::{BankMovement, MovementDirection, ReconciliationStatus};

const BOM: &str = "\u{feff}";
const LINE_BREAK: &str = "\r\n";

pub(crate) fn write_invoices_csv<W: Write>(
    writer: &mut W,
    invoices: &[Invoice],
    clients: &[Client],
    display_code: &str,
    direction: InvoiceDirection,
    language: Language,
) -> io::Result<()> {
    writer.write_all(BOM.as_bytes())?;
    let counterparty = match direction {
        InvoiceDirection::Issued => "csv.client",
        InvoiceDirection::Received => "csv.supplier",
    };
    let header = [
        "csv.number",
        "csv.date",
        counterparty,
        "csv.document",
        "csv.description",
        "csv.quantity",
        "csv.unit_price",
        "csv.line_subtotal",
        "csv.invoice_subtotal",
        "csv.taxes",
        "csv.taxes_total",
        "csv.invoice_total",
        "csv.withholdings_total",
        "csv.net_due",
        "csv.currency",
        "csv.exchange_rate",
        "csv.rate_currency",
    ]
    .into_iter()
    .map(|key| translate(key, language, display_code))
    .chain(std::iter::once(translate(
        "csv.total_in",
        language,
        display_code,
    )))
    .chain(std::iter::once(translate(
        "csv.notes",
        language,
        display_code,
    )))
    .collect::<Vec<_>>();
    write_row(writer, &header)?;

    let clients: HashMap<i64, &Client> = clients.iter().map(|client| (client.id, client)).collect();
    for invoice in invoices {
        let client = clients.get(&invoice.client_id).copied();
        let totals = invoice.totals();
        let taxes = invoice
            .taxes
            .iter()
            .map(|tax| {
                format!(
                    "{} {}%: {:.2}",
                    tax.name,
                    tax.rate,
                    invoice.tax_amount(tax, &totals)
                )
            })
            .collect::<Vec<_>>()
            .join(" | ");
        let invoice_columns = vec![
            format!("{:.2}", totals.subtotal),
            taxes,
            format!("{:.2}", totals.taxes_total),
            format!("{:.2}", totals.total),
            format!("{:.2}", totals.withholdings_total),
            format!("{:.2}", totals.amount_due),
            invoice.currency_code.clone(),
            invoice.exchange_rate.to_string(),
            invoice.rate_currency_code.clone(),
            invoice
                .total_in(display_code)
                .map(|amount| format!("{amount:.2}"))
                .unwrap_or_default(),
        ];
        let lines = if invoice.items.is_empty() {
            vec![Vec::new()]
        } else {
            invoice
                .items
                .iter()
                .map(|item| {
                    vec![
                        item.description.clone(),
                        item.quantity.to_string(),
                        format!("{:.2}", item.unit_price),
                        format!("{:.2}", invoice.item_subtotal(item)),
                    ]
                })
                .collect()
        };
        for line in lines {
            let mut row = vec![
                invoice.invoice_number.clone(),
                invoice.date.to_string(),
                client.map_or_else(String::new, |client| client.name.clone()),
                client.map_or_else(String::new, |client| {
                    format!("{} {}", client.document_type, client.document_number)
                }),
            ];
            if line.is_empty() {
                row.extend([String::new(), String::new(), String::new(), String::new()]);
            } else {
                row.extend(line);
            }
            row.extend(invoice_columns.iter().cloned());
            row.push(invoice.notes.clone());
            write_row(writer, &row)?;
        }
    }
    Ok(())
}

pub(crate) fn write_movements_csv<W: Write>(
    writer: &mut W,
    movements: &[BankMovement],
    accounts: &[BankAccount],
    language: Language,
) -> io::Result<()> {
    write_movement_csv_page(writer, movements, accounts, language, true)
}

pub(crate) fn write_movement_csv_page<W: Write>(
    writer: &mut W,
    movements: &[BankMovement],
    accounts: &[BankAccount],
    language: Language,
    include_header: bool,
) -> io::Result<()> {
    if include_header {
        writer.write_all(BOM.as_bytes())?;
        let header = [
            "csv.account",
            "csv.date",
            "csv.description",
            "csv.reference",
            "csv.amount",
            "csv.currency",
            "csv.direction",
            "csv.reconciliation",
            "csv.linked_invoice",
        ]
        .into_iter()
        .map(|key| translate(key, language, ""))
        .collect::<Vec<_>>();
        write_row(writer, &header)?;
    }

    let accounts: HashMap<i64, &BankAccount> = accounts
        .iter()
        .map(|account| (account.id, account))
        .collect();
    for movement in movements {
        let account = accounts.get(&movement.bank_account_id).copied();
        let bank = account.map(|account| account.bank_name().unwrap_or(account.bank_code.as_str()));
        let row = [
            account.map_or_else(String::new, |account| {
                format!("{} ({})", account.alias, bank.unwrap_or_default())
            }),
            movement.booked_on.to_string(),
            movement.description.clone(),
            spreadsheet_text(&movement.reference),
            amount(movement.amount_cents),
            account.map_or_else(String::new, |account| account.currency_code.clone()),
            translate(
                match MovementDirection::of(movement.amount_cents) {
                    MovementDirection::Debit => "banks.debit",
                    MovementDirection::Credit => "banks.credit",
                },
                language,
                "",
            ),
            translate(
                match movement.reconciliation_status {
                    ReconciliationStatus::Unmatched => "banks.movement_unmatched",
                    ReconciliationStatus::Matched => "banks.movement_matched",
                },
                language,
                "",
            ),
            movement
                .linked_invoice_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
        ];
        write_row(writer, &row)?;
    }
    Ok(())
}

fn write_row<W: Write>(writer: &mut W, values: &[String]) -> io::Result<()> {
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            writer.write_all(b",")?;
        }
        if value
            .chars()
            .any(|character| matches!(character, ',' | '"' | '\r' | '\n'))
        {
            writer.write_all(b"\"")?;
            writer.write_all(value.replace('"', "\"\"").as_bytes())?;
            writer.write_all(b"\"")?;
        } else {
            writer.write_all(value.as_bytes())?;
        }
    }
    writer.write_all(LINE_BREAK.as_bytes())
}

fn spreadsheet_text(reference: &str) -> String {
    if !reference.is_empty() && reference.bytes().all(|byte| byte.is_ascii_digit()) {
        format!("=\"{reference}\"")
    } else {
        reference.to_string()
    }
}

fn amount(cents: i64) -> String {
    let cents = i128::from(cents);
    let sign = if cents < 0 { "-" } else { "" };
    let magnitude = cents.abs();
    format!("{sign}{}.{:02}", magnitude / 100, magnitude % 100)
}

fn translate(key: &str, language: Language, display_code: &str) -> String {
    let value = match (language, key) {
        (Language::Es, "csv.number") => "Número",
        (Language::En, "csv.number") => "Number",
        (Language::Es, "csv.date") => "Fecha",
        (Language::En, "csv.date") => "Date",
        (Language::Es, "csv.client") => "Cliente",
        (Language::En, "csv.client") => "Client",
        (Language::Es, "csv.supplier") => "Proveedor",
        (Language::En, "csv.supplier") => "Supplier",
        (Language::Es, "csv.document") => "Documento",
        (Language::En, "csv.document") => "Document",
        (Language::Es, "csv.description") => "Descripción",
        (Language::En, "csv.description") => "Description",
        (Language::Es, "csv.quantity") => "Cantidad",
        (Language::En, "csv.quantity") => "Quantity",
        (Language::Es, "csv.unit_price") => "Precio unitario",
        (Language::En, "csv.unit_price") => "Unit price",
        (Language::Es, "csv.line_subtotal") => "Subtotal línea",
        (Language::En, "csv.line_subtotal") => "Line subtotal",
        (Language::Es, "csv.invoice_subtotal") => "Subtotal nota",
        (Language::En, "csv.invoice_subtotal") => "Note subtotal",
        (Language::Es, "csv.taxes") => "Impuestos",
        (Language::En, "csv.taxes") => "Taxes",
        (Language::Es, "csv.taxes_total") => "Total impuestos",
        (Language::En, "csv.taxes_total") => "Taxes total",
        (Language::Es, "csv.invoice_total") => "Total nota",
        (Language::En, "csv.invoice_total") => "Note total",
        (Language::Es, "csv.withholdings_total") => "Total retenciones",
        (Language::En, "csv.withholdings_total") => "Withholdings total",
        (Language::Es, "csv.net_due") => "Neto a pagar",
        (Language::En, "csv.net_due") => "Net due",
        (Language::Es, "csv.currency") => "Moneda",
        (Language::En, "csv.currency") => "Currency",
        (Language::Es, "csv.exchange_rate") => "Tasa de cambio",
        (Language::En, "csv.exchange_rate") => "Exchange rate",
        (Language::Es, "csv.rate_currency") => "Divisa de la tasa",
        (Language::En, "csv.rate_currency") => "Rate currency",
        (Language::Es, "csv.total_in") => "Total en",
        (Language::En, "csv.total_in") => "Total in",
        (Language::Es, "csv.notes") => "Notas",
        (Language::En, "csv.notes") => "Notes",
        (Language::Es, "csv.account") => "Cuenta",
        (Language::En, "csv.account") => "Account",
        (Language::Es, "csv.reference") => "Referencia",
        (Language::En, "csv.reference") => "Reference",
        (Language::Es, "csv.amount") => "Monto",
        (Language::En, "csv.amount") => "Amount",
        (Language::Es, "csv.direction") => "Dirección",
        (Language::En, "csv.direction") => "Direction",
        (Language::Es, "csv.reconciliation") => "Conciliación",
        (Language::En, "csv.reconciliation") => "Reconciliation",
        (Language::Es, "csv.linked_invoice") => "Nota vinculada (ID)",
        (Language::En, "csv.linked_invoice") => "Linked invoice ID",
        (Language::Es, "banks.debit") => "Débito",
        (Language::En, "banks.debit") => "Debit",
        (Language::Es, "banks.credit") => "Crédito",
        (Language::En, "banks.credit") => "Credit",
        (Language::Es, "banks.movement_unmatched") => "Sin conciliar",
        (Language::En, "banks.movement_unmatched") => "Unmatched",
        (Language::Es, "banks.movement_matched") => "Conciliado",
        (Language::En, "banks.movement_matched") => "Matched",
        _ => key,
    };
    if key == "csv.total_in" {
        format!("{value} {display_code}")
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, TimeZone, Utc};

    use crate::domain::amounts_in::AmountsIn;
    use crate::domain::bank::BankAccount;
    use crate::domain::client::Client;
    use crate::domain::invoice::{Invoice, InvoiceDirection, InvoiceItem, InvoiceStatus};
    use crate::domain::settings::Language;
    use crate::domain::statement::{BankMovement, ReconciliationStatus};

    use super::{write_invoices_csv, write_movements_csv};

    fn invoice(id: i64, number: &str, items: Vec<InvoiceItem>, notes: &str) -> Invoice {
        Invoice {
            id,
            direction: InvoiceDirection::Issued,
            invoice_number: number.into(),
            supplier_reference: None,
            fiscal: true,
            date: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
            client_id: if id == 1 { 9 } else { 10 },
            notes: notes.into(),
            currency_code: "USD".into(),
            currency_symbol: "$".into(),
            exchange_rate: 1.0,
            exchange_rate_source: None,
            rate_currency_code: "USD".into(),
            rate_currency_symbol: "$".into(),
            amounts_in: AmountsIn::Invoice,
            attach_pdf: true,
            amounts_version: crate::domain::money::AmountsVersion::V1,
            status: InvoiceStatus::default(),
            items,
            taxes: Vec::new(),
            withholdings: Vec::new(),
        }
    }

    #[test]
    fn invoice_csv_matches_web_field_order_rows_and_empty_items() {
        let invoices = [
            invoice(
                1,
                "A-1",
                vec![InvoiceItem::new("Servicio, premium", 2.0, 50.0)],
                "Term, net 30",
            ),
            invoice(2, "B-2", Vec::new(), ""),
        ];
        let clients = [Client {
            id: 9,
            name: "ACME, Inc".into(),
            document_type: "RIF".into(),
            document_number: "J-123".into(),
            email: String::new(),
            billing_email: String::new(),
            phone: String::new(),
            address: String::new(),
            city: String::new(),
            invoice_count: 1,
        }];
        let mut output = Vec::new();

        write_invoices_csv(
            &mut output,
            &invoices,
            &clients,
            "USD",
            InvoiceDirection::Issued,
            Language::Es,
        )
        .unwrap();

        let output = String::from_utf8(output).unwrap();
        let mut lines = output.split("\r\n");
        assert_eq!(
            lines.next(),
            Some(
                "\u{feff}Número,Fecha,Cliente,Documento,Descripción,Cantidad,Precio unitario,Subtotal línea,Subtotal nota,Impuestos,Total impuestos,Total nota,Total retenciones,Neto a pagar,Moneda,Tasa de cambio,Divisa de la tasa,Total en USD,Notas"
            )
        );
        assert_eq!(
            lines.next(),
            Some(
                "A-1,2026-11-20,\"ACME, Inc\",RIF J-123,\"Servicio, premium\",2,50.00,100.00,100.00,,0.00,100.00,0.00,100.00,USD,1,USD,100.00,\"Term, net 30\""
            )
        );
        assert_eq!(
            lines.next(),
            Some("B-2,2026-11-20,,,,,,,0.00,,0.00,0.00,0.00,0.00,USD,1,USD,0.00,")
        );
        assert_eq!(lines.next(), Some(""));
        assert_eq!(lines.next(), None);
    }

    #[test]
    fn movement_csv_preserves_numeric_references_and_web_mapping() {
        let account = BankAccount {
            id: 3,
            bank_code: "0134".into(),
            alias: "Main".into(),
            account_mask: "".into(),
            currency_code: "VES".into(),
            movement_count: 2,
            created_at: Utc.timestamp_opt(0, 0).unwrap(),
        };
        let movements = [
            BankMovement {
                id: 7,
                bank_account_id: 3,
                import_id: 1,
                booked_on: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
                reference: "0000001234567890123456789".into(),
                description: "Transferencia, pago".into(),
                amount_cents: 123_456,
                balance_cents: None,
                bank_tx_code: None,
                line_no: 1,
                reconciliation_status: ReconciliationStatus::Unmatched,
                linked_invoice_id: Some(42),
                linked_pocket_id: None,
            },
            BankMovement {
                id: 8,
                bank_account_id: 3,
                import_id: 1,
                booked_on: NaiveDate::from_ymd_opt(2026, 11, 21).unwrap(),
                reference: "REF-2".into(),
                description: "Fee".into(),
                amount_cents: -25,
                balance_cents: None,
                bank_tx_code: None,
                line_no: 2,
                reconciliation_status: ReconciliationStatus::Matched,
                linked_invoice_id: None,
                linked_pocket_id: None,
            },
        ];
        let mut output = Vec::new();

        write_movements_csv(&mut output, &movements, &[account], Language::Es).unwrap();

        let output = String::from_utf8(output).unwrap();
        let mut lines = output.split("\r\n");
        assert_eq!(
            lines.next(),
            Some(
                "\u{feff}Cuenta,Fecha,Descripción,Referencia,Monto,Moneda,Dirección,Conciliación,Nota vinculada (ID)"
            )
        );
        assert_eq!(
            lines.next(),
            Some(
                "Main (Banesco),2026-11-20,\"Transferencia, pago\",\"=\"\"0000001234567890123456789\"\"\",1234.56,VES,Crédito,Sin conciliar,42"
            )
        );
        assert_eq!(
            lines.next(),
            Some("Main (Banesco),2026-11-21,Fee,REF-2,-0.25,VES,Débito,Conciliado,")
        );
        assert_eq!(lines.next(), Some(""));
        assert_eq!(lines.next(), None);
    }

    /// `2.90` at 5 %: the tax is a half cent, 0.15 with version 2 and 0.14
    /// (so a total of 3.04) with version 1; each invoice keeps its own rule.
    #[test]
    fn invoice_csv_follows_the_rounding_version_of_each_invoice() {
        use crate::domain::invoice::InvoiceTax;
        use crate::domain::money::AmountsVersion;

        let half_cent = |id: i64, version: AmountsVersion| {
            let mut note = invoice(
                id,
                &format!("N-{id}"),
                vec![InvoiceItem::new("Servicio", 1.0, 2.90)],
                "",
            );
            note.taxes = vec![InvoiceTax::new(None, "IVA", 5.0)];
            note.amounts_version = version;
            note
        };
        let invoices = [
            half_cent(1, AmountsVersion::V1),
            half_cent(2, AmountsVersion::V2),
        ];
        let mut output = Vec::new();
        write_invoices_csv(
            &mut output,
            &invoices,
            &[],
            "USD",
            InvoiceDirection::Issued,
            Language::En,
        )
        .unwrap();
        let output = String::from_utf8(output).unwrap();
        let rows: Vec<&str> = output.split("\r\n").skip(1).collect();
        assert!(
            rows[0].contains(",2.90,2.90,IVA 5%: 0.14,0.14,3.04,0.00,3.04,"),
            "{}",
            rows[0]
        );
        assert!(
            rows[1].contains(",2.90,2.90,IVA 5%: 0.15,0.15,3.05,0.00,3.05,"),
            "{}",
            rows[1]
        );
    }
}
