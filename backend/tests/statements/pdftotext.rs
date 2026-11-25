use std::process::Command;

use facturas_backend::application::ports::PdfTextExtractor;
use facturas_backend::domain::error::ErrorCode;
use facturas_backend::infrastructure::statements::pdftotext::PdftotextExtractor;

fn binary_available() -> bool {
    Command::new("pdftotext").arg("-v").output().is_ok()
}

/// A one-page PDF written by hand: no PDF library needed.
fn tiny_pdf(text: &str) -> Vec<u8> {
    let stream = format!("BT /F1 12 Tf 72 720 Td ({text}) Tj ET");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_string(),
        format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    pdf
}

#[tokio::test]
async fn the_adapter_extracts_the_text_layer_of_a_real_pdf() {
    if !binary_available() {
        eprintln!("skipping: pdftotext is not installed");
        return;
    }
    let extractor = PdftotextExtractor::new("pdftotext".into());
    let text = extractor
        .extract(&tiny_pdf("Saldo final 1.234,56"))
        .await
        .unwrap();
    assert!(text.contains("Saldo final 1.234,56"), "{text:?}");
}

#[tokio::test]
async fn the_adapter_reports_a_file_that_is_not_a_pdf_as_unreadable() {
    if !binary_available() {
        eprintln!("skipping: pdftotext is not installed");
        return;
    }
    let extractor = PdftotextExtractor::new("pdftotext".into());
    let failure = extractor
        .extract(b"%PDF-1.4 this is not a pdf")
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::StatementUnreadable);
}

#[tokio::test]
async fn a_missing_binary_is_an_internal_error_not_a_bad_file() {
    let extractor = PdftotextExtractor::new("/nonexistent/pdftotext".into());
    let failure = extractor.extract(&tiny_pdf("x")).await.unwrap_err();
    assert_eq!(failure.code, ErrorCode::InternalUnexpected);
}
