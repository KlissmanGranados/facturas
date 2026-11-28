//! Minimal PDF 1.4 writer: pages with text, filled rectangles and lines,
//! using the two standard Helvetica fonts (no embedded font data).

use std::io::Write;

use super::fonts::{Font, encode};

const HEADER: &[u8] = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n";
const CATALOG_ID: usize = 1;
const PAGES_ID: usize = 2;
const INFO_ID: usize = 3;
const FIRST_FONT_ID: usize = 4;
const XREF_OFFSET_WIDTH: usize = 10;
const PRODUCER: &str = "Facturador";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color(pub f32, pub f32, pub f32);

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
    }
}

/// Formats a coordinate with at most two decimals, without trailing zeros.
fn num(value: f32) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

/// Encodes `text` as a PDF literal string, escaping delimiters.
fn literal(text: &str) -> Vec<u8> {
    let mut out = vec![b'('];
    for byte in encode(text) {
        if matches!(byte, b'(' | b')' | b'\\') {
            out.push(b'\\');
        }
        out.push(byte);
    }
    out.push(b')');
    out
}

#[derive(Debug, Default)]
pub struct Page {
    content: Vec<u8>,
}

impl Page {
    /// Draws `text` with its baseline starting at (`x`, `y`), origin bottom-left.
    pub fn text(&mut self, x: f32, y: f32, font: Font, size: f32, color: Color, text: &str) {
        if text.is_empty() {
            return;
        }
        let Color(r, g, b) = color;
        let _ = write!(
            self.content,
            "BT /{} {} Tf {} {} {} rg {} {} Td ",
            font.resource(),
            num(size),
            num(r),
            num(g),
            num(b),
            num(x),
            num(y)
        );
        self.content.extend(literal(text));
        self.content.extend_from_slice(b" Tj ET\n");
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, width: f32, height: f32, color: Color) {
        let Color(r, g, b) = color;
        let _ = writeln!(
            self.content,
            "{} {} {} rg {} {} {} {} re f",
            num(r),
            num(g),
            num(b),
            num(x),
            num(y),
            num(width),
            num(height)
        );
    }

    /// Strokes the outline of a rectangle.
    pub fn stroke_rect(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        line: f32,
        color: Color,
    ) {
        let Color(r, g, b) = color;
        let _ = writeln!(
            self.content,
            "{} {} {} RG {} w {} {} {} {} re S",
            num(r),
            num(g),
            num(b),
            num(line),
            num(x),
            num(y),
            num(width),
            num(height)
        );
    }

    /// Starts a block whose coordinates are rotated by `degrees` (counter
    /// clockwise) around `center`; close it with `restore`.
    pub fn rotate_around(&mut self, center: (f32, f32), degrees: f32) {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let _ = writeln!(
            self.content,
            "q {:.4} {:.4} {:.4} {:.4} {} {} cm",
            cos,
            sin,
            -sin,
            cos,
            num(center.0),
            num(center.1)
        );
    }

    pub fn restore(&mut self) {
        self.content.extend_from_slice(b"Q\n");
    }

    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: Color) {
        let Color(r, g, b) = color;
        let _ = writeln!(
            self.content,
            "{} {} {} RG {} w {} {} m {} {} l S",
            num(r),
            num(g),
            num(b),
            num(width),
            num(from.0),
            num(from.1),
            num(to.0),
            num(to.1)
        );
    }
}

pub struct PdfDocument {
    width: f32,
    height: f32,
    title: String,
    pages: Vec<Page>,
}

impl PdfDocument {
    pub fn new(width: f32, height: f32, title: &str) -> Self {
        Self {
            width,
            height,
            title: title.into(),
            pages: Vec::new(),
        }
    }

    pub fn add_page(&mut self) -> &mut Page {
        self.pages.push(Page::default());
        self.pages.last_mut().expect("page was just pushed")
    }

    pub fn pages_mut(&mut self) -> &mut [Page] {
        &mut self.pages
    }

    pub fn finish(mut self) -> Vec<u8> {
        if self.pages.is_empty() {
            self.add_page();
        }
        let first_page_id = FIRST_FONT_ID + Font::ALL.len();
        let page_ids: Vec<usize> = (0..self.pages.len())
            .map(|index| first_page_id + index * 2)
            .collect();
        let mut objects: Vec<Vec<u8>> = Vec::new();
        objects.push(format!("<< /Type /Catalog /Pages {PAGES_ID} 0 R >>").into_bytes());
        let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
        objects.push(
            format!(
                "<< /Type /Pages /Kids [{}] /Count {} >>",
                kids.join(" "),
                page_ids.len()
            )
            .into_bytes(),
        );
        let mut info = b"<< /Title ".to_vec();
        info.extend(literal(&self.title));
        info.extend(b" /Producer ");
        info.extend(literal(PRODUCER));
        info.extend(b" >>");
        objects.push(info);
        for font in Font::ALL {
            objects.push(
                format!(
                    "<< /Type /Font /Subtype /Type1 /BaseFont /{} /Encoding /WinAnsiEncoding >>",
                    font.base_name()
                )
                .into_bytes(),
            );
        }
        let fonts: Vec<String> = Font::ALL
            .iter()
            .enumerate()
            .map(|(index, font)| format!("/{} {} 0 R", font.resource(), FIRST_FONT_ID + index))
            .collect();
        for (page, page_id) in self.pages.iter().zip(&page_ids) {
            objects.push(
                format!(
                    "<< /Type /Page /Parent {PAGES_ID} 0 R /MediaBox [0 0 {} {}] \
                     /Resources << /Font << {} >> >> /Contents {} 0 R >>",
                    num(self.width),
                    num(self.height),
                    fonts.join(" "),
                    page_id + 1
                )
                .into_bytes(),
            );
            let mut stream = format!("<< /Length {} >>\nstream\n", page.content.len()).into_bytes();
            stream.extend_from_slice(&page.content);
            stream.extend_from_slice(b"\nendstream");
            objects.push(stream);
        }

        let mut out = HEADER.to_vec();
        let mut offsets = Vec::with_capacity(objects.len());
        for (index, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            let _ = writeln!(out, "{} 0 obj", index + 1);
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        for offset in offsets {
            let _ = writeln!(out, "{offset:0XREF_OFFSET_WIDTH$} 00000 n ");
        }
        let _ = write!(
            out,
            "trailer\n<< /Size {} /Root {CATALOG_ID} 0 R /Info {INFO_ID} 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object_offset(pdf: &[u8], id: usize) -> usize {
        let marker = format!("{id} 0 obj\n");
        pdf.windows(marker.len())
            .position(|window| window == marker.as_bytes())
            .unwrap()
    }

    #[test]
    fn writes_a_structurally_valid_pdf() {
        let mut document = PdfDocument::new(612.0, 792.0, "Factura (1)");
        let page = document.add_page();
        page.text(
            10.0,
            20.5,
            Font::Bold,
            12.0,
            Color(0.0, 0.0, 0.0),
            "Año (a\\b)",
        );
        page.fill_rect(0.0, 0.0, 5.0, 5.0, Color::rgb(255, 0, 0));
        page.line((0.0, 0.0), (10.0, 10.0), 0.5, Color(0.5, 0.5, 0.5));
        document.add_page();
        let pdf = document.finish();

        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/Count 2"));
        assert!(text.contains("/BaseFont /Helvetica-Bold"));
        assert!(text.contains("/Title (Factura \\(1\\))"));
        assert!(text.contains("BT /F2 12 Tf 0 0 0 rg 10 20.5 Td"));
        let encoded: &[u8] = b"(A\xF1o \\(a\\\\b\\))";
        assert!(pdf.windows(encoded.len()).any(|w| w == encoded));

        let startxref = text.rfind("startxref\n").unwrap() + "startxref\n".len();
        let xref: usize = text[startxref..].lines().next().unwrap().parse().unwrap();
        assert!(pdf[xref..].starts_with(b"xref\n0 10\n"));
        let tail = String::from_utf8(pdf[xref..].to_vec()).unwrap();
        let entries: Vec<usize> = tail
            .lines()
            .skip(3)
            .take(9)
            .map(|line| line[..10].parse().unwrap())
            .collect();
        for (index, offset) in entries.iter().enumerate() {
            assert_eq!(*offset, object_offset(&pdf, index + 1));
        }
    }

    #[test]
    fn coordinates_are_compact() {
        assert_eq!(num(10.0), "10");
        assert_eq!(num(0.126), "0.13");
        assert_eq!(num(-0.001), "0");
        assert_eq!(num(612.5), "612.5");
    }
}
