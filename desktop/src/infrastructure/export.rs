use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

use crate::domain::{Client, Invoice, InvoiceDirection};
use crate::i18n::{keys, t, t_with};

const UTF8_BOM: &str = "\u{feff}";
const TAX_SEPARATOR: &str = " | ";

pub fn export_csv(
    path: &Path,
    direction: InvoiceDirection,
    invoices: &[Invoice],
    clients: &[Client],
    display_code: &str,
) -> std::io::Result<usize> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::File::create(path)?;
    file.write_all(UTF8_BOM.as_bytes())?;
    write_csv(file, direction, invoices, clients, display_code).map_err(std::io::Error::other)?;
    Ok(invoices.len())
}

fn csv_header(direction: InvoiceDirection, display_code: &str) -> Vec<String> {
    let counterparty = match direction {
        InvoiceDirection::Issued => keys::CSV_CLIENT,
        InvoiceDirection::Received => keys::CSV_SUPPLIER,
    };
    let mut header: Vec<String> = [
        keys::CSV_NUMBER,
        keys::CSV_DATE,
        counterparty,
        keys::CSV_DOCUMENT,
        keys::CSV_DESCRIPTION,
        keys::CSV_QUANTITY,
        keys::CSV_UNIT_PRICE,
        keys::CSV_LINE_SUBTOTAL,
        keys::CSV_INVOICE_SUBTOTAL,
        keys::CSV_TAXES,
        keys::CSV_TAXES_TOTAL,
        keys::CSV_INVOICE_TOTAL,
        keys::CSV_WITHHOLDINGS_TOTAL,
        keys::CSV_AMOUNT_DUE,
        keys::CSV_CURRENCY,
        keys::CSV_EXCHANGE_RATE,
        keys::CSV_RATE_CURRENCY,
    ]
    .into_iter()
    .map(t)
    .collect();
    header.push(t_with(keys::CSV_TOTAL_IN, &[(keys::P_CODE, display_code)]));
    header.push(t(keys::CSV_NOTES));
    header
}

fn write_csv<W: Write>(
    out: W,
    direction: InvoiceDirection,
    invoices: &[Invoice],
    clients: &[Client],
    display_code: &str,
) -> csv::Result<()> {
    let by_id: HashMap<i64, &Client> = clients
        .iter()
        .filter_map(|c| c.id.map(|id| (id, c)))
        .collect();
    let mut writer = csv::Writer::from_writer(out);
    writer.write_record(csv_header(direction, display_code))?;
    for invoice in invoices {
        let client = by_id.get(&invoice.client_id);
        let name = client.map(|c| c.name.as_str()).unwrap_or_default();
        let document = client
            .map(|c| format!("{} {}", c.document_type, c.document_number))
            .unwrap_or_default();
        let subtotal = invoice.subtotal();
        let taxes = invoice
            .taxes
            .iter()
            .map(|t| format!("{} {}%: {:.2}", t.name, t.rate, t.amount(subtotal)))
            .collect::<Vec<_>>()
            .join(TAX_SEPARATOR);
        let invoice_columns = [
            format!("{subtotal:.2}"),
            taxes,
            format!("{:.2}", invoice.taxes_total()),
            format!("{:.2}", invoice.total()),
            format!("{:.2}", invoice.withholdings_total()),
            format!("{:.2}", invoice.amount_due()),
            invoice.currency_code.clone(),
            format!("{}", invoice.exchange_rate),
            invoice.rate_currency_code.clone(),
            invoice
                .total_in(display_code)
                .map(|total| format!("{total:.2}"))
                .unwrap_or_default(),
        ];
        let lines: Vec<[String; 4]> = if invoice.items.is_empty() {
            vec![Default::default()]
        } else {
            invoice
                .items
                .iter()
                .map(|i| {
                    [
                        i.description.clone(),
                        format!("{}", i.quantity),
                        format!("{:.2}", i.unit_price),
                        format!("{:.2}", i.subtotal()),
                    ]
                })
                .collect()
        };
        for line in lines {
            let mut record: Vec<&str> = vec![
                invoice.invoice_number.as_str(),
                invoice.date.as_str(),
                name,
                document.as_str(),
            ];
            record.extend(line.iter().map(String::as_str));
            record.extend(invoice_columns.iter().map(String::as_str));
            record.push(invoice.notes.as_str());
            writer.write_record(record)?;
        }
    }
    writer.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{InvoiceItem, Locale};

    fn sample() -> (Invoice, Client) {
        let client = Client {
            id: Some(1),
            name: "Tom & <Jerry>".into(),
            document_number: "J-1".into(),
            ..Client::new()
        };
        let invoice = Invoice {
            id: Some(1),
            invoice_number: "000001".into(),
            date: "2026-11-19".into(),
            client_id: 1,
            notes: "Pago <30> días".into(),
            items: vec![InvoiceItem {
                description: "Diseño".into(),
                quantity: 2.0,
                unit_price: 1500.0,
                ..InvoiceItem::new()
            }],
            ..Invoice::new()
        };
        (invoice, client)
    }

    #[test]
    fn csv_has_header_client_data_and_empty_invoices() {
        crate::i18n::set_locale(Locale::Es);
        let (invoice, client) = sample();
        let empty = Invoice {
            id: Some(2),
            invoice_number: "000002".into(),
            items: vec![],
            ..invoice.clone()
        };
        let mut buffer = Vec::new();
        write_csv(
            &mut buffer,
            InvoiceDirection::Issued,
            &[invoice, empty],
            &[client],
            "USD",
        )
        .unwrap();
        let text = String::from_utf8(buffer).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("Número,Fecha,Cliente,Documento"));
        assert!(lines[0].contains("Moneda,Tasa de cambio,Divisa de la tasa,Total en USD,Notas"));
        assert!(
            lines[1].contains(
                "Tom & <Jerry>,RIF J-1,Diseño,2,1500.00,3000.00,3000.00,,0.00,3000.00,0.00,3000.00,USD,1,USD,3000.00"
            ),
            "{}",
            lines[1]
        );
        assert!(lines[2].starts_with("000002,"));
    }

    #[test]
    fn foreign_invoice_csv_shows_taxes_rate_and_base_equivalent() {
        crate::i18n::set_locale(Locale::Es);
        let (mut invoice, client) = sample();
        invoice.currency_code = "EUR".into();
        invoice.currency_symbol = "€".into();
        invoice.exchange_rate = 0.025;
        invoice.rate_currency_code = "VES".into();
        invoice.rate_currency_symbol = "Bs".into();
        invoice.taxes = vec![crate::domain::InvoiceTax {
            id: None,
            key: "t1".into(),
            tax_id: Some(1),
            name: "IVA".into(),
            rate: 16.0,
        }];
        let mut buffer = Vec::new();
        write_csv(
            &mut buffer,
            InvoiceDirection::Issued,
            std::slice::from_ref(&invoice),
            std::slice::from_ref(&client),
            "VES",
        )
        .unwrap();
        let text = String::from_utf8(buffer).unwrap();
        assert!(
            text.contains(
                "3000.00,IVA 16%: 480.00,480.00,3480.00,0.00,3480.00,EUR,0.025,VES,139200.00,"
            ),
            "{text}"
        );
        let mut buffer = Vec::new();
        write_csv(
            &mut buffer,
            InvoiceDirection::Issued,
            &[invoice],
            &[client],
            "USD",
        )
        .unwrap();
        let text = String::from_utf8(buffer).unwrap();
        assert!(text.contains(",Total en USD,"), "{text}");
        assert!(
            text.contains("3480.00,0.00,3480.00,EUR,0.025,VES,,"),
            "{text}"
        );
    }

    #[test]
    fn csv_adds_withholdings_total_and_net_due_columns() {
        let (mut invoice, client) = sample();
        invoice.withholdings = vec![crate::domain::InvoiceWithholding {
            id: None,
            withholding_id: None,
            name: "Ret".into(),
            rate: 2.0,
            base: crate::domain::WithholdingBase::Subtotal,
            base_tax_key: None,
            subtrahend: None,
            subtrahend_currency_code: String::new(),
            subtrahend_currency_symbol: String::new(),
            subtrahend_kind: crate::domain::SubtrahendKind::None,
            subtrahend_factor: None,
            tax_unit_value: None,
        }];
        let render = |locale: Locale| {
            crate::i18n::set_locale(locale);
            let mut buffer = Vec::new();
            write_csv(
                &mut buffer,
                InvoiceDirection::Issued,
                std::slice::from_ref(&invoice),
                std::slice::from_ref(&client),
                "USD",
            )
            .unwrap();
            String::from_utf8(buffer).unwrap()
        };
        let text = render(Locale::Es);
        assert!(
            text.contains(",Total factura,Total retenciones,Neto a pagar,Moneda,"),
            "{text}"
        );
        assert!(
            text.contains("3000.00,60.00,2940.00,USD,1,USD,3000.00"),
            "{text}"
        );
        let text = render(Locale::En);
        assert!(
            text.contains(",Invoice total,Withholdings total,Net due,Currency,"),
            "{text}"
        );
        crate::i18n::set_locale(Locale::Es);
    }

    #[test]
    fn english_locale_translates_csv_headers() {
        crate::i18n::set_locale(Locale::En);
        let (invoice, client) = sample();
        let mut buffer = Vec::new();
        write_csv(
            &mut buffer,
            InvoiceDirection::Issued,
            &[invoice],
            &[client],
            "USD",
        )
        .unwrap();
        let text = String::from_utf8(buffer).unwrap();
        assert!(text.starts_with("Number,Date,Client,Document"), "{text}");
        assert!(text.contains("Total in USD,Notes"), "{text}");
        crate::i18n::set_locale(Locale::Es);
    }

    #[test]
    fn received_csv_only_renames_the_counterparty_header() {
        let (invoice, client) = sample();
        let header_of = |direction: InvoiceDirection, locale: Locale| {
            crate::i18n::set_locale(locale);
            let mut buffer = Vec::new();
            write_csv(
                &mut buffer,
                direction,
                std::slice::from_ref(&invoice),
                std::slice::from_ref(&client),
                "USD",
            )
            .unwrap();
            let text = String::from_utf8(buffer).unwrap();
            let mut lines = text.lines();
            (
                lines.next().unwrap().to_string(),
                lines.next().unwrap().to_string(),
            )
        };
        let (issued_header, issued_row) = header_of(InvoiceDirection::Issued, Locale::Es);
        let (received_header, received_row) = header_of(InvoiceDirection::Received, Locale::Es);
        assert!(issued_header.starts_with("Número,Fecha,Cliente,Documento"));
        assert!(received_header.starts_with("Número,Fecha,Proveedor,Documento"));
        assert_eq!(
            issued_header.replacen("Cliente", "Proveedor", 1),
            received_header
        );
        assert_eq!(issued_row, received_row);
        let (english, _) = header_of(InvoiceDirection::Received, Locale::En);
        assert!(
            english.starts_with("Number,Date,Supplier,Document"),
            "{english}"
        );
        let (english, _) = header_of(InvoiceDirection::Issued, Locale::En);
        assert!(
            english.starts_with("Number,Date,Client,Document"),
            "{english}"
        );
        crate::i18n::set_locale(Locale::Es);
    }
}
