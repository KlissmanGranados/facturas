//! Invoice PDF rendering with a dependency-free PDF writer.

pub mod document;
pub mod fonts;
pub mod invoice;
pub mod labels;

use crate::application::invoices::InvoiceDocument;
use crate::application::ports::{InvoiceRenderer, RenderedInvoice};

/// Renders invoices with the built-in PDF writer.
pub struct PdfInvoiceRenderer;

impl InvoiceRenderer for PdfInvoiceRenderer {
    fn render(&self, document: &InvoiceDocument) -> RenderedInvoice {
        RenderedInvoice {
            file_name: invoice::file_name(document),
            content_type: CONTENT_TYPE.to_string(),
            bytes: invoice::render(document),
        }
    }
}

pub const CONTENT_TYPE: &str = "application/pdf";
