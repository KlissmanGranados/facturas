use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, RichText, Shape, Stroke,
    Ui, Vec2, epaint::TextShape,
};

use crate::domain::format;
use crate::domain::{
    AppSettings, Client, Invoice, InvoiceDirection, InvoicePayment, InvoiceStatus,
};
use crate::i18n::{keys, t, t_with};
use crate::ui::theme::{Palette, SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::{labels, widgets};

const SHEET_MAX_WIDTH: f32 = 700.0;
const SHEET_MARGIN: i8 = 36;
const LOCATION_SEPARATOR: &str = ", ";

const QTY_WIDTH: f32 = 56.0;
const PRICE_WIDTH: f32 = 104.0;
const AMOUNT_WIDTH: f32 = 112.0;
const TOTALS_WIDTH: f32 = 320.0;

const STAMP_GREEN: Color32 = Color32::from_rgb(22, 128, 60);
const VOID_RED: Color32 = Color32::from_rgb(185, 28, 28);
const WATERMARK_ALPHA: u8 = 46;
const WATERMARK_ANGLE: f32 = -0.52;
/// Tilt of the paid stamp: counter-clockwise on screen (the previews' -10deg).
const STAMP_ANGLE_DEGREES: f32 = 10.0;
/// Glyph width of the bold watermark word relative to its font size, used to
/// fit it inside the sheet.
const WATERMARK_EM_PER_CHAR: f32 = 0.78;
const PAYMENT_SEPARATOR: &str = " · ";

pub(crate) fn invoice_sheet(
    ui: &mut Ui,
    p: &Palette,
    invoice: &Invoice,
    client: Option<&Client>,
    settings: &AppSettings,
) {
    let width = ui.available_width().min(SHEET_MAX_WIDTH);
    let pad = ((ui.available_width() - width) / 2.0).max(0.0);
    ui.horizontal_top(|ui| {
        ui.add_space(pad);
        Frame::new()
            .fill(p.paper)
            .stroke(Stroke::new(1.0_f32, p.paper_border))
            .corner_radius(CornerRadius::same(4))
            .shadow(p.soft_shadow())
            .inner_margin(Margin::same(SHEET_MARGIN))
            .show(ui, |ui| {
                let inner = width - 2.0 * SHEET_MARGIN as f32 - 2.0;
                ui.set_width(inner);
                let visuals = ui.visuals_mut();
                visuals.override_text_color = Some(p.paper_text);
                for state in [
                    &mut visuals.widgets.noninteractive,
                    &mut visuals.widgets.inactive,
                    &mut visuals.widgets.hovered,
                    &mut visuals.widgets.active,
                ] {
                    state.fg_stroke.color = p.paper_text;
                }
                ui.vertical(|ui| sheet_contents(ui, p, invoice, client, settings, inner));
            });
    });
}

fn sheet_contents(
    ui: &mut Ui,
    p: &Palette,
    invoice: &Invoice,
    client: Option<&Client>,
    settings: &AppSettings,
    width: f32,
) {
    let parties = sheet_parties(invoice.direction, client, settings);
    // Reserved first so the watermark paints under the content.
    let watermark_slot = ui.painter().add(Shape::Noop);
    ui.columns(2, |columns| {
        columns[0].with_layout(Layout::top_down(Align::Min), |ui| {
            party_block(ui, p, &parties.header);
        });
        columns[1].with_layout(Layout::top_down(Align::Max), |ui| {
            ui.label(
                RichText::new(t(parties.title))
                    .size(24.0)
                    .strong()
                    .color(p.paper_accent),
            );
            let number = if invoice.invoice_number.trim().is_empty() {
                RichText::new(t(keys::SHEET_NO_NUMBER))
                    .color(p.paper_muted)
                    .italics()
            } else {
                RichText::new(t_with(
                    keys::SHEET_NUMBER,
                    &[(keys::P_NUMBER, invoice.invoice_number.trim())],
                ))
                .strong()
            };
            ui.label(number);
            for note in number_notes(invoice) {
                ui.label(RichText::new(note).size(11.0).strong().color(p.paper_muted));
            }
        });
    });
    ui.add_space(SPACE_LG);

    ui.columns(2, |columns| {
        let (left, right) = columns.split_at_mut(1);
        left[0].with_layout(Layout::top_down(Align::Min), |ui| {
            caption(ui, p, &t(parties.bill_to_caption).to_uppercase());
            party_block(ui, p, &parties.bill_to);
        });
        right[0].with_layout(Layout::top_down(Align::Min), |ui| details(ui, p, invoice));
    });
    ui.add_space(SPACE_LG);

    items_table(ui, p, invoice, width);
    ui.add_space(SPACE_MD);
    totals(ui, p, invoice, width);

    if !invoice.notes.trim().is_empty() {
        ui.add_space(SPACE_LG);
        caption(ui, p, &t(keys::SHEET_NOTES).to_uppercase());
        ui.add(egui::Label::new(RichText::new(invoice.notes.trim()).color(p.paper_muted)).wrap());
    }

    if let Some(StatusMark::Watermark { word }) = status_mark(invoice) {
        let rect = ui.min_rect();
        ui.painter()
            .set(watermark_slot, watermark_shape(ui, rect, &t(word)));
    }
}

/// How a note's status shows on the sheet: paid notes carry a stamp beside
/// the totals, voided ones a watermark under the content, pending ones nothing.
#[derive(Debug, PartialEq)]
enum StatusMark {
    Stamp {
        word: &'static str,
        detail: Option<String>,
    },
    Watermark {
        word: &'static str,
    },
}

fn status_mark(invoice: &Invoice) -> Option<StatusMark> {
    match invoice.status {
        InvoiceStatus::Pending => None,
        InvoiceStatus::Void => Some(StatusMark::Watermark {
            word: keys::SHEET_WATERMARK_VOID,
        }),
        InvoiceStatus::Paid => Some(StatusMark::Stamp {
            word: if invoice.direction.is_received() {
                keys::SHEET_STAMP_PAID
            } else {
                keys::SHEET_STAMP_COLLECTED
            },
            detail: invoice.payment.as_ref().map(payment_line),
        }),
    }
}

/// "{date} · Ref. {reference}", or only the date when the movement has no
/// reference.
fn payment_line(payment: &InvoicePayment) -> String {
    let date = format::display_date(&payment.date);
    match payment.reference.as_deref().map(str::trim) {
        Some(reference) if !reference.is_empty() => format!(
            "{date}{PAYMENT_SEPARATOR}{}",
            t_with(keys::SHEET_PAYMENT_REF, &[(keys::P_REFERENCE, reference)])
        ),
        _ => date,
    }
}

/// Lines under the number: NON-FISCAL for issued non-fiscal notes (payment
/// notes are always fiscal) and the supplier reference of payment notes.
fn number_notes(invoice: &Invoice) -> Vec<String> {
    let mut notes = Vec::new();
    if invoice.direction.has_fiscal_choice() && !invoice.fiscal {
        notes.push(t(keys::SHEET_NON_FISCAL_MARK));
    }
    let reference = invoice.supplier_reference.trim();
    if invoice.direction.has_supplier_reference() && !reference.is_empty() {
        notes.push(labels::supplier_reference_line(reference));
    }
    notes
}

fn watermark_shape(ui: &Ui, rect: egui::Rect, word: &str) -> Shape {
    let chars = word.chars().count().max(1) as f32;
    let size = (rect.width() * 0.9 / (chars * WATERMARK_EM_PER_CHAR))
        .min(rect.height() / 3.2)
        .clamp(24.0, 120.0);
    let color =
        Color32::from_rgba_unmultiplied(VOID_RED.r(), VOID_RED.g(), VOID_RED.b(), WATERMARK_ALPHA);
    let galley = ui
        .painter()
        .layout_no_wrap(word.to_string(), FontId::proportional(size), color);
    Shape::Text(
        TextShape::new(rect.center(), galley, color)
            .with_angle_and_anchor(WATERMARK_ANGLE, Align2::CENTER_CENTER),
    )
}

fn stamp_angle() -> f32 {
    -STAMP_ANGLE_DEGREES.to_radians()
}

/// Bounding box of a stamp box of `size` once tilted.
fn rotated_bounds(size: Vec2) -> Vec2 {
    let (sin, cos) = STAMP_ANGLE_DEGREES.to_radians().sin_cos();
    Vec2::new(size.x * cos + size.y * sin, size.x * sin + size.y * cos)
}

/// Widest stamp box whose tilted bounds fit `span`.
fn stamp_box_width(span: f32, height: f32) -> f32 {
    let (sin, cos) = STAMP_ANGLE_DEGREES.to_radians().sin_cos();
    ((span - height * sin) / cos).max(60.0)
}

/// Rotates `offset` around the origin by the stamp tilt.
fn tilt(offset: Vec2) -> Vec2 {
    let (sin, cos) = stamp_angle().sin_cos();
    Vec2::new(
        offset.x * cos - offset.y * sin,
        offset.x * sin + offset.y * cos,
    )
}

/// Corners (top-left, top-right, bottom-right, bottom-left) of a `size` box
/// centered on `center` after the tilt.
fn stamp_corners(center: egui::Pos2, size: Vec2) -> [egui::Pos2; 4] {
    let (hx, hy) = (size.x / 2.0, size.y / 2.0);
    [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)].map(|(x, y)| center + tilt(Vec2::new(x, y)))
}

fn stamp(ui: &mut Ui, word: &str, detail: Option<&str>, max_width: f32) {
    const PAD_X: f32 = 12.0;
    const PAD_Y: f32 = 8.0;
    const LINE_GAP: f32 = 2.0;
    let painter = ui.painter().clone();
    let word_galley =
        painter.layout_no_wrap(word.to_string(), FontId::proportional(22.0), STAMP_GREEN);
    let detail_height_hint = if detail.is_some() { 11.5 + 8.0 } else { 0.0 };
    let guess_height = 2.0 * PAD_Y + word_galley.size().y + detail_height_hint;
    let room = stamp_box_width((max_width - 4.0).max(0.0), guess_height);
    let inner = (room - 2.0 * PAD_X).max(40.0);
    let detail_galley = detail.map(|detail| {
        painter.layout(
            detail.to_string(),
            FontId::proportional(11.5),
            STAMP_GREEN,
            inner,
        )
    });
    let content_width = detail_galley
        .iter()
        .map(|galley| galley.size().x)
        .fold(word_galley.size().x, f32::max);
    let content_height = word_galley.size().y
        + detail_galley
            .as_ref()
            .map_or(0.0, |galley| LINE_GAP + galley.size().y);
    let size = Vec2::new(
        (content_width + 2.0 * PAD_X).min(room),
        content_height + 2.0 * PAD_Y,
    );
    let (rect, _) = ui.allocate_exact_size(rotated_bounds(size), egui::Sense::hover());
    let center = rect.center();
    let angle = stamp_angle();
    for (inset, width) in [(0.0, 2.0_f32), (3.0, 0.75)] {
        let corners = stamp_corners(center, size - Vec2::splat(2.0 * inset));
        painter.add(Shape::closed_line(
            corners.to_vec(),
            Stroke::new(width, STAMP_GREEN),
        ));
    }
    let mut line_top = -content_height / 2.0;
    let place = |galley: std::sync::Arc<egui::Galley>, line_top: f32| {
        let offset = Vec2::new(0.0, line_top + galley.size().y / 2.0);
        painter.add(Shape::Text(
            TextShape::new(center + tilt(offset), galley, STAMP_GREEN)
                .with_angle_and_anchor(angle, Align2::CENTER_CENTER),
        ));
    };
    let word_height = word_galley.size().y;
    place(word_galley, line_top);
    line_top += word_height + LINE_GAP;
    if let Some(galley) = detail_galley {
        place(galley, line_top);
    }
}

/// Who a block of the sheet shows: the account (from its settings) or the
/// invoice counterparty (a client row; `missing` is the placeholder text key
/// while none is picked).
#[derive(Debug, PartialEq)]
enum Party<'a> {
    Account(&'a AppSettings),
    Counterparty {
        client: Option<&'a Client>,
        missing: &'static str,
    },
}

/// What goes where on the sheet. Both directions share the layout: the
/// account heads the sheet and the counterparty sits under a caption that
/// says which way the money goes.
#[derive(Debug, PartialEq)]
struct SheetParties<'a> {
    title: &'static str,
    header: Party<'a>,
    bill_to: Party<'a>,
    bill_to_caption: &'static str,
}

fn sheet_parties<'a>(
    direction: InvoiceDirection,
    client: Option<&'a Client>,
    settings: &'a AppSettings,
) -> SheetParties<'a> {
    let (title, missing, bill_to_caption) = match direction {
        InvoiceDirection::Issued => (
            keys::SHEET_TITLE,
            keys::SHEET_SELECT_CLIENT,
            keys::SHEET_COLLECTED_FROM,
        ),
        InvoiceDirection::Received => (
            keys::SHEET_TITLE_RECEIVED,
            keys::SHEET_SELECT_SUPPLIER,
            keys::SHEET_PAID_TO,
        ),
    };
    SheetParties {
        title,
        header: Party::Account(settings),
        bill_to: Party::Counterparty { client, missing },
        bill_to_caption,
    }
}

fn party_block(ui: &mut Ui, p: &Palette, party: &Party) {
    match party {
        Party::Account(settings) => issuer_block(ui, p, settings),
        Party::Counterparty {
            client: Some(c), ..
        } => {
            ui.label(RichText::new(&c.name).strong());
            muted_line(ui, p, &format!("{} {}", c.document_type, c.document_number));
            let location = [c.address.trim(), c.city.trim()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(LOCATION_SEPARATOR);
            muted_line(ui, p, &location);
            muted_line(ui, p, &c.phone);
            muted_line(ui, p, &c.email);
        }
        Party::Counterparty {
            client: None,
            missing,
        } => {
            ui.label(RichText::new(t(missing)).italics().color(p.paper_muted));
        }
    }
}

fn details(ui: &mut Ui, p: &Palette, invoice: &Invoice) {
    caption(ui, p, &t(keys::SHEET_DETAILS).to_uppercase());
    detail_row(
        ui,
        p,
        &t(keys::SHEET_ISSUE_DATE),
        &format::display_date(&invoice.date),
    );
    detail_row(ui, p, &t(keys::SHEET_CURRENCY), &invoice.currency_code);
    if invoice.needs_exchange_rate() {
        detail_row(
            ui,
            p,
            &t(keys::SHEET_EXCHANGE_RATE),
            &format!(
                "1 {} = {} {}",
                invoice.rate_currency_code,
                format::rate(invoice.exchange_rate),
                invoice.currency_code
            ),
        );
        if let Some(source) = &invoice.exchange_rate_source {
            detail_row(
                ui,
                p,
                &t(keys::SHEET_RATE_SOURCE),
                &labels::rate_source_name(source),
            );
        }
    }
}

fn issuer_block(ui: &mut Ui, p: &Palette, settings: &AppSettings) {
    if settings.issuer_name.trim().is_empty() {
        ui.label(
            RichText::new(t(keys::SHEET_ISSUER_MISSING))
                .size(16.0)
                .strong()
                .color(p.paper_muted),
        );
        ui.label(
            RichText::new(t(keys::SHEET_ISSUER_HINT))
                .size(12.0)
                .italics()
                .color(p.paper_muted),
        );
        return;
    }
    ui.label(
        RichText::new(settings.issuer_name.trim())
            .size(16.0)
            .strong(),
    );
    for line in [
        &settings.issuer_document,
        &settings.issuer_address,
        &settings.issuer_phone,
        &settings.issuer_email,
    ] {
        muted_line(ui, p, line);
    }
}

fn caption(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).size(11.0).strong().color(p.paper_muted));
    ui.add_space(2.0);
}

fn muted_line(ui: &mut Ui, p: &Palette, text: &str) {
    let text = text.trim();
    if !text.is_empty() {
        ui.add(egui::Label::new(RichText::new(text).size(12.5).color(p.paper_muted)).wrap());
    }
}

fn detail_row(ui: &mut Ui, p: &Palette, label: &str, value: &str) {
    ui.horizontal(|ui| {
        widgets::left_cell(
            ui,
            110.0,
            18.0,
            RichText::new(label).size(12.5).color(p.paper_muted),
        );
        ui.label(RichText::new(value).size(12.5).strong());
    });
}

fn items_table(ui: &mut Ui, p: &Palette, invoice: &Invoice, width: f32) {
    let gap = ui.spacing().item_spacing.x;
    let description_width =
        (width - QTY_WIDTH - PRICE_WIDTH - AMOUNT_WIDTH - 3.0 * gap - 16.0).max(120.0);
    let money = |value: f64| format::money(value, &invoice.currency_symbol);

    Frame::new()
        .fill(p.paper_soft)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(width - 16.0);
            ui.horizontal(|ui| {
                let head =
                    |text: &str| RichText::new(text).size(11.0).strong().color(p.paper_muted);
                widgets::left_cell(
                    ui,
                    description_width,
                    16.0,
                    head(&t(keys::COL_DESCRIPTION).to_uppercase()),
                );
                widgets::right_cell(
                    ui,
                    QTY_WIDTH,
                    16.0,
                    head(&t(keys::COL_QUANTITY).to_uppercase()),
                );
                widgets::right_cell(
                    ui,
                    PRICE_WIDTH,
                    16.0,
                    head(&t(keys::COL_PRICE).to_uppercase()),
                );
                widgets::right_cell(
                    ui,
                    AMOUNT_WIDTH,
                    16.0,
                    head(&t(keys::COL_AMOUNT).to_uppercase()),
                );
            });
        });

    if invoice.items.is_empty() {
        ui.add_space(SPACE_MD);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(t(keys::SHEET_NO_ITEMS))
                    .italics()
                    .color(p.paper_muted),
            );
        });
        ui.add_space(SPACE_MD);
        rule(ui, p, width);
        return;
    }

    for item in &invoice.items {
        Frame::new()
            .inner_margin(Margin::symmetric(8, 8))
            .show(ui, |ui| {
                ui.set_width(width - 16.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(description_width, 18.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(description_width);
                            ui.add(egui::Label::new(&item.description).wrap());
                        },
                    );
                    let cell = |text: String| RichText::new(text);
                    widgets::right_cell(ui, QTY_WIDTH, 18.0, cell(format::amount(item.quantity)));
                    widgets::right_cell(ui, PRICE_WIDTH, 18.0, cell(money(item.unit_price)));
                    widgets::right_cell(ui, AMOUNT_WIDTH, 18.0, cell(money(item.subtotal())));
                });
            });
        rule(ui, p, width);
    }
}

fn totals(ui: &mut Ui, p: &Palette, invoice: &Invoice, width: f32) {
    let money = |value: f64| format::money(value, &invoice.currency_symbol);
    let subtotal = invoice.subtotal();
    let taxes_total = invoice.taxes_total();
    let has_withholdings = !invoice.withholdings.is_empty();
    let block = TOTALS_WIDTH.min(width);
    let left = width - block;
    ui.horizontal_top(|ui| {
        // The stamp lives in the free space left of the totals, in the flow,
        // so it never covers other content.
        ui.allocate_ui_with_layout(
            Vec2::new(left.max(0.0), 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                if let Some(StatusMark::Stamp { word, detail }) = status_mark(invoice) {
                    stamp(ui, &t(word), detail.as_deref(), left);
                }
            },
        );
        ui.vertical(|ui| {
            ui.set_width(block);
            total_row(
                ui,
                p,
                &t(keys::TOTALS_SUBTOTAL),
                RichText::new(money(subtotal)),
                block,
            );
            for tax in &invoice.taxes {
                let label = format!("{} ({})", tax.name, format::percent(tax.rate));
                total_row(
                    ui,
                    p,
                    &label,
                    RichText::new(money(tax.amount(subtotal))),
                    block,
                );
            }
            ui.add_space(SPACE_SM);
            rule(ui, p, block);
            ui.add_space(SPACE_SM);
            let highlight = |ui: &mut Ui, label: String, value: f64| {
                ui.horizontal(|ui| {
                    widgets::left_cell(
                        ui,
                        block - AMOUNT_WIDTH * 1.4 - 8.0,
                        24.0,
                        RichText::new(label).size(15.0).strong(),
                    );
                    widgets::right_cell(
                        ui,
                        AMOUNT_WIDTH * 1.4,
                        24.0,
                        RichText::new(money(value))
                            .size(18.0)
                            .strong()
                            .color(p.paper_accent),
                    );
                });
            };
            let total_text = t_with(
                keys::TOTALS_TOTAL,
                &[(keys::P_CODE, &invoice.currency_code)],
            );
            if has_withholdings {
                total_row(
                    ui,
                    p,
                    &total_text,
                    RichText::new(money(invoice.total())).strong(),
                    block,
                );
                let ctx = invoice.rate_context();
                for w in &invoice.withholdings {
                    total_row(
                        ui,
                        p,
                        &labels::withholding_label(
                            w,
                            &invoice.taxes,
                            &ctx,
                            &invoice.currency_symbol,
                        ),
                        RichText::new(money(-w.amount(
                            subtotal,
                            taxes_total,
                            &invoice.taxes,
                            &ctx,
                        ))),
                        block,
                    );
                    if let Some(formula) = labels::subtrahend_formula(w) {
                        ui.label(RichText::new(formula).size(11.5).color(p.paper_muted));
                    }
                }
                ui.add_space(SPACE_SM);
                rule(ui, p, block);
                ui.add_space(SPACE_SM);
                highlight(ui, t(keys::TOTALS_AMOUNT_DUE), invoice.amount_due());
            } else {
                highlight(ui, total_text, invoice.total());
            }
            if invoice.needs_exchange_rate() && invoice.exchange_rate > 0.0 {
                total_row(
                    ui,
                    p,
                    &t_with(
                        keys::SHEET_EQUIVALENT_IN,
                        &[(keys::P_CODE, &invoice.rate_currency_code)],
                    ),
                    RichText::new(format::money(
                        invoice.amount_due_in_rate_currency(),
                        &invoice.rate_currency_symbol,
                    ))
                    .color(p.paper_muted),
                    block,
                );
            }
        });
    });
}

fn total_row(ui: &mut Ui, p: &Palette, label: &str, value: RichText, block: f32) {
    ui.horizontal(|ui| {
        widgets::left_cell(
            ui,
            block - AMOUNT_WIDTH * 1.4 - 8.0,
            18.0,
            RichText::new(label).color(p.paper_muted),
        );
        widgets::right_cell(ui, AMOUNT_WIDTH * 1.4, 18.0, value);
    });
}

fn rule(ui: &mut Ui, p: &Palette, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, p.paper_border);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tilted_stamp_bounds_wrap_the_rotated_box() {
        let (sin, cos) = STAMP_ANGLE_DEGREES.to_radians().sin_cos();
        let bounds = rotated_bounds(Vec2::new(200.0, 50.0));
        assert!((bounds.x - (200.0 * cos + 50.0 * sin)).abs() < 1e-3);
        assert!((bounds.y - (200.0 * sin + 50.0 * cos)).abs() < 1e-3);
        assert!(bounds.x > 200.0 && bounds.y > 50.0);
    }

    #[test]
    fn the_stamp_box_is_narrowed_so_its_tilted_bounds_fit_the_span() {
        let height = 50.0;
        let width = stamp_box_width(180.0, height);
        assert!(rotated_bounds(Vec2::new(width, height)).x <= 180.0 + 1e-3);
    }

    #[test]
    fn the_stamp_corners_follow_the_counter_clockwise_tilt() {
        let corners = stamp_corners(egui::pos2(0.0, 0.0), Vec2::new(100.0, 20.0));
        // Counter-clockwise on screen: the right end rises (smaller y).
        assert!(corners[1].y < corners[0].y);
        assert!(corners[2].y < corners[3].y);
    }

    fn settings() -> AppSettings {
        AppSettings {
            issuer_name: "Mi Empresa".into(),
            ..AppSettings::default()
        }
    }

    fn note(direction: InvoiceDirection, status: InvoiceStatus) -> Invoice {
        Invoice {
            direction,
            status,
            ..Invoice::new()
        }
    }

    #[test]
    fn both_directions_head_the_sheet_with_the_account_and_label_the_counterparty() {
        let (account, client) = (settings(), Client::new());
        let issued = sheet_parties(InvoiceDirection::Issued, Some(&client), &account);
        assert_eq!(issued.title, keys::SHEET_TITLE);
        assert_eq!(issued.header, Party::Account(&account));
        assert_eq!(
            issued.bill_to,
            Party::Counterparty {
                client: Some(&client),
                missing: keys::SHEET_SELECT_CLIENT
            }
        );
        assert_eq!(issued.bill_to_caption, keys::SHEET_COLLECTED_FROM);
        let received = sheet_parties(InvoiceDirection::Received, Some(&client), &account);
        assert_eq!(received.title, keys::SHEET_TITLE_RECEIVED);
        assert_eq!(received.header, Party::Account(&account));
        assert_eq!(
            received.bill_to,
            Party::Counterparty {
                client: Some(&client),
                missing: keys::SHEET_SELECT_SUPPLIER
            }
        );
        assert_eq!(received.bill_to_caption, keys::SHEET_PAID_TO);
    }

    #[test]
    fn counterparty_captions_read_in_both_languages() {
        crate::i18n::set_locale(crate::domain::Locale::Es);
        assert_eq!(t(keys::SHEET_COLLECTED_FROM), "COBRADO A");
        assert_eq!(t(keys::SHEET_PAID_TO), "PAGADO A");
        crate::i18n::set_locale(crate::domain::Locale::En);
        assert_eq!(t(keys::SHEET_COLLECTED_FROM), "COLLECTED FROM");
        assert_eq!(t(keys::SHEET_PAID_TO), "PAID TO");
        crate::i18n::set_locale(crate::domain::Locale::Es);
    }

    #[test]
    fn status_mark_is_a_stamp_when_paid_a_watermark_when_void_and_nothing_when_pending() {
        use InvoiceDirection::{Issued, Received};
        assert_eq!(status_mark(&note(Issued, InvoiceStatus::Pending)), None);
        assert_eq!(status_mark(&note(Received, InvoiceStatus::Pending)), None);
        assert_eq!(
            status_mark(&note(Issued, InvoiceStatus::Paid)),
            Some(StatusMark::Stamp {
                word: keys::SHEET_STAMP_COLLECTED,
                detail: None
            })
        );
        assert_eq!(
            status_mark(&note(Received, InvoiceStatus::Paid)),
            Some(StatusMark::Stamp {
                word: keys::SHEET_STAMP_PAID,
                detail: None
            })
        );
        for direction in [Issued, Received] {
            assert_eq!(
                status_mark(&note(direction, InvoiceStatus::Void)),
                Some(StatusMark::Watermark {
                    word: keys::SHEET_WATERMARK_VOID
                })
            );
        }
    }

    #[test]
    fn stamp_words_read_in_both_languages() {
        crate::i18n::set_locale(crate::domain::Locale::Es);
        assert_eq!(t(keys::SHEET_STAMP_COLLECTED), "COBRADA");
        assert_eq!(t(keys::SHEET_STAMP_PAID), "PAGADA");
        assert_eq!(t(keys::SHEET_WATERMARK_VOID), "ANULADA");
        crate::i18n::set_locale(crate::domain::Locale::En);
        assert_eq!(t(keys::SHEET_STAMP_COLLECTED), "COLLECTED");
        assert_eq!(t(keys::SHEET_STAMP_PAID), "PAID");
        assert_eq!(t(keys::SHEET_WATERMARK_VOID), "VOID");
        crate::i18n::set_locale(crate::domain::Locale::Es);
    }

    #[test]
    fn paid_stamp_adds_the_bank_movement_when_the_note_is_reconciled() {
        crate::i18n::set_locale(crate::domain::Locale::Es);
        let mut paid = note(InvoiceDirection::Issued, InvoiceStatus::Paid);
        paid.payment = Some(InvoicePayment {
            date: "2026-11-20".into(),
            reference: Some("001234567890".into()),
        });
        assert_eq!(
            status_mark(&paid),
            Some(StatusMark::Stamp {
                word: keys::SHEET_STAMP_COLLECTED,
                detail: Some("20/11/2026 · Ref. 001234567890".into())
            })
        );
        paid.payment = Some(InvoicePayment {
            date: "2026-11-20".into(),
            reference: None,
        });
        assert_eq!(
            status_mark(&paid),
            Some(StatusMark::Stamp {
                word: keys::SHEET_STAMP_COLLECTED,
                detail: Some("20/11/2026".into())
            })
        );
    }

    #[test]
    fn non_fiscal_mark_is_for_issued_notes_only() {
        crate::i18n::set_locale(crate::domain::Locale::Es);
        let mut issued = note(InvoiceDirection::Issued, InvoiceStatus::Pending);
        assert!(number_notes(&issued).is_empty());
        issued.fiscal = false;
        assert_eq!(number_notes(&issued), vec!["NO FISCAL".to_string()]);
        let mut received = note(InvoiceDirection::Received, InvoiceStatus::Pending);
        received.fiscal = false;
        assert!(number_notes(&received).is_empty());
    }

    #[test]
    fn payment_notes_show_the_supplier_reference_under_the_number() {
        crate::i18n::set_locale(crate::domain::Locale::Es);
        let mut received = note(InvoiceDirection::Received, InvoiceStatus::Pending);
        received.supplier_reference = " F-7781 ".into();
        assert_eq!(
            number_notes(&received),
            vec!["REF. PROVEEDOR F-7781".to_string()]
        );
        crate::i18n::set_locale(crate::domain::Locale::En);
        assert_eq!(
            number_notes(&received),
            vec!["SUPPLIER REF. F-7781".to_string()]
        );
        crate::i18n::set_locale(crate::domain::Locale::Es);
        received.supplier_reference = "  ".into();
        assert!(number_notes(&received).is_empty());
    }
}
