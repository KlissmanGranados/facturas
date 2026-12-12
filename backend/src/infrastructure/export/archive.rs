//! Writes the export ZIP entry by entry: an Excel matrix at the root and one
//! folder per invoice with the receipt PDF and the invoice attachments, all
//! named in the account language.

use std::collections::HashSet;
use std::io::{Read, Write};

use crate::application::ports::{ExportBundle, ExportedInvoice};
use crate::domain::attachment::StoredAttachment;
use crate::domain::export::base_name;
use crate::domain::invoice::{InvoiceDirection, InvoiceStatus};
use crate::domain::settings::Language;
use crate::infrastructure::pdf;

use super::xlsx::{self, Cell, Column, Sheet, Workbook};
use super::zip::{ZipError, ZipWriter};

pub const CONTENT_TYPE: &str = "application/zip";
const MAX_SEGMENT: usize = 60;
const SEPARATOR: char = '-';
/// Characters that separate words (become `-`); other punctuation is dropped.
const WORD_BREAKS: [char; 7] = ['-', '_', '/', '\\', '|', '+', '&'];

struct ReceivedExportLabels {
    counterparty: &'static str,
    unknown_counterparty: &'static str,
    receipt_suffix: &'static str,
}

struct ExportLabels {
    invoices_sheet: &'static str,
    items_sheet: &'static str,
    taxes_sheet: &'static str,
    number: &'static str,
    date: &'static str,
    client: &'static str,
    document: &'static str,
    status: &'static str,
    currency: &'static str,
    subtotal: &'static str,
    taxes_total: &'static str,
    total: &'static str,
    withholdings_total: &'static str,
    net_due: &'static str,
    exchange_rate: &'static str,
    rate_currency: &'static str,
    total_in_rate: &'static str,
    attachments: &'static str,
    folder: &'static str,
    notes: &'static str,
    line: &'static str,
    description: &'static str,
    quantity: &'static str,
    unit_price: &'static str,
    amount: &'static str,
    tax: &'static str,
    rate_percent: &'static str,
    base: &'static str,
    pending: &'static str,
    paid: &'static str,
    voided: &'static str,
    unknown_client: &'static str,
    received: ReceivedExportLabels,
    date_format: &'static str,
    folder_date_format: &'static str,
    receipt_suffix: &'static str,
    attachment_infix: &'static str,
}

const SPANISH: ExportLabels = ExportLabels {
    invoices_sheet: "Facturas",
    items_sheet: "Conceptos",
    taxes_sheet: "Impuestos",
    number: "Número",
    date: "Fecha",
    client: "Cliente",
    document: "Documento",
    status: "Estado",
    currency: "Divisa",
    subtotal: "Subtotal",
    taxes_total: "Total impuestos",
    total: "Total",
    withholdings_total: "Total retenciones",
    net_due: "Neto a pagar",
    exchange_rate: "Tasa de cambio",
    rate_currency: "Divisa de referencia",
    total_in_rate: "Total en divisa de referencia",
    attachments: "Adjuntos",
    folder: "Carpeta",
    notes: "Notas",
    line: "Línea",
    description: "Descripción",
    quantity: "Cantidad",
    unit_price: "Precio unitario",
    amount: "Importe",
    tax: "Impuesto",
    rate_percent: "Tasa (%)",
    base: "Base imponible",
    pending: "Pendiente",
    paid: "Pagada",
    voided: "Anulada",
    unknown_client: "cliente",
    received: ReceivedExportLabels {
        counterparty: "Proveedor",
        unknown_counterparty: "proveedor",
        receipt_suffix: "_nota-de-pago.pdf",
    },
    date_format: "dd/mm/yyyy",
    folder_date_format: "%d-%m-%Y",
    receipt_suffix: "_nota-de-cobro.pdf",
    attachment_infix: "_adjunto-",
};

const ENGLISH: ExportLabels = ExportLabels {
    invoices_sheet: "Invoices",
    items_sheet: "Line items",
    taxes_sheet: "Taxes",
    number: "Number",
    date: "Date",
    client: "Client",
    document: "Document",
    status: "Status",
    currency: "Currency",
    subtotal: "Subtotal",
    taxes_total: "Taxes total",
    total: "Total",
    withholdings_total: "Withholdings total",
    net_due: "Net due",
    exchange_rate: "Exchange rate",
    rate_currency: "Reference currency",
    total_in_rate: "Total in reference currency",
    attachments: "Attachments",
    folder: "Folder",
    notes: "Notes",
    line: "Line",
    description: "Description",
    quantity: "Quantity",
    unit_price: "Unit price",
    amount: "Amount",
    tax: "Tax",
    rate_percent: "Rate (%)",
    base: "Taxable base",
    pending: "Pending",
    paid: "Paid",
    voided: "Void",
    unknown_client: "client",
    received: ReceivedExportLabels {
        counterparty: "Supplier",
        unknown_counterparty: "supplier",
        receipt_suffix: "_payment-note.pdf",
    },
    date_format: "mm/dd/yyyy",
    folder_date_format: "%m-%d-%Y",
    receipt_suffix: "_collection-note.pdf",
    attachment_infix: "_attachment-",
};

impl ExportLabels {
    fn of(language: Language) -> &'static Self {
        match language {
            Language::Es => &SPANISH,
            Language::En => &ENGLISH,
        }
    }

    fn counterparty(&self, direction: InvoiceDirection) -> &'static str {
        match direction {
            InvoiceDirection::Issued => self.client,
            InvoiceDirection::Received => self.received.counterparty,
        }
    }

    fn unknown_counterparty(&self, direction: InvoiceDirection) -> &'static str {
        match direction {
            InvoiceDirection::Issued => self.unknown_client,
            InvoiceDirection::Received => self.received.unknown_counterparty,
        }
    }

    fn receipt_suffix(&self, direction: InvoiceDirection) -> &'static str {
        match direction {
            InvoiceDirection::Issued => self.receipt_suffix,
            InvoiceDirection::Received => self.received.receipt_suffix,
        }
    }

    fn status(&self, status: InvoiceStatus) -> &'static str {
        match status {
            InvoiceStatus::Pending => self.pending,
            InvoiceStatus::Paid => self.paid,
            InvoiceStatus::Voided => self.voided,
        }
    }
}

fn workbook_name(bundle: &ExportBundle) -> String {
    format!(
        "{}.xlsx",
        base_name(bundle.stamp, bundle.direction, bundle.settings.locale)
    )
}

fn fold(c: char) -> Option<&'static str> {
    Some(match c {
        'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => "a",
        'Á' | 'À' | 'Ä' | 'Â' | 'Ã' | 'Å' => "A",
        'é' | 'è' | 'ë' | 'ê' => "e",
        'É' | 'È' | 'Ë' | 'Ê' => "E",
        'í' | 'ì' | 'ï' | 'î' => "i",
        'Í' | 'Ì' | 'Ï' | 'Î' => "I",
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' | 'ø' => "o",
        'Ó' | 'Ò' | 'Ö' | 'Ô' | 'Õ' | 'Ø' => "O",
        'ú' | 'ù' | 'ü' | 'û' => "u",
        'Ú' | 'Ù' | 'Ü' | 'Û' => "U",
        'ñ' => "n",
        'Ñ' => "N",
        'ç' => "c",
        'Ç' => "C",
        'ß' => "ss",
        _ => return None,
    })
}

/// File-name-safe ASCII segment: accents folded, runs of whitespace and
/// word breaks become one `-`, anything else is dropped, at most 60 characters.
pub fn segment(raw: &str) -> String {
    let mut out = String::new();
    let mut pending_separator = false;
    for c in raw.chars() {
        let folded = match fold(c) {
            Some(text) => text.to_string(),
            None if c.is_ascii_alphanumeric() => c.to_string(),
            None if c.is_whitespace() || WORD_BREAKS.contains(&c) => {
                pending_separator = true;
                continue;
            }
            None => continue,
        };
        if pending_separator && !out.is_empty() {
            out.push(SEPARATOR);
        }
        pending_separator = false;
        out.push_str(&folded);
    }
    out.chars()
        .take(MAX_SEGMENT)
        .collect::<String>()
        .trim_end_matches(SEPARATOR)
        .to_string()
}

/// `<number>_<date>_<client>` before collision handling.
fn base_folder_name(entry: &ExportedInvoice, labels: &ExportLabels) -> String {
    let view = &entry.document.view;
    let number = segment(&view.invoice.invoice_number);
    let number = if number.is_empty() {
        view.invoice.id.to_string()
    } else {
        number
    };
    let client = segment(&view.client_name);
    let client = if client.is_empty() {
        format!(
            "{}-{}",
            labels.unknown_counterparty(view.invoice.direction),
            view.invoice.client_id
        )
    } else {
        client
    };
    format!(
        "{number}_{}_{client}",
        view.invoice.date.format(labels.folder_date_format)
    )
}

/// Folder names for every invoice; repeated names get `-2`, `-3`… suffixes.
fn folder_names(export: &ExportBundle, labels: &ExportLabels) -> Vec<String> {
    let mut used: HashSet<String> = HashSet::new();
    export
        .invoices
        .iter()
        .map(|entry| {
            let base = base_folder_name(entry, labels);
            let mut name = base.clone();
            let mut n = 1;
            while !used.insert(name.to_lowercase()) {
                n += 1;
                name = format!("{base}-{n}");
            }
            name
        })
        .collect()
}

/// `<folder>_adjunto-<n>[_<stem>][.<ext>]` (`_attachment-` in English),
/// keeping the original extension.
fn attachment_name(folder: &str, index: usize, original: &str, labels: &ExportLabels) -> String {
    let (stem, extension) = match original.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < original.len() => {
            (&original[..dot], Some(&original[dot + 1..]))
        }
        _ => (original, None),
    };
    let mut name = format!("{folder}{}{}", labels.attachment_infix, index + 1);
    let stem = segment(stem);
    if !stem.is_empty() {
        name.push('_');
        name.push_str(&stem);
    }
    if let Some(extension) = extension.map(segment).filter(|ext| !ext.is_empty()) {
        name.push('.');
        name.push_str(&extension);
    }
    name
}

fn columns(headers: &[(&str, f64)]) -> Vec<Column> {
    headers
        .iter()
        .map(|(header, width)| Column {
            header: (*header).to_string(),
            width: *width,
        })
        .collect()
}

fn workbook(export: &ExportBundle, folders: &[String], labels: &ExportLabels) -> Workbook {
    let l = labels;
    let mut invoices = Vec::new();
    let mut items = Vec::new();
    let mut taxes = Vec::new();
    for (entry, folder) in export.invoices.iter().zip(folders) {
        let view = &entry.document.view;
        let invoice = &view.invoice;
        let totals = invoice.totals();
        let document = format!(
            "{} {}",
            view.client_document_type, view.client_document_number
        );
        invoices.push(vec![
            Cell::Text(invoice.invoice_number.clone()),
            Cell::Date(invoice.date),
            Cell::Text(view.client_name.clone()),
            Cell::Text(document.trim().to_string()),
            Cell::Text(l.status(invoice.status).to_string()),
            Cell::Text(invoice.currency_code.clone()),
            Cell::Money(totals.subtotal),
            Cell::Money(totals.taxes_total),
            Cell::Money(totals.total),
            Cell::Money(totals.withholdings_total),
            Cell::Money(totals.amount_due),
            Cell::Rate(invoice.exchange_rate),
            Cell::Text(invoice.rate_currency_code.clone()),
            Cell::Money(totals.total_in_rate_currency),
            Cell::Integer(i64::try_from(entry.attachments.len()).unwrap_or(i64::MAX)),
            Cell::Text(folder.clone()),
            Cell::LongText(invoice.notes.clone()),
        ]);
        for (index, item) in invoice.items.iter().enumerate() {
            items.push(vec![
                Cell::Text(invoice.invoice_number.clone()),
                Cell::Date(invoice.date),
                Cell::Text(view.client_name.clone()),
                Cell::Integer(i64::try_from(index + 1).unwrap_or(i64::MAX)),
                Cell::LongText(item.description.clone()),
                Cell::Rate(item.quantity),
                Cell::Money(item.unit_price),
                Cell::Money(invoice.item_subtotal(item)),
                Cell::Text(invoice.currency_code.clone()),
            ]);
        }
        for tax in &invoice.taxes {
            taxes.push(vec![
                Cell::Text(invoice.invoice_number.clone()),
                Cell::Date(invoice.date),
                Cell::Text(view.client_name.clone()),
                Cell::Text(tax.name.clone()),
                Cell::Rate(tax.rate),
                Cell::Money(totals.subtotal),
                Cell::Money(invoice.tax_amount(tax, &totals)),
                Cell::Text(invoice.currency_code.clone()),
            ]);
        }
    }
    Workbook {
        date_format: l.date_format.to_string(),
        sheets: vec![
            Sheet {
                name: l.invoices_sheet.to_string(),
                columns: columns(&[
                    (l.number, 12.0),
                    (l.date, 12.0),
                    (l.counterparty(export.direction), 28.0),
                    (l.document, 16.0),
                    (l.status, 12.0),
                    (l.currency, 9.0),
                    (l.subtotal, 14.0),
                    (l.taxes_total, 14.0),
                    (l.total, 14.0),
                    (l.withholdings_total, 16.0),
                    (l.net_due, 14.0),
                    (l.exchange_rate, 14.0),
                    (l.rate_currency, 12.0),
                    (l.total_in_rate, 16.0),
                    (l.attachments, 10.0),
                    (l.folder, 40.0),
                    (l.notes, 40.0),
                ]),
                rows: invoices,
            },
            Sheet {
                name: l.items_sheet.to_string(),
                columns: columns(&[
                    (l.number, 12.0),
                    (l.date, 12.0),
                    (l.counterparty(export.direction), 28.0),
                    (l.line, 7.0),
                    (l.description, 48.0),
                    (l.quantity, 10.0),
                    (l.unit_price, 14.0),
                    (l.amount, 14.0),
                    (l.currency, 9.0),
                ]),
                rows: items,
            },
            Sheet {
                name: l.taxes_sheet.to_string(),
                columns: columns(&[
                    (l.number, 12.0),
                    (l.date, 12.0),
                    (l.counterparty(export.direction), 28.0),
                    (l.tax, 18.0),
                    (l.rate_percent, 10.0),
                    (l.base, 14.0),
                    (l.amount, 14.0),
                    (l.currency, 9.0),
                ]),
                rows: taxes,
            },
        ],
    }
}

/// Opens the stored file of an attachment; `Ok(None)` when it is gone.
pub type AttachmentOpener<'a> =
    dyn FnMut(&StoredAttachment) -> std::io::Result<Option<Box<dyn Read>>> + 'a;

/// Streams the whole archive into `sink`, one entry at a time: only one
/// receipt PDF and one attachment chunk are in memory at any moment, plus
/// the workbook. Attachments whose stored file is gone are skipped.
pub fn write<W: Write>(
    sink: W,
    bundle: &ExportBundle,
    open: &mut AttachmentOpener<'_>,
) -> Result<(W, u64), ZipError> {
    let labels = ExportLabels::of(bundle.settings.locale);
    let folders = folder_names(bundle, labels);
    let mut zip = ZipWriter::new(sink, bundle.stamp);
    zip.add_file(
        &workbook_name(bundle),
        &xlsx::write(&workbook(bundle, &folders, labels), bundle.stamp)?,
    )?;
    for (entry, folder) in bundle.invoices.iter().zip(&folders) {
        zip.add_folder(folder)?;
        zip.add_file(
            &format!(
                "{folder}/{folder}{}",
                labels.receipt_suffix(bundle.direction)
            ),
            &pdf::invoice::render(&entry.document),
        )?;
        for (index, stored) in entry.attachments.iter().enumerate() {
            let Some(mut reader) = open(stored)? else {
                tracing::warn!(
                    stored_name = %stored.stored_name,
                    "attachment file missing, left out of the export"
                );
                continue;
            };
            let name = attachment_name(folder, index, &stored.attachment.file_name, labels);
            zip.add_stream(&format!("{folder}/{name}"), &mut reader)?;
        }
    }
    zip.finish()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use chrono::{NaiveDate, NaiveDateTime, Utc};

    use super::*;
    use crate::application::invoices::InvoiceDocument;
    use crate::application::ports::InvoiceView;
    use crate::domain::attachment::Attachment;
    use crate::domain::invoice::{
        Invoice, InvoiceDirection, InvoiceItem, InvoiceTax, InvoiceWithholding,
    };
    use crate::domain::settings::Settings;
    use crate::domain::withholding::WithholdingBase;
    use crate::infrastructure::export::zip::read_entries;

    fn at() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 20)
            .unwrap()
            .and_hms_opt(15, 30, 0)
            .unwrap()
    }

    fn entry(id: i64, number: &str, client: &str, files: &[&str]) -> ExportedInvoice {
        ExportedInvoice {
            document: InvoiceDocument {
                view: InvoiceView {
                    invoice: Invoice {
                        id,
                        direction: InvoiceDirection::Issued,
                        invoice_number: number.into(),
                        supplier_reference: None,
                        fiscal: true,
                        date: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
                        client_id: 7,
                        notes: "Nota".into(),
                        currency_code: "VES".into(),
                        currency_symbol: "Bs".into(),
                        exchange_rate: 40.0,
                        exchange_rate_source: None,
                        rate_currency_code: "USD".into(),
                        rate_currency_symbol: "$".into(),
                        amounts_in: Default::default(),
                        attach_pdf: true,
                        amounts_version: crate::domain::money::AmountsVersion::V1,
                        status: InvoiceStatus::Paid,
                        items: vec![
                            InvoiceItem::new("Servicio", 2.0, 100.0),
                            InvoiceItem::new("Envío", 1.0, 50.0),
                        ],
                        taxes: vec![InvoiceTax::new(None, "IVA", 16.0)],
                        withholdings: vec![],
                    },
                    client_name: client.into(),
                    client_document_type: "RIF".into(),
                    client_document_number: "J-1".into(),
                    attachment_count: i64::try_from(files.len()).unwrap(),
                    payment: None,
                    recurring_invoice_id: None,
                    email_cc: Vec::new(),
                    email_bcc: Vec::new(),
                    email_sender_id: None,
                    emailed_via: None,
                    email_template_id: None,
                    emailed_template: None,
                    email: Default::default(),
                },
                client: None,
                settings: Settings::default(),
            },
            attachments: files
                .iter()
                .enumerate()
                .map(|(index, name)| StoredAttachment {
                    attachment: Attachment {
                        id: i64::try_from(index).unwrap() + 1,
                        invoice_id: id,
                        file_name: (*name).into(),
                        content_type: "application/octet-stream".into(),
                        size_bytes: 1,
                        send_by_email: false,
                        created_at: Utc::now(),
                    },
                    stored_name: format!("{id}-{name}"),
                })
                .collect(),
        }
    }

    fn bundle(mut invoices: Vec<ExportedInvoice>, locale: Language) -> ExportBundle {
        let settings = Settings {
            locale,
            ..Settings::default()
        };
        for invoice in &mut invoices {
            invoice.document.settings = settings.clone();
        }
        ExportBundle {
            export_id: 1,
            attempt: 1,
            kind: crate::domain::export::ExportKind::InvoiceZip,
            direction: InvoiceDirection::Issued,
            settings,
            stamp: at(),
            invoices,
            movements: Vec::new(),
            bank_accounts: Vec::new(),
        }
    }

    /// Archive in memory, attachments served from `files` by stored name.
    fn archive(bundle: &ExportBundle, files: &HashMap<String, Vec<u8>>) -> Vec<(String, Vec<u8>)> {
        let mut open = |stored: &StoredAttachment| -> std::io::Result<Option<Box<dyn Read>>> {
            Ok(files
                .get(&stored.stored_name)
                .map(|bytes| Box::new(std::io::Cursor::new(bytes.clone())) as Box<dyn Read>))
        };
        let (bytes, size) = write(Vec::new(), bundle, &mut open).unwrap();
        assert_eq!(bytes.len() as u64, size);
        read_entries(&bytes)
    }

    #[test]
    fn names_follow_the_requested_conventions() {
        assert_eq!(segment("Empresa anónima"), "Empresa-anonima");
        assert_eq!(segment("  Acme, C.A. _ Ñandú/Ltd  "), "Acme-CA-Nandu-Ltd");
        assert_eq!(segment("¿?"), "");
        assert_eq!(segment(&"a".repeat(80)).len(), MAX_SEGMENT);
        let one = bundle(
            vec![entry(1, "000001", "Empresa anónima", &[])],
            Language::Es,
        );
        assert_eq!(
            folder_names(&one, &SPANISH),
            ["000001_20-11-2026_Empresa-anonima"]
        );
        assert_eq!(
            folder_names(&one, &ENGLISH),
            ["000001_11-20-2026_Empresa-anonima"]
        );
        let folder = "000001_20-11-2026_Empresa-anonima";
        assert_eq!(
            attachment_name(folder, 0, "Comprobante de pago.PNG", &SPANISH),
            "000001_20-11-2026_Empresa-anonima_adjunto-1_Comprobante-de-pago.PNG"
        );
        assert_eq!(
            attachment_name(folder, 0, "Comprobante de pago.PNG", &ENGLISH),
            "000001_20-11-2026_Empresa-anonima_attachment-1_Comprobante-de-pago.PNG"
        );
        assert_eq!(
            attachment_name(folder, 1, ".env", &SPANISH),
            "000001_20-11-2026_Empresa-anonima_adjunto-2_env"
        );
        assert_eq!(
            attachment_name(folder, 2, "archivo", &SPANISH),
            "000001_20-11-2026_Empresa-anonima_adjunto-3_archivo"
        );
        assert_eq!(
            attachment_name(folder, 3, "¿?.tar.gz", &SPANISH),
            "000001_20-11-2026_Empresa-anonima_adjunto-4_tar.gz"
        );
    }

    #[test]
    fn attachment_names_never_escape_the_folder() {
        let folder = "000001_20-11-2026_Acme";
        for labels in [&SPANISH, &ENGLISH] {
            for raw in [
                "../x",
                "..",
                "a/../../b.pdf",
                "..\\..\\c.exe",
                "/etc/passwd",
            ] {
                let name = attachment_name(folder, 0, raw, labels);
                assert!(name.starts_with(folder), "{name}");
                assert!(
                    !name.contains('/') && !name.contains('\\') && !name.contains(".."),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn colliding_and_empty_names_stay_unique_and_readable() {
        let invoices = vec![
            entry(1, "A 1", "Acme", &[]),
            entry(2, "A-1", "acme", &[]),
            entry(3, "A/1", "ACME", &[]),
            entry(4, "000009", "¿?", &[]),
        ];
        assert_eq!(
            folder_names(&bundle(invoices.clone(), Language::Es), &SPANISH),
            [
                "A-1_20-11-2026_Acme",
                "A-1_20-11-2026_acme-2",
                "A-1_20-11-2026_ACME-3",
                "000009_20-11-2026_cliente-7"
            ]
        );
        assert_eq!(
            folder_names(&bundle(invoices, Language::En), &ENGLISH)[3],
            "000009_11-20-2026_client-7"
        );
    }

    #[test]
    fn spanish_archive_has_the_matrix_and_one_folder_per_invoice() {
        let data = bundle(
            vec![
                entry(
                    1,
                    "000001",
                    "Empresa anónima",
                    &["foto.jpg", "contrato.pdf", "borrado.txt"],
                ),
                entry(2, "000002", "Otra", &[]),
            ],
            Language::Es,
        );
        let files = HashMap::from([
            ("1-foto.jpg".to_string(), b"jpeg".to_vec()),
            ("1-contrato.pdf".to_string(), b"pdf".to_vec()),
        ]);
        let entries = archive(&data, &files);
        let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "facturador-20261120T153000.xlsx",
                "000001_20-11-2026_Empresa-anonima/",
                "000001_20-11-2026_Empresa-anonima/000001_20-11-2026_Empresa-anonima_nota-de-cobro.pdf",
                "000001_20-11-2026_Empresa-anonima/000001_20-11-2026_Empresa-anonima_adjunto-1_foto.jpg",
                "000001_20-11-2026_Empresa-anonima/000001_20-11-2026_Empresa-anonima_adjunto-2_contrato.pdf",
                "000002_20-11-2026_Otra/",
                "000002_20-11-2026_Otra/000002_20-11-2026_Otra_nota-de-cobro.pdf",
            ]
        );
        assert!(entries[2].1.starts_with(b"%PDF-"));
        assert!(entries[2].1.windows(15).any(|w| w == b"(Nota de cobro)"));
        assert_eq!(entries[3].1, b"jpeg");
        assert_eq!(entries[4].1, b"pdf");

        let workbook = read_entries(&entries[0].1);
        let sheet = |n: usize| {
            String::from_utf8(
                workbook
                    .iter()
                    .find(|(name, _)| name == &format!("xl/worksheets/sheet{n}.xml"))
                    .unwrap()
                    .1
                    .clone(),
            )
            .unwrap()
        };
        let invoices = sheet(1);
        for expected in [
            ">Número<",
            ">Estado<",
            ">Empresa anónima<",
            ">Pagada<",
            ">RIF J-1<",
            "<v>250</v>",
            "<v>40</v>",
            "<v>290</v>",
            "<v>7.25</v>",
            ">000001_20-11-2026_Empresa-anonima<",
        ] {
            assert!(
                invoices.contains(expected),
                "invoices sheet lacks {expected}"
            );
        }
        assert_eq!(invoices.matches("<row ").count(), 3);
        let items = sheet(2);
        assert_eq!(items.matches("<row ").count(), 5);
        assert!(items.contains(">Envío<"));
        let taxes = sheet(3);
        assert_eq!(taxes.matches("<row ").count(), 3);
        assert!(taxes.contains(">IVA<"));
    }

    #[test]
    fn english_accounts_get_english_names_and_labels() {
        let data = bundle(vec![entry(1, "1", "Acme", &["scan.png"])], Language::En);
        let files = HashMap::from([("1-scan.png".to_string(), b"png".to_vec())]);
        let entries = archive(&data, &files);
        let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "facturador-20261120T153000.xlsx",
                "1_11-20-2026_Acme/",
                "1_11-20-2026_Acme/1_11-20-2026_Acme_collection-note.pdf",
                "1_11-20-2026_Acme/1_11-20-2026_Acme_attachment-1_scan.png",
            ]
        );
        assert!(entries[2].1.windows(17).any(|w| w == b"(Collection note)"));
        let workbook = read_entries(&entries[0].1);
        let book = String::from_utf8(
            workbook
                .iter()
                .find(|(name, _)| name == "xl/workbook.xml")
                .unwrap()
                .1
                .clone(),
        )
        .unwrap();
        assert!(book.contains("name=\"Invoices\""));
        assert!(book.contains("name=\"Line items\""));
    }

    fn received_bundle(mut invoices: Vec<ExportedInvoice>, locale: Language) -> ExportBundle {
        for invoice in &mut invoices {
            invoice.document.view.invoice.direction = InvoiceDirection::Received;
        }
        ExportBundle {
            direction: InvoiceDirection::Received,
            ..bundle(invoices, locale)
        }
    }

    fn sheet_xml(entries: &[(String, Vec<u8>)], n: usize) -> String {
        let workbook = read_entries(&entries[0].1);
        String::from_utf8(
            workbook
                .iter()
                .find(|(name, _)| name == &format!("xl/worksheets/sheet{n}.xml"))
                .unwrap()
                .1
                .clone(),
        )
        .unwrap()
    }

    #[test]
    fn received_spanish_archives_are_named_after_payables_and_suppliers() {
        let data = received_bundle(
            vec![
                entry(1, "F-9", "Proveedor Uno", &["factura.pdf"]),
                entry(2, "F-10", "¿?", &[]),
            ],
            Language::Es,
        );
        let files = HashMap::from([("1-factura.pdf".to_string(), b"pdf".to_vec())]);
        let entries = archive(&data, &files);
        let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "facturador-pagar-20261120T153000.xlsx",
                "F-9_20-11-2026_Proveedor-Uno/",
                "F-9_20-11-2026_Proveedor-Uno/F-9_20-11-2026_Proveedor-Uno_nota-de-pago.pdf",
                "F-9_20-11-2026_Proveedor-Uno/F-9_20-11-2026_Proveedor-Uno_adjunto-1_factura.pdf",
                "F-10_20-11-2026_proveedor-7/",
                "F-10_20-11-2026_proveedor-7/F-10_20-11-2026_proveedor-7_nota-de-pago.pdf",
            ]
        );
        assert!(entries[2].1.windows(14).any(|w| w == b"(Nota de pago)"));
        for n in 1..=3 {
            let xml = sheet_xml(&entries, n);
            assert!(xml.contains(">Proveedor<"), "sheet {n}");
            assert!(!xml.contains(">Cliente<"), "sheet {n}");
        }
    }

    #[test]
    fn received_english_archives_are_named_after_payables_and_suppliers() {
        let data = received_bundle(
            vec![entry(1, "F-9", "Acme", &[]), entry(2, "F-10", "¿?", &[])],
            Language::En,
        );
        let entries = archive(&data, &HashMap::new());
        let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "facturador-payables-20261120T153000.xlsx",
                "F-9_11-20-2026_Acme/",
                "F-9_11-20-2026_Acme/F-9_11-20-2026_Acme_payment-note.pdf",
                "F-10_11-20-2026_supplier-7/",
                "F-10_11-20-2026_supplier-7/F-10_11-20-2026_supplier-7_payment-note.pdf",
            ]
        );
        assert!(entries[2].1.windows(14).any(|w| w == b"(Payment note)"));
        let xml = sheet_xml(&entries, 1);
        assert!(xml.contains(">Supplier<") && !xml.contains(">Client<"));
    }

    #[test]
    fn invoice_sheet_carries_the_withholdings_total_and_the_net_due() {
        for (locale, total, net) in [
            (Language::Es, ">Total retenciones<", ">Neto a pagar<"),
            (Language::En, ">Withholdings total<", ">Net due<"),
        ] {
            let mut withheld = entry(1, "1", "Acme", &[]);
            withheld.document.view.invoice.withholdings = vec![InvoiceWithholding::new(
                None,
                "Ret. IVA",
                75.0,
                WithholdingBase::Taxes,
            )];
            let entries = archive(&bundle(vec![withheld], locale), &HashMap::new());
            let xml = sheet_xml(&entries, 1);
            assert!(xml.contains(total) && xml.contains(net), "{locale:?}");
            let cell = |reference: &str| {
                let start = xml.find(&format!("<c r=\"{reference}\"")).unwrap();
                xml[start..xml[start..].find("</c>").unwrap() + start].to_string()
            };
            assert!(cell("I2").ends_with("<v>290</v>"), "{}", cell("I2"));
            assert!(cell("J2").ends_with("<v>30</v>"), "{}", cell("J2"));
            assert!(cell("K2").ends_with("<v>260</v>"), "{}", cell("K2"));
        }
    }

    #[test]
    fn issued_archives_keep_the_client_names() {
        let data = bundle(vec![entry(1, "1", "¿?", &[])], Language::En);
        let entries = archive(&data, &HashMap::new());
        assert_eq!(entries[0].0, "facturador-20261120T153000.xlsx");
        assert_eq!(
            entries[2].0,
            "1_11-20-2026_client-7/1_11-20-2026_client-7_collection-note.pdf"
        );
        assert!(sheet_xml(&entries, 1).contains(">Client<"));
    }

    #[test]
    fn the_sheets_follow_the_rounding_version_of_each_invoice() {
        use crate::domain::money::AmountsVersion;

        // `2.90` at 5 %: a half cent in the tax.
        let half_cent = |id: i64, version: AmountsVersion| {
            let mut note = entry(id, &format!("00000{id}"), "Acme", &[]);
            let invoice = &mut note.document.view.invoice;
            invoice.items = vec![InvoiceItem::new("Servicio", 1.0, 2.90)];
            invoice.taxes = vec![InvoiceTax::new(None, "IVA", 5.0)];
            invoice.exchange_rate = 1.0;
            invoice.rate_currency_code = invoice.currency_code.clone();
            invoice.amounts_version = version;
            note
        };
        let entries = archive(
            &bundle(
                vec![
                    half_cent(1, AmountsVersion::V1),
                    half_cent(2, AmountsVersion::V2),
                ],
                Language::Es,
            ),
            &HashMap::new(),
        );
        let invoices = sheet_xml(&entries, 1);
        let taxes = sheet_xml(&entries, 3);
        let cell = |xml: &str, reference: &str| {
            let start = xml.find(&format!("<c r=\"{reference}\"")).unwrap();
            xml[start..xml[start..].find("</c>").unwrap() + start].to_string()
        };
        // Rows 2 and 3 are the two invoices; I is the total and K the net.
        assert!(cell(&invoices, "I2").ends_with("<v>3.04</v>"));
        assert!(cell(&invoices, "I3").ends_with("<v>3.05</v>"));
        assert!(cell(&invoices, "K2").ends_with("<v>3.04</v>"));
        assert!(cell(&invoices, "K3").ends_with("<v>3.05</v>"));
        assert!(taxes.contains("<v>0.14</v>") && taxes.contains("<v>0.15</v>"));
    }
}
