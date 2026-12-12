//! Invoice PDF layout: US Letter, issuer header, bill-to and currency blocks,
//! items table that continues on new pages, totals, notes and page footers.

use crate::application::invoices::InvoiceDocument;
use crate::domain::invoice::{
    Invoice, InvoiceDirection, InvoiceItem, InvoiceStatus, InvoiceWithholding,
};
use crate::domain::withholding::{SubtrahendKind, WithholdingBase, prefixed_name};

use super::document::{Color, Page, PdfDocument};
use super::fonts::Font;
use super::labels::{DirectionTexts, Labels, fill};

const PAGE_WIDTH: f32 = 612.0;
const PAGE_HEIGHT: f32 = 792.0;
const MARGIN: f32 = 48.0;
const RIGHT: f32 = PAGE_WIDTH - MARGIN;
const CONTENT_WIDTH: f32 = RIGHT - MARGIN;
const CONTENT_TOP: f32 = 56.0;
const CONTENT_BOTTOM: f32 = PAGE_HEIGHT - 72.0;
const FOOTER_RULE: f32 = PAGE_HEIGHT - 52.0;
const FOOTER_TEXT: f32 = PAGE_HEIGHT - 40.0;
const ACCENT_BAR: f32 = 8.0;
const BASELINE_RATIO: f32 = 0.78;

const INK: Color = Color::rgb(15, 23, 42);
const MUTED: Color = Color::rgb(100, 116, 139);
const ACCENT: Color = Color::rgb(30, 58, 138);
const RULE: Color = Color::rgb(226, 232, 240);
const ZEBRA: Color = Color::rgb(248, 250, 252);
const WHITE: Color = Color::rgb(255, 255, 255);
const PAID_GREEN: Color = Color::rgb(21, 128, 61);
const VOID_RED: Color = Color::rgb(248, 180, 180);

const TITLE_SIZE: f32 = 26.0;
const ISSUER_SIZE: f32 = 15.0;
const BODY_SIZE: f32 = 9.5;
const SMALL_SIZE: f32 = 8.0;
const CAPTION_SIZE: f32 = 7.5;
const LINE: f32 = 13.0;
const SMALL_LINE: f32 = 11.0;

const PARTY_WIDTH: f32 = 250.0;
const CURRENCY_X: f32 = MARGIN + 290.0;
const TABLE_HEADER_HEIGHT: f32 = 22.0;
const ROW_PADDING: f32 = 6.0;
const CELL_PADDING: f32 = 8.0;
const INDEX_RIGHT: f32 = MARGIN + 22.0;
const DESCRIPTION_X: f32 = MARGIN + 32.0;
const AMOUNT_RIGHT: f32 = RIGHT - CELL_PADDING;
const UNIT_PRICE_RIGHT: f32 = AMOUNT_RIGHT - 100.0;
const QUANTITY_RIGHT: f32 = UNIT_PRICE_RIGHT - 95.0;
const DESCRIPTION_WIDTH: f32 = QUANTITY_RIGHT - 52.0 - DESCRIPTION_X;
const TOTALS_WIDTH: f32 = 240.0;
const TOTALS_X: f32 = RIGHT - TOTALS_WIDTH;
const TOTALS_ROW: f32 = 18.0;
const LONG_LABEL_GAP: f32 = 14.0;
const TOTAL_BAND: f32 = 28.0;
const SECTION_GAP: f32 = 22.0;
const WATERMARK_SIZE: f32 = 84.0;
const WATERMARK_ANGLE: f32 = 30.0;
const WATERMARK_PADDING: f32 = 22.0;
const WATERMARK_LINE: f32 = 5.0;
const STAMP_BIG_SIZE: f32 = 20.0;
const STAMP_PADDING: f32 = 7.0;
const STAMP_MAX_WIDTH: f32 = 210.0;
const STAMP_MIN_WIDTH: f32 = 100.0;
const STAMP_GAP: f32 = 16.0;
/// Counter-clockwise tilt of the paid stamp, as in the previews (CSS -10deg).
const STAMP_ANGLE_DEGREES: f32 = 10.0;
const ELLIPSIS: &str = "…";
/// Fewer description lines than this are not worth splitting a row for.
const MIN_SPLIT_LINES: usize = 3;

/// Splits `text` into lines no wider than `max_width`, keeping paragraph
/// breaks and cutting words that do not fit on a line of their own.
fn wrap(text: &str, font: Font, size: f32, max_width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if font.width(&candidate, size) <= max_width {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            for c in word.chars() {
                let mut next = current.clone();
                next.push(c);
                if font.width(&next, size) > max_width && !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                    current.push(c);
                } else {
                    current = next;
                }
            }
        }
        lines.push(current);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// Shortens `text` with an ellipsis so it fits in `max_width`.
fn fit(text: &str, font: Font, size: f32, max_width: f32) -> String {
    if font.width(text, size) <= max_width {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidate = format!("{}{ELLIPSIS}", chars.iter().collect::<String>().trim_end());
        if font.width(&candidate, size) <= max_width {
            return candidate;
        }
    }
    ELLIPSIS.into()
}

/// "TYPE NUMBER", or empty when the number is blank (a bare type is no document).
fn document_label(document_type: &str, document_number: &str) -> String {
    if document_number.trim().is_empty() {
        String::new()
    } else {
        format!("{document_type} {document_number}")
    }
}

fn non_blank(values: impl IntoIterator<Item = String>) -> Vec<String> {
    values
        .into_iter()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .collect()
}

/// A rotated, bordered word across the middle of the page. It is drawn before
/// anything else so the content paints over it and stays readable.
fn draw_watermark(page: &mut Page, word: &str) {
    let font = Font::Bold;
    let width = font.width(word, WATERMARK_SIZE) + 2.0 * WATERMARK_PADDING;
    let height = WATERMARK_SIZE + 2.0 * WATERMARK_PADDING;
    page.rotate_around((PAGE_WIDTH / 2.0, PAGE_HEIGHT / 2.0), WATERMARK_ANGLE);
    page.stroke_rect(
        -width / 2.0,
        -height / 2.0,
        width,
        height,
        WATERMARK_LINE,
        VOID_RED,
    );
    let text_width = font.width(word, WATERMARK_SIZE);
    page.text(
        -text_width / 2.0,
        -WATERMARK_SIZE * BASELINE_RATIO / 2.0 - 4.0,
        font,
        WATERMARK_SIZE,
        VOID_RED,
        word,
    );
    page.restore();
}

/// Page cursor using top-down coordinates (points from the top edge).
struct Writer {
    document: PdfDocument,
    top: f32,
    /// Word drawn diagonally under the content of every page of a voided note.
    watermark: Option<&'static str>,
}

impl Writer {
    fn page(&mut self) -> &mut Page {
        let pages = self.document.pages_mut();
        let last = pages.len() - 1;
        &mut pages[last]
    }

    fn new_page(&mut self) {
        let page = self.document.add_page();
        if let Some(word) = self.watermark {
            draw_watermark(page, word);
        }
        page.fill_rect(
            0.0,
            PAGE_HEIGHT - ACCENT_BAR,
            PAGE_WIDTH,
            ACCENT_BAR,
            ACCENT,
        );
        self.top = CONTENT_TOP;
    }

    fn fits(&self, height: f32) -> bool {
        self.top + height <= CONTENT_BOTTOM
    }

    /// Description lines of one table row that still fit on this page.
    fn lines_that_fit(&self) -> usize {
        ((CONTENT_BOTTOM - self.top - 2.0 * ROW_PADDING) / LINE)
            .floor()
            .max(0.0) as usize
    }

    /// Description lines that fit right below the table header of a new page.
    fn lines_per_table_page() -> usize {
        ((CONTENT_BOTTOM - CONTENT_TOP - TABLE_HEADER_HEIGHT - 2.0 * ROW_PADDING) / LINE).floor()
            as usize
    }

    /// Draws `text` whose glyph box starts `top` points below the page top.
    fn text(&mut self, x: f32, top: f32, font: Font, size: f32, color: Color, text: &str) {
        let baseline = PAGE_HEIGHT - top - size * BASELINE_RATIO;
        self.page().text(x, baseline, font, size, color, text);
    }

    fn text_right(
        &mut self,
        right: f32,
        top: f32,
        font: Font,
        size: f32,
        color: Color,
        text: &str,
    ) {
        let x = right - font.width(text, size);
        self.text(x, top, font, size, color, text);
    }

    fn rect(&mut self, x: f32, top: f32, width: f32, height: f32, color: Color) {
        self.page()
            .fill_rect(x, PAGE_HEIGHT - top - height, width, height, color);
    }

    fn rule(&mut self, from: f32, to: f32, top: f32, width: f32, color: Color) {
        let y = PAGE_HEIGHT - top;
        self.page().line((from, y), (to, y), width, color);
    }
}

/// What the paid stamp says: the status word and, for notes reconciled with
/// the bank, the date and reference of the movement.
struct PaidStamp {
    word: &'static str,
    detail: Option<String>,
}

impl PaidStamp {
    fn height(&self) -> f32 {
        let detail = if self.detail.is_some() {
            4.0 + SMALL_SIZE
        } else {
            0.0
        };
        2.0 * STAMP_PADDING + 4.0 + STAMP_BIG_SIZE + detail
    }

    /// Fits the stamp into a free span: the box is narrowed so that, once
    /// tilted, its bounding box stays inside the span.
    fn fit_into(&self, span: f32) -> StampBox {
        let (sin, cos) = STAMP_ANGLE_DEGREES.to_radians().sin_cos();
        let height = self.height();
        let room = ((span - height * sin) / cos).min(STAMP_MAX_WIDTH);
        let inner = room - 2.0 * STAMP_PADDING;
        let word = fit(self.word, Font::Bold, STAMP_BIG_SIZE, inner);
        let detail = self
            .detail
            .as_deref()
            .map(|detail| fit(detail, Font::Bold, SMALL_SIZE, inner));
        let content = detail
            .iter()
            .map(|detail| Font::Bold.width(detail, SMALL_SIZE))
            .fold(Font::Bold.width(&word, STAMP_BIG_SIZE), f32::max);
        let width = (content + 2.0 * STAMP_PADDING + 8.0).min(room);
        StampBox {
            word,
            detail,
            width,
            height,
        }
    }
}

/// A stamp sized for its free span.
struct StampBox {
    word: String,
    detail: Option<String>,
    width: f32,
    height: f32,
}

impl StampBox {
    /// Width and height of the box once tilted by `STAMP_ANGLE_DEGREES`.
    fn rotated_bounds(&self) -> (f32, f32) {
        let (sin, cos) = STAMP_ANGLE_DEGREES.to_radians().sin_cos();
        (
            self.width * cos + self.height * sin,
            self.width * sin + self.height * cos,
        )
    }
}

struct InvoiceLayout<'a> {
    labels: &'static Labels,
    document: &'a InvoiceDocument,
    writer: Writer,
}

impl InvoiceLayout<'_> {
    fn invoice(&self) -> &Invoice {
        &self.document.view.invoice
    }

    fn currency_symbol(&self) -> String {
        let invoice = self.invoice();
        let symbol = invoice.currency_symbol.trim();
        if symbol.is_empty() {
            invoice.currency_code.clone()
        } else {
            symbol.to_string()
        }
    }

    fn money(&self, value: f64) -> String {
        self.labels.money(value, &self.currency_symbol())
    }

    fn subtrahend_label(
        &self,
        invoice: &Invoice,
        withholding: &InvoiceWithholding,
        label: String,
    ) -> String {
        let (Some(subtrahend), Some(code), Some(symbol)) = (
            withholding.subtrahend,
            withholding.subtrahend_currency_code.as_deref(),
            withholding.subtrahend_currency_symbol.as_deref(),
        ) else {
            return label;
        };
        let mut label = label;
        label.pop();
        let amount = self.labels.money(subtrahend, symbol);
        let spelled_out = match (
            withholding.subtrahend_kind,
            withholding.tax_unit_value,
            withholding.subtrahend_factor,
        ) {
            (SubtrahendKind::TaxUnitFactor, Some(unit), Some(factor)) => Some(fill(
                self.labels.subtrahend_tax_unit,
                &[
                    ("unit", &self.labels.rate(unit)),
                    ("percent", &self.labels.percent(withholding.rate)),
                    ("factor", &self.labels.rate(factor)),
                    ("amount", &amount),
                ],
            )),
            _ => None,
        };
        label.push_str(&format!(
            " - {}",
            spelled_out.unwrap_or_else(|| format!("{} {amount}", self.labels.subtrahend))
        ));
        if !invoice.currency_code.eq_ignore_ascii_case(code)
            && let Some(converted) = invoice.subtrahend_converted(withholding)
        {
            label.push_str(&format!(" ~ {}", self.money(converted)));
        }
        label.push(')');
        label
    }

    fn texts(&self) -> DirectionTexts {
        self.labels.direction(self.invoice().direction)
    }

    fn rate_text(&self) -> String {
        let invoice = self.invoice();
        fill(
            self.labels.rate_value,
            &[
                ("reference", &invoice.rate_currency_code),
                ("rate", &self.labels.rate(invoice.exchange_rate)),
                ("currency", &invoice.currency_code),
            ],
        )
    }

    fn header(&mut self) {
        let labels = self.labels;
        let texts = self.texts();
        let top = self.writer.top;

        let mut left = top;
        let party = self.account_party();
        match party {
            None => {
                self.writer.text(
                    MARGIN,
                    left,
                    Font::Bold,
                    BODY_SIZE,
                    MUTED,
                    labels.issuer_missing,
                );
                left += LINE;
            }
            Some((name, details)) => {
                let name = fit(name.trim(), Font::Bold, ISSUER_SIZE, PARTY_WIDTH + 40.0);
                self.writer
                    .text(MARGIN, left, Font::Bold, ISSUER_SIZE, INK, &name);
                left += ISSUER_SIZE + 6.0;
                for detail in details {
                    for line in wrap(&detail, Font::Regular, BODY_SIZE, PARTY_WIDTH + 40.0) {
                        self.writer
                            .text(MARGIN, left, Font::Regular, BODY_SIZE, MUTED, &line);
                        left += LINE;
                    }
                }
            }
        }

        let mut right = top;
        self.writer
            .text_right(RIGHT, right, Font::Bold, TITLE_SIZE, ACCENT, texts.title);
        right += TITLE_SIZE + 6.0;
        let number = self.invoice().invoice_number.trim().to_string();
        let number = if number.is_empty() {
            labels.no_number.to_string()
        } else {
            fill(labels.number, &[("number", &number)])
        };
        self.writer
            .text_right(RIGHT, right, Font::Bold, 11.0, INK, &number);
        right += 18.0;
        if self.invoice().direction == InvoiceDirection::Issued && !self.invoice().fiscal {
            self.writer
                .text_right(RIGHT, right, Font::Bold, 10.0, ACCENT, labels.non_fiscal);
            right += 16.0;
        }
        if let (Some(template), Some(reference)) = (texts.reference_line, self.supplier_reference())
        {
            let line = fill(template, &[("reference", &reference)]);
            let line = fit(&line, Font::Bold, 10.0, CONTENT_WIDTH - PARTY_WIDTH - 40.0);
            self.writer
                .text_right(RIGHT, right, Font::Bold, 10.0, ACCENT, &line);
            right += 16.0;
        }
        let date = self.labels.date(self.invoice().date);
        let date_width = Font::Bold.width(&date, BODY_SIZE);
        self.writer.text_right(
            RIGHT - date_width - 10.0,
            right,
            Font::Regular,
            BODY_SIZE,
            MUTED,
            labels.issue_date,
        );
        self.writer
            .text_right(RIGHT, right, Font::Bold, BODY_SIZE, INK, &date);
        right += LINE;

        self.writer.top = left.max(right) + 16.0;
        let top = self.writer.top;
        self.writer.rule(MARGIN, RIGHT, top, 1.0, RULE);
        self.writer.top += SECTION_GAP;
    }

    /// The supplier's own number of a payment note, when it has one.
    fn supplier_reference(&self) -> Option<String> {
        self.invoice()
            .supplier_reference
            .as_deref()
            .map(str::trim)
            .filter(|reference| !reference.is_empty())
            .map(str::to_string)
    }

    /// The account's own details; `None` while the issuer is not configured.
    fn account_party(&self) -> Option<(String, Vec<String>)> {
        let settings = &self.document.settings;
        if settings.issuer_name.trim().is_empty() {
            return None;
        }
        Some((
            settings.issuer_name.clone(),
            non_blank([
                settings.issuer_document.clone(),
                settings.issuer_address.clone(),
                settings.issuer_phone.clone(),
                settings.issuer_email.clone(),
            ]),
        ))
    }

    fn client_lines(&self) -> (String, Vec<String>) {
        let invoice = self.invoice();
        let view = &self.document.view;
        match &self.document.client {
            Some(client) => {
                let location = non_blank([client.address.clone(), client.city.clone()]).join(", ");
                (
                    client.name.clone(),
                    non_blank([
                        format!("{} {}", client.document_type, client.document_number),
                        location,
                        client.phone.clone(),
                        client.email.clone(),
                    ]),
                )
            }
            None if !view.client_name.trim().is_empty() => (
                view.client_name.clone(),
                non_blank([format!(
                    "{} {}",
                    view.client_document_type, view.client_document_number
                )]),
            ),
            None => (
                fill(
                    self.texts().unknown_counterparty,
                    &[("id", &invoice.client_id.to_string())],
                ),
                Vec::new(),
            ),
        }
    }

    /// The withholding agent line: the payer withholds, so the client on
    /// issued invoices and the account issuer on received ones.
    fn withheld_by(&self) -> String {
        let labels = self.labels;
        let (name, document) = match self.invoice().direction {
            InvoiceDirection::Issued => match &self.document.client {
                Some(client) => (
                    client.name.clone(),
                    document_label(&client.document_type, &client.document_number),
                ),
                None => (
                    self.document.view.client_name.clone(),
                    document_label(
                        &self.document.view.client_document_type,
                        &self.document.view.client_document_number,
                    ),
                ),
            },
            InvoiceDirection::Received => {
                let settings = &self.document.settings;
                (
                    settings.issuer_name.clone(),
                    settings.issuer_document.clone(),
                )
            }
        };
        let name = match (name.trim(), self.invoice().direction) {
            ("", InvoiceDirection::Issued) => fill(
                self.texts().unknown_counterparty,
                &[("id", &self.invoice().client_id.to_string())],
            ),
            ("", InvoiceDirection::Received) => labels.issuer_missing.to_string(),
            (name, _) => name.to_string(),
        };
        let document = document.trim();
        if document.is_empty() {
            fill(labels.withheld_by, &[("name", &name)])
        } else {
            fill(
                labels.withheld_by,
                &[("name", &format!("{name} ({document})"))],
            )
        }
    }

    fn parties(&mut self) {
        let labels = self.labels;
        let texts = self.texts();
        let top = self.writer.top;

        let mut left = top;
        self.writer.text(
            MARGIN,
            left,
            Font::Bold,
            CAPTION_SIZE,
            MUTED,
            texts.recipient,
        );
        left += CAPTION_SIZE + 8.0;
        let (name, details) = self.client_lines();
        for line in wrap(&name, Font::Bold, 11.0, PARTY_WIDTH) {
            self.writer.text(MARGIN, left, Font::Bold, 11.0, INK, &line);
            left += 15.0;
        }
        left += 2.0;
        for detail in details {
            for line in wrap(&detail, Font::Regular, BODY_SIZE, PARTY_WIDTH) {
                self.writer
                    .text(MARGIN, left, Font::Regular, BODY_SIZE, MUTED, &line);
                left += LINE;
            }
        }

        let mut right = top;
        self.writer.text(
            CURRENCY_X,
            right,
            Font::Bold,
            CAPTION_SIZE,
            MUTED,
            labels.currency,
        );
        right += CAPTION_SIZE + 8.0;
        let invoice = self.invoice().clone();
        let symbol = self.currency_symbol();
        let currency = if symbol == invoice.currency_code {
            invoice.currency_code.clone()
        } else {
            format!("{} ({symbol})", invoice.currency_code)
        };
        self.writer
            .text(CURRENCY_X, right, Font::Bold, 11.0, INK, &currency);
        right += 15.0 + 2.0;
        if invoice.needs_exchange_rate() {
            let rate = format!("{}: {}", labels.exchange_rate, self.rate_text());
            self.writer
                .text(CURRENCY_X, right, Font::Regular, BODY_SIZE, MUTED, &rate);
            right += LINE;
        }

        self.writer.top = left.max(right) + SECTION_GAP;
    }

    fn table_header(&mut self) {
        let labels = self.labels;
        let top = self.writer.top;
        self.writer
            .rect(MARGIN, top, CONTENT_WIDTH, TABLE_HEADER_HEIGHT, ACCENT);
        let text_top = top + (TABLE_HEADER_HEIGHT - CAPTION_SIZE) / 2.0;
        let caption = |writer: &mut Writer, text: &str, right: Option<f32>, x: f32| match right {
            Some(right) => {
                writer.text_right(right, text_top, Font::Bold, CAPTION_SIZE, WHITE, text)
            }
            None => writer.text(x, text_top, Font::Bold, CAPTION_SIZE, WHITE, text),
        };
        caption(&mut self.writer, labels.col_index, Some(INDEX_RIGHT), 0.0);
        caption(
            &mut self.writer,
            labels.col_description,
            None,
            DESCRIPTION_X,
        );
        caption(
            &mut self.writer,
            labels.col_quantity,
            Some(QUANTITY_RIGHT),
            0.0,
        );
        caption(
            &mut self.writer,
            labels.col_unit_price,
            Some(UNIT_PRICE_RIGHT),
            0.0,
        );
        caption(&mut self.writer, labels.col_amount, Some(AMOUNT_RIGHT), 0.0);
        self.writer.top += TABLE_HEADER_HEIGHT;
    }

    fn items(&mut self) {
        self.table_header();
        let items: Vec<_> = self
            .invoice()
            .items
            .iter()
            .filter(|item| !item.description.trim().is_empty())
            .cloned()
            .collect();
        if items.is_empty() {
            let top = self.writer.top + ROW_PADDING + 4.0;
            self.writer.text(
                DESCRIPTION_X,
                top,
                Font::Regular,
                BODY_SIZE,
                MUTED,
                self.labels.no_items,
            );
            self.writer.top += LINE + 2.0 * ROW_PADDING + 8.0;
            let top = self.writer.top;
            self.writer.rule(MARGIN, RIGHT, top, 0.5, RULE);
        }
        for (index, item) in items.iter().enumerate() {
            let mut lines = wrap(
                &item.description,
                Font::Regular,
                BODY_SIZE,
                DESCRIPTION_WIDTH,
            );
            if lines.is_empty() {
                lines.push(String::new());
            }
            let mut first = 0;
            while first < lines.len() {
                let remaining = lines.len() - first;
                let mut capacity = self.writer.lines_that_fit();
                // Move to a new page when the rest does not fit here and either
                // almost nothing fits, or the whole row would fit on a new page.
                let row_fits_on_new_page =
                    first == 0 && remaining <= Writer::lines_per_table_page();
                if remaining > capacity && (capacity < MIN_SPLIT_LINES || row_fits_on_new_page) {
                    self.writer.new_page();
                    self.table_header();
                    capacity = self.writer.lines_that_fit();
                }
                let count = remaining.min(capacity.max(1));
                self.item_chunk(index, item, &lines[first..first + count], first == 0);
                first += count;
            }
        }
        self.writer.top += SECTION_GAP - 6.0;
    }

    /// Draws `lines` of one item as a table row; the first chunk of an item
    /// also carries its number, quantity and amounts.
    fn item_chunk(&mut self, index: usize, item: &InvoiceItem, lines: &[String], first: bool) {
        let height = lines.len() as f32 * LINE + 2.0 * ROW_PADDING;
        let top = self.writer.top;
        if index % 2 == 1 {
            self.writer.rect(MARGIN, top, CONTENT_WIDTH, height, ZEBRA);
        }
        let text_top = top + ROW_PADDING + 1.5;
        for (line_index, line) in lines.iter().enumerate() {
            self.writer.text(
                DESCRIPTION_X,
                text_top + line_index as f32 * LINE,
                Font::Regular,
                BODY_SIZE,
                INK,
                line,
            );
        }
        if first {
            let quantity = self.labels.quantity(item.quantity);
            let unit_price = self.money(item.unit_price);
            let amount = self.money(self.invoice().item_subtotal(item));
            let number = (index + 1).to_string();
            self.writer.text_right(
                INDEX_RIGHT,
                text_top,
                Font::Regular,
                BODY_SIZE,
                MUTED,
                &number,
            );
            self.writer.text_right(
                QUANTITY_RIGHT,
                text_top,
                Font::Regular,
                BODY_SIZE,
                INK,
                &quantity,
            );
            self.writer.text_right(
                UNIT_PRICE_RIGHT,
                text_top,
                Font::Regular,
                BODY_SIZE,
                INK,
                &unit_price,
            );
            self.writer
                .text_right(AMOUNT_RIGHT, text_top, Font::Bold, BODY_SIZE, INK, &amount);
        }
        self.writer.top += height;
        let bottom = self.writer.top;
        self.writer.rule(MARGIN, RIGHT, bottom, 0.5, RULE);
    }

    fn totals(&mut self) {
        let labels = self.labels;
        let invoice = self.invoice().clone();
        let totals = invoice.totals();
        let mut rows = vec![(labels.subtotal.to_string(), self.money(totals.subtotal))];
        for tax in &invoice.taxes {
            rows.push((
                format!("{} ({})", tax.name, labels.percent(tax.rate)),
                self.money(invoice.tax_amount(tax, &totals)),
            ));
        }
        let has_withholdings = !invoice.withholdings.is_empty();
        let mut bold_rows = Vec::new();
        if has_withholdings {
            bold_rows.push((labels.total_row.to_string(), self.money(totals.total)));
            for withholding in &invoice.withholdings {
                let percent = labels.percent(withholding.rate);
                let name = prefixed_name(&withholding.name);
                let label = match withholding.base {
                    WithholdingBase::Subtotal => format!("{name} ({percent})"),
                    WithholdingBase::Taxes => fill(
                        labels.withholding_on_taxes,
                        &[("name", &name), ("percent", &percent)],
                    ),
                    WithholdingBase::Tax => {
                        let tax = invoice
                            .taxes
                            .iter()
                            .find(|tax| Some(&tax.key) == withholding.base_tax_key.as_ref());
                        match tax {
                            Some(tax) => fill(
                                labels.withholding_on_tax,
                                &[("name", &name), ("percent", &percent), ("tax", &tax.name)],
                            ),
                            None => format!("{name} ({percent})"),
                        }
                    }
                };
                let label = self.subtrahend_label(&invoice, withholding, label);
                let amount = invoice.withholding_amount(withholding, &totals);
                bold_rows.push((label, format!("-{}", self.money(amount))));
            }
        }
        // Long withholding labels widen the whole block to the left, so every
        // label keeps the same left edge instead of jutting out on its own.
        let bold_font = |index: usize| {
            if index == 0 {
                Font::Bold
            } else {
                Font::Regular
            }
        };
        let widest = bold_rows
            .iter()
            .enumerate()
            .map(|(index, (label, value))| {
                let font = bold_font(index);
                font.width(label, BODY_SIZE) + LONG_LABEL_GAP + font.width(value, BODY_SIZE)
            })
            .fold(0.0_f32, f32::max);
        let block_x = (AMOUNT_RIGHT - widest - CELL_PADDING)
            .floor()
            .clamp(MARGIN, TOTALS_X);
        let block_width = RIGHT - block_x;
        let label_x = block_x + CELL_PADDING;
        let withheld_by = has_withholdings.then(|| self.withheld_by());
        let stamp = self.paid_stamp();
        let beside = stamp.is_some() && block_x - MARGIN - STAMP_GAP >= STAMP_MIN_WIDTH;
        let stamp_span = if beside {
            block_x - STAMP_GAP - MARGIN
        } else {
            RIGHT - MARGIN
        };
        let stamp_box = stamp.as_ref().map(|stamp| stamp.fit_into(stamp_span));
        let stamp_height = stamp_box
            .as_ref()
            .map_or(0.0, |sbox| sbox.rotated_bounds().1);
        let converts = invoice.needs_exchange_rate();
        let mut height = (rows.len() + bold_rows.len() + usize::from(has_withholdings)) as f32
            * TOTALS_ROW
            + TOTAL_BAND
            + if converts {
                TOTALS_ROW + SMALL_LINE + 6.0
            } else {
                0.0
            };
        // The stamp lives in the empty space left of the totals; when long
        // labels leave no room it takes its own row below them instead.
        if beside {
            height = height.max(stamp_height + 4.0);
        } else if stamp.is_some() {
            height += stamp_height + 8.0;
        }
        if !self.writer.fits(height) {
            self.writer.new_page();
        }
        if let (Some(sbox), true) = (&stamp_box, beside) {
            let top = self.writer.top + 4.0;
            self.draw_stamp(sbox, MARGIN, block_x - STAMP_GAP, top);
        }

        for (label, value) in rows {
            let top = self.writer.top + 4.0;
            let label = fit(&label, Font::Regular, BODY_SIZE, block_width - 110.0);
            self.writer
                .text(label_x, top, Font::Regular, BODY_SIZE, MUTED, &label);
            self.writer
                .text_right(AMOUNT_RIGHT, top, Font::Regular, BODY_SIZE, INK, &value);
            self.writer.top += TOTALS_ROW;
        }

        for (index, (label, value)) in bold_rows.into_iter().enumerate() {
            let top = self.writer.top + 4.0;
            let font = bold_font(index);
            let (label_color, value_color) = if index == 0 { (INK, INK) } else { (MUTED, INK) };
            let room = AMOUNT_RIGHT - font.width(&value, BODY_SIZE) - LONG_LABEL_GAP - label_x;
            let label = fit(&label, font, BODY_SIZE, room);
            self.writer
                .text(label_x, top, font, BODY_SIZE, label_color, &label);
            self.writer
                .text_right(AMOUNT_RIGHT, top, font, BODY_SIZE, value_color, &value);
            self.writer.top += TOTALS_ROW;
            if let (0, Some(subtitle)) = (index, &withheld_by) {
                let top = self.writer.top + 4.0;
                let subtitle = fit(subtitle, Font::Regular, SMALL_SIZE, AMOUNT_RIGHT - label_x);
                self.writer
                    .text(label_x, top, Font::Regular, SMALL_SIZE, MUTED, &subtitle);
                self.writer.top += TOTALS_ROW;
            }
        }

        let top = self.writer.top + 2.0;
        self.writer
            .rect(block_x, top, block_width, TOTAL_BAND - 4.0, ACCENT);
        let text_top = top + (TOTAL_BAND - 4.0 - 11.0) / 2.0;
        let band_label = if has_withholdings {
            labels.net_due
        } else {
            labels.total
        };
        let total_label = fill(band_label, &[("code", &invoice.currency_code)]);
        self.writer
            .text(label_x, text_top, Font::Bold, 10.0, WHITE, &total_label);
        let band_amount = if has_withholdings {
            totals.amount_due
        } else {
            totals.total
        };
        let total = self.money(band_amount);
        self.writer.text_right(
            AMOUNT_RIGHT,
            text_top - 0.5,
            Font::Bold,
            12.0,
            WHITE,
            &total,
        );
        self.writer.top += TOTAL_BAND;

        if converts {
            let top = self.writer.top + 4.0;
            let equivalent = fill(labels.equivalent, &[("code", &invoice.rate_currency_code)]);
            let symbol = if invoice.rate_currency_symbol.trim().is_empty() {
                &invoice.rate_currency_code
            } else {
                &invoice.rate_currency_symbol
            };
            let equivalent_amount = if has_withholdings {
                totals.amount_due_in_rate_currency
            } else {
                totals.total_in_rate_currency
            };
            let amount = labels.money(equivalent_amount, symbol);
            self.writer
                .text(label_x, top, Font::Regular, BODY_SIZE, MUTED, &equivalent);
            self.writer
                .text_right(AMOUNT_RIGHT, top, Font::Bold, BODY_SIZE, INK, &amount);
            self.writer.top += TOTALS_ROW;
            let rate = format!("{}: {}", labels.exchange_rate, self.rate_text());
            let top = self.writer.top;
            self.writer
                .text_right(AMOUNT_RIGHT, top, Font::Regular, SMALL_SIZE, MUTED, &rate);
            self.writer.top += SMALL_LINE;
        }
        if let (Some(sbox), false) = (&stamp_box, beside) {
            let top = self.writer.top + 8.0;
            self.draw_stamp(sbox, MARGIN, RIGHT, top);
            self.writer.top += stamp_height + 8.0;
        }
        self.writer.top += SECTION_GAP;
    }

    /// The stamp of a paid note, `None` for any other status.
    fn paid_stamp(&self) -> Option<PaidStamp> {
        if self.invoice().status != InvoiceStatus::Paid {
            return None;
        }
        let detail = self.document.view.payment.as_ref().map(|payment| {
            let date = self.labels.date(payment.date);
            match payment
                .reference
                .as_deref()
                .map(str::trim)
                .filter(|reference| !reference.is_empty())
            {
                Some(reference) => format!(
                    "{date} · {}",
                    fill(self.labels.payment_reference, &[("reference", reference)])
                ),
                None => date,
            }
        });
        Some(PaidStamp {
            word: self.texts().paid,
            detail,
        })
    }

    /// Draws the stamp tilted around its own center, which sits in the middle
    /// of the free span `from..to`; its tilted bounding box starts `top`
    /// points below the page top.
    fn draw_stamp(&mut self, sbox: &StampBox, from: f32, to: f32, top: f32) {
        let (_, rotated_height) = sbox.rotated_bounds();
        let center_x = from + (to - from) / 2.0;
        let center_y = PAGE_HEIGHT - top - rotated_height / 2.0;
        let (width, height) = (sbox.width, sbox.height);
        let page = self.writer.page();
        page.rotate_around((center_x, center_y), STAMP_ANGLE_DEGREES);
        page.stroke_rect(-width / 2.0, -height / 2.0, width, height, 2.0, PAID_GREEN);
        page.stroke_rect(
            -width / 2.0 + 3.5,
            -height / 2.0 + 3.5,
            width - 7.0,
            height - 7.0,
            0.75,
            PAID_GREEN,
        );
        let mut line_top = STAMP_PADDING + 2.0;
        let baseline = |line_top: f32, size: f32| height / 2.0 - line_top - size * BASELINE_RATIO;
        let x = -Font::Bold.width(&sbox.word, STAMP_BIG_SIZE) / 2.0;
        page.text(
            x,
            baseline(line_top, STAMP_BIG_SIZE),
            Font::Bold,
            STAMP_BIG_SIZE,
            PAID_GREEN,
            &sbox.word,
        );
        line_top += STAMP_BIG_SIZE + 4.0;
        if let Some(detail) = &sbox.detail {
            let x = -Font::Bold.width(detail, SMALL_SIZE) / 2.0;
            page.text(
                x,
                baseline(line_top, SMALL_SIZE),
                Font::Bold,
                SMALL_SIZE,
                PAID_GREEN,
                detail,
            );
        }
        page.restore();
    }

    fn notes(&mut self) {
        let notes = self.invoice().notes.trim().to_string();
        if notes.is_empty() {
            return;
        }
        if !self.writer.fits(CAPTION_SIZE + 8.0 + LINE) {
            self.writer.new_page();
        }
        let top = self.writer.top;
        self.writer.text(
            MARGIN,
            top,
            Font::Bold,
            CAPTION_SIZE,
            MUTED,
            self.labels.notes,
        );
        self.writer.top += CAPTION_SIZE + 8.0;
        for line in wrap(&notes, Font::Regular, BODY_SIZE, CONTENT_WIDTH) {
            if !self.writer.fits(LINE) {
                self.writer.new_page();
            }
            let top = self.writer.top;
            self.writer
                .text(MARGIN, top, Font::Regular, BODY_SIZE, INK, &line);
            self.writer.top += LINE;
        }
    }

    fn footers(&mut self) {
        let number = self.invoice().invoice_number.trim().to_string();
        let texts = self.texts();
        let footer = match (number.is_empty(), self.supplier_reference()) {
            (true, _) => self.labels.footer_unnumbered.to_string(),
            (false, Some(reference)) if texts.reference_line.is_some() => fill(
                texts.footer_referenced,
                &[("number", &number), ("reference", &reference)],
            ),
            (false, _) => fill(texts.footer, &[("number", &number)]),
        };
        let pages = self.writer.document.pages_mut().len();
        for index in 0..pages {
            let page_label = fill(
                self.labels.page,
                &[
                    ("page", &(index + 1).to_string()),
                    ("pages", &pages.to_string()),
                ],
            );
            let page = &mut self.writer.document.pages_mut()[index];
            let rule_y = PAGE_HEIGHT - FOOTER_RULE;
            page.line((MARGIN, rule_y), (RIGHT, rule_y), 0.5, RULE);
            let baseline = PAGE_HEIGHT - FOOTER_TEXT - SMALL_SIZE * BASELINE_RATIO;
            page.text(MARGIN, baseline, Font::Regular, SMALL_SIZE, MUTED, &footer);
            let x = RIGHT - Font::Regular.width(&page_label, SMALL_SIZE);
            page.text(x, baseline, Font::Regular, SMALL_SIZE, MUTED, &page_label);
        }
    }
}

/// File name offered for the downloaded PDF, e.g. `nota-de-cobro-000001.pdf`.
pub fn file_name(document: &InvoiceDocument) -> String {
    let labels = Labels::of(document.settings.locale);
    let number: String = document
        .view
        .invoice
        .invoice_number
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let number = if number.is_empty() {
        document.view.invoice.id.to_string()
    } else {
        number
    };
    fill(
        labels.direction(document.view.invoice.direction).file_name,
        &[("number", &number)],
    )
}

pub fn render(document: &InvoiceDocument) -> Vec<u8> {
    let labels = Labels::of(document.settings.locale);
    let number = document.view.invoice.invoice_number.trim();
    let title = format!(
        "{} {number}",
        labels.direction(document.view.invoice.direction).title
    );
    let mut layout = InvoiceLayout {
        labels,
        document,
        writer: Writer {
            document: PdfDocument::new(PAGE_WIDTH, PAGE_HEIGHT, title.trim()),
            top: CONTENT_TOP,
            watermark: (document.view.invoice.status == InvoiceStatus::Voided)
                .then_some(labels.voided),
        },
    };
    layout.writer.new_page();
    layout.header();
    layout.parties();
    layout.items();
    layout.totals();
    layout.notes();
    layout.footers();
    layout.writer.document.finish()
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::application::ports::InvoiceView;
    use crate::domain::client::Client;
    use crate::domain::invoice::{InvoiceStatus, InvoiceTax};
    use crate::domain::settings::{Language, Settings};
    use crate::domain::withholding::WithholdingBase;

    fn sample(items: usize, locale: Language) -> InvoiceDocument {
        InvoiceDocument {
            view: InvoiceView {
                invoice: Invoice {
                    id: 9,
                    direction: InvoiceDirection::Issued,
                    invoice_number: "000123".into(),
                    supplier_reference: None,
                    fiscal: true,
                    date: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
                    client_id: 4,
                    notes: "Pago a 15 días.\nGracias por su compra.".into(),
                    currency_code: "VES".into(),
                    currency_symbol: "Bs".into(),
                    exchange_rate: 36.5,
                    exchange_rate_source: None,
                    rate_currency_code: "USD".into(),
                    rate_currency_symbol: "$".into(),
                    amounts_in: Default::default(),
                    attach_pdf: true,
                    amounts_version: crate::domain::money::AmountsVersion::V1,
                    status: InvoiceStatus::Pending,
                    items: (0..items)
                        .map(|index| {
                            InvoiceItem::new(
                                format!("Servicio de consultoría técnica número {index} con una descripción larga que debe ocupar varias líneas"),
                                2.0,
                                1825.0,
                            )
                        })
                        .collect(),
                    taxes: vec![InvoiceTax::new(Some(1), "IVA", 16.0)],
                    withholdings: vec![],
                },
                client_name: "Acme".into(),
                client_document_type: "RIF".into(),
                client_document_number: "J-123".into(),
                attachment_count: 0,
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
            client: Some(Client {
                id: 4,
                name: "Acme, C.A.".into(),
                document_type: "RIF".into(),
                document_number: "J-12345678-9".into(),
                email: "pagos@acme.test".into(),
                billing_email: String::new(),
                phone: "+58 212 555 0000".into(),
                address: "Av. Principal".into(),
                city: "Caracas".into(),
                invoice_count: 1,
            }),
            settings: Settings {
                issuer_name: "Mi Empresa, C.A.".into(),
                issuer_document: "J-98765432-1".into(),
                locale,
                ..Settings::default()
            },
        }
    }

    fn text(pdf: &[u8]) -> String {
        pdf.iter().map(|byte| char::from(*byte)).collect()
    }

    #[test]
    fn non_fiscal_collection_notes_carry_the_mark_and_fiscal_ones_do_not() {
        for (locale, mark) in [
            (Language::Es, "(NO FISCAL)"),
            (Language::En, "(NON-FISCAL)"),
        ] {
            let fiscal = sample(1, locale);
            assert!(!text(&render(&fiscal)).contains(mark));
            let mut non_fiscal = sample(1, locale);
            non_fiscal.view.invoice.fiscal = false;
            non_fiscal.view.invoice.invoice_number = "NF-000001".into();
            assert!(text(&render(&non_fiscal)).contains(mark), "missing {mark}");
        }
    }

    #[test]
    fn renders_every_section_with_the_rate_in_the_new_direction() {
        let pdf = render(&sample(2, Language::Es));
        let content = text(&pdf);
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(content.contains("/Count 1"));
        for expected in [
            "(Nota de cobro)",
            "(N.º 000123)",
            "(20/11/2026)",
            "(Mi Empresa, C.A.)",
            "(COBRADO A)",
            "(Acme, C.A.)",
            "(RIF J-12345678-9)",
            "(Av. Principal, Caracas)",
            "(VES \\(Bs\\))",
            "(Tasa de cambio: 1 USD = 36,50 VES)",
            "(Bs 3.650,00)",
            "(Subtotal)",
            "(Bs 7.300,00)",
            "(IVA \\(16\u{a0}%\\))",
            "(TOTAL VES)",
            "(Bs 8.468,00)",
            "(Equivalente en USD)",
            "($232,00)",
            "(NOTAS)",
            "(Gracias por su compra.)",
            "(Página 1 de 1)",
        ] {
            assert!(content.contains(expected), "missing {expected}");
        }
        assert!(!content.contains("(FACTURA)"));
        assert!(content.contains("(Nota de cobro 000123 · Generado con Facturador)"));
    }

    fn withheld(locale: Language) -> InvoiceDocument {
        let mut document = sample(2, locale);
        document.view.invoice.withholdings = vec![
            InvoiceWithholding::new(Some(1), "Ret. IVA", 75.0, WithholdingBase::Taxes),
            InvoiceWithholding::new(None, "Ret. ISLR", 2.0, WithholdingBase::Subtotal),
        ];
        document
    }

    #[test]
    fn withholdings_add_negative_rows_and_move_the_band_to_the_net_due() {
        let content = text(&render(&withheld(Language::Es)));
        for expected in [
            "(Subtotal)",
            "(Bs 7.300,00)",
            "(IVA \\(16\u{a0}%\\))",
            "(Total)",
            "(Bs 8.468,00)",
            "(Ret. IVA \\(75\u{a0}% de impuestos\\))",
            "(-Bs 876,00)",
            "(Ret. ISLR \\(2\u{a0}%\\))",
            "(-Bs 146,00)",
            "(NETO A PAGAR VES)",
            "(Bs 7.446,00)",
            "(Equivalente en USD)",
            "($204,00)",
        ] {
            assert!(content.contains(expected), "missing {expected}");
        }
        assert!(!content.contains("(TOTAL VES)"));
        assert!(!content.contains("($232,00)"));
        let english = text(&render(&withheld(Language::En)));
        for expected in ["(Ret. IVA \\(75% of taxes\\))", "(NET DUE VES)", "(Total)"] {
            assert!(english.contains(expected), "missing {expected}");
        }
    }

    #[test]
    fn a_withholding_on_one_tax_names_that_tax_in_both_locales() {
        let on_tax = |locale: Language| {
            let mut document = sample(2, locale);
            document.view.invoice.taxes[0].key = "t1".into();
            document.view.invoice.withholdings = vec![
                InvoiceWithholding::new(None, "Ret. IVA", 75.0, WithholdingBase::Tax).on_tax("t1"),
            ];
            text(&render(&document))
        };
        assert!(on_tax(Language::Es).contains("(Ret. IVA \\(75\u{a0}% de IVA\\))"));
        assert!(on_tax(Language::En).contains("(Ret. IVA \\(75% of IVA\\))"));
    }

    #[test]
    fn issued_withholdings_name_the_client_as_the_withholding_agent() {
        let es = text(&render(&withheld(Language::Es)));
        let subtitle = es.find("(Retenido por: Acme, C.A. \\(RIF J-12345678-9\\))");
        let first_row = es.find("(Ret. IVA");
        assert!(subtitle.is_some(), "missing subtitle");
        assert!(subtitle < first_row, "subtitle must precede the rows");
        let en = text(&render(&withheld(Language::En)));
        assert!(en.contains("(Withheld by: Acme, C.A. \\(RIF J-12345678-9\\))"));
    }

    #[test]
    fn issued_withholdings_omit_the_document_when_its_number_is_blank() {
        let mut document = withheld(Language::Es);
        if let Some(client) = document.client.as_mut() {
            client.document_type = "RIF".to_string();
            client.document_number = "  ".to_string();
        }
        document.view.client_document_type = "RIF".to_string();
        document.view.client_document_number = String::new();
        let es = text(&render(&document));
        assert!(es.contains("(Retenido por: Acme, C.A.)"), "{es}");
        assert!(!es.contains("Retenido por: Acme, C.A. \\("));
    }

    #[test]
    fn received_withholdings_name_the_account_issuer_as_the_withholding_agent() {
        let mut document = withheld(Language::Es);
        document.view.invoice.direction = InvoiceDirection::Received;
        let es = text(&render(&document));
        assert!(es.contains("(Retenido por: Mi Empresa, C.A. \\(J-98765432-1\\))"));
        assert!(!es.contains("Retenido por: Acme"));
        document.settings.issuer_document.clear();
        let es = text(&render(&document));
        assert!(es.contains("(Retenido por: Mi Empresa, C.A.)"));
    }

    #[test]
    fn invoices_without_withholdings_have_no_withheld_by_subtitle() {
        for locale in [Language::Es, Language::En] {
            let content = text(&render(&sample(2, locale)));
            assert!(!content.contains("Retenido por"));
            assert!(!content.contains("Withheld by"));
        }
    }

    fn with_subtrahend(mut document: InvoiceDocument) -> InvoiceDocument {
        document.view.invoice.withholdings = vec![
            InvoiceWithholding::new(None, "Ret. ISLR", 3.0, WithholdingBase::Subtotal)
                .with_subtrahend(Some(400.0), "VES", "Bs"),
            InvoiceWithholding::new(None, "Ret. IVA", 75.0, WithholdingBase::Taxes)
                .with_subtrahend(Some(100.0), "VES", "Bs"),
        ];
        document
    }

    /// PDF x of the string drawn as `(needle...`.
    fn x_of(content: &str, needle: &str) -> f32 {
        let end = content
            .find(&format!(" Td ({needle}"))
            .unwrap_or_else(|| panic!("missing {needle}"));
        let tokens: Vec<&str> = content[..end].split_whitespace().collect();
        tokens[tokens.len() - 2].parse().unwrap()
    }

    #[test]
    fn long_withholding_labels_stay_left_aligned_with_the_other_totals() {
        let mut document = sample(2, Language::Es);
        document.view.invoice.withholdings =
            vec![
                InvoiceWithholding::new(None, "ISLR", 3.0, WithholdingBase::Subtotal)
                    .with_subtrahend(Some(107.5), "VES", "Bs"),
                InvoiceWithholding::new(None, "Ret. IVA", 75.0, WithholdingBase::Taxes)
                    .with_subtrahend(Some(100.0), "VES", "Bs"),
            ];
        let content = text(&render(&document));
        assert!(content.contains("(Ret. ISLR \\(3\u{a0}% - sustraendo Bs 107,50\\))"));
        let subtotal = x_of(&content, "Subtotal)");
        for needle in [
            "IVA \\(16",
            "Total)",
            "Ret. ISLR",
            "Ret. IVA",
            "NETO A PAGAR",
        ] {
            let x = x_of(&content, needle);
            assert!(
                (x - subtotal).abs() < 0.01,
                "{needle} at x={x}, subtotal at {subtotal}"
            );
        }
    }

    #[test]
    fn a_tax_unit_subtrahend_spells_out_its_figures_in_both_locales() {
        for (locale, expected) in [
            (
                Language::Es,
                "(Ret. ISLR \\(3\u{a0}% - sustraendo U.T. 43,00 \u{d7} 3\u{a0}% \u{d7} 83,3334 = Bs 107,50\\))",
            ),
            (
                Language::En,
                "(Ret. ISLR \\(3% - subtrahend T.U. 43.00 \u{d7} 3% \u{d7} 83.3334 = Bs 107.50\\))",
            ),
        ] {
            let mut document = sample(2, locale);
            document.view.invoice.withholdings = vec![
                InvoiceWithholding::new(None, "Ret. ISLR", 3.0, WithholdingBase::Subtotal)
                    .with_tax_unit(43.0, 83.3334, crate::domain::money::AmountsVersion::V1),
            ];
            let content = text(&render(&document));
            assert!(content.contains(expected), "{locale:?}");
        }
    }

    #[test]
    fn subtrahend_rows_name_the_bolivar_amount_in_both_locales() {
        let es = text(&render(&with_subtrahend(sample(2, Language::Es))));
        for expected in [
            "(Ret. ISLR \\(3\u{a0}% - sustraendo Bs 400,00\\))",
            "(Ret. IVA \\(75\u{a0}% de impuestos - sustraendo Bs 100,00\\))",
            "(-Bs 0,00)",
        ] {
            assert!(es.contains(expected), "missing {expected}");
        }
        assert!(!es.contains("~"));
        let en = text(&render(&with_subtrahend(sample(2, Language::En))));
        for expected in [
            "(Ret. ISLR \\(3% - subtrahend Bs 400.00\\))",
            "(Ret. IVA \\(75% of taxes - subtrahend Bs 100.00\\))",
        ] {
            assert!(en.contains(expected), "missing {expected}");
        }
    }

    #[test]
    fn subtrahend_rows_show_the_converted_amount_when_the_invoice_is_not_in_ves() {
        let mut document = with_subtrahend(sample(2, Language::Es));
        let invoice = &mut document.view.invoice;
        invoice.currency_code = "USD".into();
        invoice.currency_symbol = "$".into();
        invoice.rate_currency_code = "VES".into();
        invoice.rate_currency_symbol = "Bs".into();
        invoice.exchange_rate = 0.025;
        invoice.items = vec![InvoiceItem::new("x", 1.0, 1000.0)];
        invoice.taxes = vec![];
        invoice.withholdings.truncate(1);
        let content = text(&render(&document));
        assert!(
            content.contains("(Ret. ISLR \\(3\u{a0}% - sustraendo Bs 400,00 ~ $10,00\\))"),
            "{content}"
        );
        assert!(content.contains("(-$20,00)"));
    }

    #[test]
    fn subtrahend_in_the_invoice_currency_is_shown_with_its_own_symbol_and_no_conversion() {
        for (locale, word, expected) in [
            (
                Language::Es,
                "sustraendo",
                "(Ret. ISLR \\(3\u{a0}% - sustraendo $10,00\\))",
            ),
            (
                Language::En,
                "subtrahend",
                "(Ret. ISLR \\(3% - subtrahend $10.00\\))",
            ),
        ] {
            let mut document = sample(2, locale);
            let invoice = &mut document.view.invoice;
            invoice.currency_code = "USD".into();
            invoice.currency_symbol = "$".into();
            invoice.rate_currency_code = "VES".into();
            invoice.rate_currency_symbol = "Bs".into();
            invoice.exchange_rate = 0.025;
            invoice.items = vec![InvoiceItem::new("x", 1.0, 1000.0)];
            invoice.taxes = vec![];
            invoice.withholdings = vec![
                InvoiceWithholding::new(None, "ISLR", 3.0, WithholdingBase::Subtotal)
                    .with_subtrahend(Some(10.0), "USD", "$"),
            ];
            let content = text(&render(&document));
            assert!(content.contains(expected), "{word}: {content}");
            assert!(!content.contains("~"));
            assert!(content.contains(if locale == Language::Es {
                "(-$20,00)"
            } else {
                "(-$20.00)"
            }));
        }
    }

    #[test]
    fn subtrahend_in_the_rate_currency_shows_both_amounts_in_both_locales() {
        for (locale, expected) in [
            (
                Language::Es,
                "(Ret. ISLR \\(3\u{a0}% - sustraendo $10,00 ~ Bs 400,00\\))",
            ),
            (
                Language::En,
                "(Ret. ISLR \\(3% - subtrahend $10.00 ~ Bs 400.00\\))",
            ),
        ] {
            let mut document = sample(2, locale);
            let invoice = &mut document.view.invoice;
            invoice.withholdings = vec![
                InvoiceWithholding::new(None, "ISLR", 3.0, WithholdingBase::Subtotal)
                    .with_subtrahend(Some(10.0), "USD", "$"),
            ];
            invoice.rate_currency_code = "USD".into();
            invoice.rate_currency_symbol = "$".into();
            invoice.exchange_rate = 40.0;
            invoice.items = vec![InvoiceItem::new("x", 1.0, 100000.0)];
            invoice.taxes = vec![];
            let content = text(&render(&document));
            assert!(content.contains(expected), "{content}");
        }
    }

    #[test]
    fn withholding_rows_get_the_ret_prefix_once() {
        let mut document = sample(2, Language::Es);
        document.view.invoice.withholdings = vec![
            InvoiceWithholding::new(None, "ISLR", 2.0, WithholdingBase::Subtotal),
            InvoiceWithholding::new(None, "ret. iva", 75.0, WithholdingBase::Taxes),
            InvoiceWithholding::new(None, " Ret. Municipal", 1.0, WithholdingBase::Subtotal),
        ];
        let content = text(&render(&document));
        for expected in [
            "(Ret. ISLR \\(2\u{a0}%\\))",
            "(ret. iva \\(75\u{a0}% de impuestos\\))",
            "(Ret. Municipal \\(1\u{a0}%\\))",
        ] {
            assert!(content.contains(expected), "missing {expected}");
        }
        assert!(!content.contains("Ret. Ret."));
        let english = text(&render(&{
            let mut document = sample(2, Language::En);
            document.view.invoice.withholdings = vec![InvoiceWithholding::new(
                None,
                "ISLR",
                2.0,
                WithholdingBase::Subtotal,
            )];
            document
        }));
        assert!(english.contains("(Ret. ISLR \\(2%\\))"));
    }

    #[test]
    fn invoices_without_withholdings_keep_the_band_on_the_total() {
        for locale in [Language::Es, Language::En] {
            let content = text(&render(&sample(2, locale)));
            assert!(content.contains("(TOTAL VES)"));
            assert!(!content.contains("NETO"));
            assert!(!content.contains("NET DUE"));
            assert!(!content.contains("(Total)"));
        }
    }

    #[test]
    fn the_totals_block_reserves_room_for_the_withholding_rows() {
        let pages =
            |document: &InvoiceDocument| text(&render(document)).matches("/Type /Page ").count();
        let overflow = (1..40).find(|count| {
            let mut plain = sample(*count, Language::Es);
            let mut with = withheld(Language::Es);
            with.view.invoice.items = plain.view.invoice.items.clone();
            plain.view.invoice.withholdings = vec![];
            pages(&plain) == 1 && pages(&with) == 2
        });
        assert!(overflow.is_some());
        let mut with = withheld(Language::Es);
        with.view.invoice.items = sample(overflow.unwrap(), Language::Es).view.invoice.items;
        let content = text(&render(&with));
        let rows = content.rfind("(-Bs ").unwrap();
        let band = content.find("(NETO A PAGAR VES)").unwrap();
        assert!(rows < band);
    }

    #[test]
    fn long_invoices_continue_on_new_pages_with_footers() {
        let pdf = render(&sample(40, Language::En));
        let content = text(&pdf);
        let pages = content.matches("/Type /Page ").count();
        assert!(pages >= 3, "{pages} pages");
        assert!(content.contains(&format!("(Page {pages} of {pages})")));
        let headers = content.matches("(DESCRIPTION)").count();
        assert!(
            headers == pages || headers == pages - 1,
            "{headers} table headers"
        );
        assert!(content.contains("(Exchange rate: 1 USD = 36.50 VES)"));
        assert!(content.contains("(Collection note)"));
        assert!(!content.contains("(INVOICE)"));
    }

    /// Baselines (PDF y) of every drawn string, in drawing order.
    fn baselines(content: &str) -> Vec<f32> {
        content
            .split(" Td (")
            .filter_map(|chunk| chunk.split_whitespace().last()?.parse::<f32>().ok())
            .collect()
    }

    #[test]
    fn an_item_taller_than_a_page_continues_on_the_next_pages() {
        let mut document = sample(1, Language::Es);
        document.view.invoice.items[0].description = "palabra ".repeat(1000);
        let content = text(&render(&document));
        let footer_baseline = PAGE_HEIGHT - FOOTER_TEXT - SMALL_SIZE * BASELINE_RATIO;
        let lowest_body_baseline = PAGE_HEIGHT - CONTENT_BOTTOM;
        for y in baselines(&content) {
            let is_footer = (y - footer_baseline).abs() < 0.01;
            assert!(
                is_footer || y >= lowest_body_baseline,
                "text drawn at y={y}"
            );
        }
        assert_eq!(
            content.matches("palabra").count(),
            1000,
            "description words lost"
        );
        let pages = content.matches("/Type /Page ").count();
        assert!(pages >= 2, "{pages} pages");
        let headers = content.matches("(DESCRIPCIÓN)").count();
        assert!(
            headers >= pages - 1,
            "{headers} table headers on {pages} pages"
        );
    }

    #[test]
    fn wrapping_keeps_lines_within_the_width_and_cuts_long_words() {
        let lines = wrap(
            "uno dos tres\n\nsupercalifragilistico",
            Font::Regular,
            10.0,
            40.0,
        );
        assert!(
            lines
                .iter()
                .all(|line| Font::Regular.width(line, 10.0) <= 40.0)
        );
        assert_eq!(
            lines.concat().replace(' ', ""),
            "unodostressupercalifragilistico"
        );
        assert!(lines.contains(&String::new()));
        assert_eq!(
            fit("Descripción larga", Font::Bold, 10.0, 40.0)
                .chars()
                .last(),
            Some('…')
        );
    }

    #[test]
    fn invoices_without_number_get_a_clean_footer() {
        let mut document = sample(1, Language::Es);
        document.view.invoice.invoice_number = "  ".into();
        let content = text(&render(&document));
        assert!(content.contains("(Generado con Facturador)"));
        assert!(content.contains("(Sin número)"));
        assert!(!content.contains("pago  ·"));
    }

    #[test]
    fn file_name_is_localized_and_safe() {
        let mut document = sample(1, Language::Es);
        assert_eq!(file_name(&document), "nota-de-cobro-000123.pdf");
        document.settings.locale = Language::En;
        document.view.invoice.invoice_number = "A/1 2".into();
        assert_eq!(file_name(&document), "collection-note-A_1_2.pdf");
    }

    fn received(locale: Language) -> InvoiceDocument {
        let mut document = sample(1, locale);
        document.view.invoice.direction = InvoiceDirection::Received;
        document.view.invoice.invoice_number = "F-77".into();
        document
    }

    fn with_reference(mut document: InvoiceDocument) -> InvoiceDocument {
        document.view.invoice.supplier_reference = Some("F-7781".into());
        document
    }

    #[test]
    fn received_invoices_are_titled_and_labelled_as_paid_to_a_supplier() {
        let es = text(&render(&with_reference(received(Language::Es))));
        for expected in [
            "(Nota de pago)",
            "(PAGADO A)",
            "(Acme, C.A.)",
            "(Mi Empresa, C.A.)",
            "(N.º F-77)",
            "(REF. PROVEEDOR F-7781)",
            "(Nota de pago F-77 · Ref. proveedor F-7781 · Generado con Facturador)",
        ] {
            assert!(es.contains(expected), "missing {expected}");
        }
        for unexpected in [
            "(Nota de cobro)",
            "(FACTURAR A)",
            "(FACTURADO A)",
            "(PROVEEDOR)",
            "(COBRADO A)",
        ] {
            assert!(!es.contains(unexpected), "unexpected {unexpected}");
        }
        let en = text(&render(&with_reference(received(Language::En))));
        for expected in [
            "(Payment note)",
            "(PAID TO)",
            "(SUPPLIER REF. F-7781)",
            "(Payment note F-77 · Supplier ref. F-7781 · Generated with Facturador)",
        ] {
            assert!(en.contains(expected), "missing {expected}");
        }
        for unexpected in [
            "(Collection note)",
            "(BILL TO)",
            "(BILLED TO)",
            "(SUPPLIER)",
        ] {
            assert!(!en.contains(unexpected), "unexpected {unexpected}");
        }
    }

    #[test]
    fn received_invoices_without_a_reference_keep_the_plain_footer() {
        let es = text(&render(&received(Language::Es)));
        assert!(es.contains("(Nota de pago F-77 · Generado con Facturador)"));
        assert!(!es.contains("REF. PROVEEDOR"));
    }

    fn first_at(content: &str, needle: &str) -> usize {
        content
            .find(needle)
            .unwrap_or_else(|| panic!("missing {needle}"))
    }

    #[test]
    fn received_invoices_put_the_account_in_the_header_and_the_supplier_under_paid_to() {
        for (locale, paid_to) in [(Language::Es, "(PAGADO A)"), (Language::En, "(PAID TO)")] {
            let content = text(&render(&received(locale)));
            let account_name = first_at(&content, "(Mi Empresa, C.A.)");
            let paid_label = first_at(&content, paid_to);
            let supplier_name = first_at(&content, "(Acme, C.A.)");
            assert!(account_name < paid_label && paid_label < supplier_name);
            assert!(content.contains("(RIF J-12345678-9)"));
            assert!(content.contains("(J-98765432-1)"));
        }
    }

    #[test]
    fn the_reference_line_sits_right_below_the_number() {
        let content = text(&render(&with_reference(received(Language::Es))));
        let number = first_at(&content, "(N.º F-77)");
        let reference = first_at(&content, "(REF. PROVEEDOR F-7781)");
        let date = first_at(&content, "(Fecha de emisión)");
        assert!(number < reference && reference < date);
    }

    #[test]
    fn non_fiscal_mark_sits_below_the_number() {
        let mut document = sample(1, Language::Es);
        document.view.invoice.fiscal = false;
        document.view.invoice.invoice_number = "NF-000001".into();
        let content = text(&render(&document));
        assert!(first_at(&content, "(N.º NF-000001)") < first_at(&content, "(NO FISCAL)"));
    }

    #[test]
    fn counterparty_labels_follow_the_direction_and_language() {
        for (locale, issued, received_label) in [
            (Language::Es, "(COBRADO A)", "(PAGADO A)"),
            (Language::En, "(COLLECTED FROM)", "(PAID TO)"),
        ] {
            let content = text(&render(&sample(1, locale)));
            assert!(content.contains(issued));
            assert!(!content.contains(received_label));
            let content = text(&render(&received(locale)));
            assert!(content.contains(received_label));
            assert!(!content.contains(issued));
        }
    }

    fn with_status(mut document: InvoiceDocument, status: InvoiceStatus) -> InvoiceDocument {
        document.view.invoice.status = status;
        document
    }

    fn paid_with_payment(
        mut document: InvoiceDocument,
        reference: Option<&str>,
    ) -> InvoiceDocument {
        document.view.invoice.status = InvoiceStatus::Paid;
        document.view.payment = Some(crate::domain::invoice::InvoicePayment {
            date: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
            reference: reference.map(str::to_string),
        });
        document
    }

    #[test]
    fn the_paid_stamp_names_the_direction_and_only_shows_when_paid() {
        for (document, word) in [
            (sample(1, Language::Es), "(COBRADA)"),
            (sample(1, Language::En), "(COLLECTED)"),
            (received(Language::Es), "(PAGADA)"),
            (received(Language::En), "(PAID)"),
        ] {
            let pending = text(&render(&document));
            assert!(!pending.contains(word), "pending shows {word}");
            assert!(!pending.contains("(ANULADA)") && !pending.contains("(VOID)"));
            let paid = text(&render(&with_status(document.clone(), InvoiceStatus::Paid)));
            assert!(paid.contains(word), "paid misses {word}");
            assert!(!paid.contains("(ANULADA)") && !paid.contains("(VOID)"));
            let voided = text(&render(&with_status(document, InvoiceStatus::Voided)));
            assert!(!voided.contains(word), "voided shows {word}");
        }
    }

    #[test]
    fn the_paid_stamp_adds_the_bank_movement_when_linked() {
        let es = text(&render(&paid_with_payment(
            sample(1, Language::Es),
            Some("001234567890"),
        )));
        assert!(es.contains("(20/11/2026 · Ref. 001234567890)"));
        let en = text(&render(&paid_with_payment(
            received(Language::En),
            Some("001234567890"),
        )));
        assert!(en.contains("(11/20/2026 · Ref. 001234567890)"));
        let no_reference = text(&render(&paid_with_payment(sample(1, Language::Es), None)));
        assert!(no_reference.contains("(20/11/2026)") && !no_reference.contains("Ref. 0"));
        let unlinked = text(&render(&with_status(
            sample(1, Language::Es),
            InvoiceStatus::Paid,
        )));
        assert!(unlinked.contains("(COBRADA)") && !unlinked.contains("(20/11/2026 ·"));
    }

    /// Baseline of the first text drawn with `needle`, in PDF coordinates.
    fn baseline_of(content: &str, needle: &str) -> f32 {
        let at = first_at(content, needle);
        let before = &content[..at];
        let td = before.rfind(" Td").expect("text position");
        let mut numbers = before[..td].split_whitespace().rev();
        numbers.next().unwrap().parse().unwrap()
    }

    /// Center of the stamp rotation: the translation of the `cm` that
    /// precedes the stamp word.
    fn stamp_center(content: &str, word: &str) -> (f32, f32) {
        let at = first_at(content, &format!("({word})"));
        let cm = content[..at].rfind(" cm").expect("stamp rotation");
        let line_start = content[..cm].rfind('\n').map_or(0, |i| i + 1);
        let tokens: Vec<f32> = content[line_start..cm]
            .split_whitespace()
            .skip(1)
            .map(|token| token.parse().unwrap())
            .collect();
        let (sin, cos) = STAMP_ANGLE_DEGREES.to_radians().sin_cos();
        assert!((tokens[0] - cos).abs() < 1e-3 && (tokens[1] - sin).abs() < 1e-3);
        assert!((tokens[2] + sin).abs() < 1e-3 && (tokens[3] - cos).abs() < 1e-3);
        (tokens[4], tokens[5])
    }

    #[test]
    fn the_paid_stamp_is_tilted_and_restored_around_its_own_box() {
        let document = paid_with_payment(sample(1, Language::Es), Some("001234567890"));
        let content = text(&render(&document));
        let word = first_at(&content, "(COBRADA)");
        let rotation = content[..word].rfind(" cm").expect("stamp rotation");
        let after = &content[word..];
        assert!(after.contains("\nQ\n"), "stamp is not restored");
        assert!(
            content[rotation..word].contains("re"),
            "box inside rotation"
        );
        stamp_center(&content, "COBRADA");
        assert!(content.contains("(20/11/2026 · Ref. 001234567890)"));
    }

    #[test]
    fn the_paid_stamp_sits_left_of_the_totals_without_touching_them() {
        let document = with_status(sample(1, Language::Es), InvoiceStatus::Paid);
        let content = text(&render(&document));
        let (center_x, center_y) = stamp_center(&content, "COBRADA");
        let totals_x = x_of(&content, "Subtotal");
        let stamp = PaidStamp {
            word: "COBRADA",
            detail: None,
        };
        let sbox = stamp.fit_into(totals_x - MARGIN - STAMP_GAP);
        let (rotated_width, rotated_height) = sbox.rotated_bounds();
        assert!(
            center_x + rotated_width / 2.0 < totals_x,
            "stamp right {} totals {totals_x}",
            center_x + rotated_width / 2.0
        );
        assert!(center_x - rotated_width / 2.0 >= MARGIN);
        let subtotal_y = baseline_of(&content, "(Subtotal)");
        let total_y = baseline_of(&content, "(TOTAL VES)");
        assert!(center_y - rotated_height / 2.0 >= total_y - 40.0);
        assert!(center_y + rotated_height / 2.0 <= subtotal_y + BODY_SIZE + 8.0);
    }

    #[test]
    fn the_tilted_stamp_bounds_grow_with_the_box_and_fit_the_span() {
        let stamp = PaidStamp {
            word: "COBRADA",
            detail: Some("20/11/2026 · Ref. 001234567890".into()),
        };
        let sbox = stamp.fit_into(180.0);
        let (rotated_width, rotated_height) = sbox.rotated_bounds();
        assert!(rotated_width > sbox.width && rotated_height > sbox.height);
        assert!(rotated_width <= 180.0 + 0.01);
    }

    #[test]
    fn the_voided_watermark_is_drawn_first_on_every_page_and_rotated() {
        for (document, word) in [
            (sample(60, Language::Es), "(ANULADA)"),
            (sample(60, Language::En), "(VOID)"),
            (received(Language::Es), "(ANULADA)"),
        ] {
            let pending = text(&render(&document));
            assert!(!pending.contains(word));
            let content = text(&render(&with_status(document, InvoiceStatus::Voided)));
            let pages = content.matches("/Type /Page ").count();
            assert_eq!(
                content.matches(word).count(),
                pages.max(1),
                "{word} per page"
            );
            let first_text = &content[first_at(&content, "BT")..];
            let first_text = first_text.split(" Tj").next().unwrap();
            assert!(first_text.ends_with(word), "first text is {first_text}");
            assert!(content.contains(" cm"), "watermark is rotated");
        }
    }

    #[test]
    fn pending_notes_carry_no_status_mark() {
        let content = text(&render(&sample(1, Language::Es)));
        for unexpected in ["COBRADA", "ANULADA", " cm"] {
            assert!(!content.contains(unexpected), "unexpected {unexpected}");
        }
    }

    #[test]
    fn issued_fiscal_pending_notes_render_as_before_but_for_the_label() {
        let content = text(&render(&sample(1, Language::Es)));
        for expected in [
            "(Nota de cobro)",
            "(COBRADO A)",
            "(N.º 000123)",
            "(Nota de cobro 000123 · Generado con Facturador)",
        ] {
            assert!(content.contains(expected), "missing {expected}");
        }
        assert!(!content.contains("NO FISCAL") && !content.contains("REF. PROVEEDOR"));
    }

    #[test]
    fn received_invoices_without_a_known_supplier_name_it_by_id() {
        let mut document = received(Language::Es);
        document.client = None;
        document.view.client_name = String::new();
        assert!(text(&render(&document)).contains("(Proveedor #4)"));
        document.settings.locale = Language::En;
        assert!(text(&render(&document)).contains("(Supplier #4)"));
    }

    #[test]
    fn issued_invoices_keep_their_labels() {
        let content = text(&render(&sample(1, Language::Es)));
        assert!(content.contains("(Nota de cobro)") && content.contains("(COBRADO A)"));
        assert!(!content.contains("PROVEEDOR") && !content.contains("Nota de pago"));
    }

    #[test]
    fn received_file_names_are_localized_and_safe() {
        let mut document = received(Language::Es);
        assert_eq!(file_name(&document), "nota-de-pago-F-77.pdf");
        document.settings.locale = Language::En;
        document.view.invoice.invoice_number = "A/1 2".into();
        assert_eq!(file_name(&document), "payment-note-A_1_2.pdf");
    }

    #[test]
    fn the_totals_follow_the_rounding_version_of_the_invoice() {
        use crate::domain::money::AmountsVersion;

        // `2.90` at 5 %: a half cent in the tax.
        let mut half_cent = sample(1, Language::En);
        let invoice = &mut half_cent.view.invoice;
        invoice.currency_code = "USD".into();
        invoice.currency_symbol = "$".into();
        invoice.rate_currency_code = "USD".into();
        invoice.exchange_rate = 1.0;
        invoice.items = vec![InvoiceItem::new("Service", 1.0, 2.90)];
        invoice.taxes = vec![InvoiceTax::new(Some(1), "VAT", 5.0)];
        invoice.amounts_version = AmountsVersion::V1;
        let old = text(&render(&half_cent));
        for expected in ["($0.14)", "($3.04)"] {
            assert!(old.contains(expected), "version 1 lacks {expected}");
        }
        assert!(!old.contains("($3.05)"));
        half_cent.view.invoice.amounts_version = AmountsVersion::V2;
        let new = text(&render(&half_cent));
        for expected in ["($0.15)", "($3.05)"] {
            assert!(new.contains(expected), "version 2 lacks {expected}");
        }
        assert!(!new.contains("($3.04)"));
    }
}
