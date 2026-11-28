use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke, Ui, Vec2};

use crate::domain::format;
use crate::domain::{AppSettings, Client, Invoice, InvoiceDirection};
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
    ui.columns(2, |columns| {
        columns[0].with_layout(Layout::top_down(Align::Min), |ui| {
            if let Some(caption_key) = parties.header_caption {
                caption(ui, p, &t(caption_key).to_uppercase());
            }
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
            if !invoice.fiscal {
                ui.label(
                    RichText::new(t(keys::SHEET_NON_FISCAL_MARK))
                        .size(11.0)
                        .strong()
                        .color(p.paper_muted),
                );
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

/// What goes where on the sheet. Received invoices invert the parties, as
/// the server PDF does: the supplier heads the sheet and the account is billed.
#[derive(Debug, PartialEq)]
struct SheetParties<'a> {
    title: &'static str,
    header: Party<'a>,
    header_caption: Option<&'static str>,
    bill_to: Party<'a>,
    bill_to_caption: &'static str,
}

fn sheet_parties<'a>(
    direction: InvoiceDirection,
    client: Option<&'a Client>,
    settings: &'a AppSettings,
) -> SheetParties<'a> {
    match direction {
        InvoiceDirection::Issued => SheetParties {
            title: keys::SHEET_TITLE,
            header: Party::Account(settings),
            header_caption: None,
            bill_to: Party::Counterparty {
                client,
                missing: keys::SHEET_SELECT_CLIENT,
            },
            bill_to_caption: keys::SHEET_BILL_TO,
        },
        InvoiceDirection::Received => SheetParties {
            title: keys::SHEET_TITLE_RECEIVED,
            header: Party::Counterparty {
                client,
                missing: keys::SHEET_SELECT_SUPPLIER,
            },
            header_caption: Some(keys::SHEET_SUPPLIER),
            bill_to: Party::Account(settings),
            bill_to_caption: keys::SHEET_BILLED_TO,
        },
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
    ui.horizontal(|ui| {
        ui.add_space(width - block);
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
                        &labels::withholding_label(w, &ctx, &invoice.currency_symbol),
                        RichText::new(money(-w.amount(subtotal, taxes_total, &ctx))),
                        block,
                    );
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

    fn settings() -> AppSettings {
        AppSettings {
            issuer_name: "Mi Empresa".into(),
            ..AppSettings::default()
        }
    }

    #[test]
    fn issued_sheet_keeps_the_account_as_header_and_the_client_as_bill_to() {
        let (account, client) = (settings(), Client::new());
        let parties = sheet_parties(InvoiceDirection::Issued, Some(&client), &account);
        assert_eq!(parties.title, keys::SHEET_TITLE);
        assert_eq!(parties.header, Party::Account(&account));
        assert_eq!(parties.header_caption, None);
        assert_eq!(
            parties.bill_to,
            Party::Counterparty {
                client: Some(&client),
                missing: keys::SHEET_SELECT_CLIENT
            }
        );
        assert_eq!(parties.bill_to_caption, keys::SHEET_BILL_TO);
    }

    #[test]
    fn received_sheet_inverts_the_parties() {
        let (account, supplier) = (settings(), Client::new());
        let parties = sheet_parties(InvoiceDirection::Received, Some(&supplier), &account);
        assert_eq!(parties.title, keys::SHEET_TITLE_RECEIVED);
        assert_eq!(
            parties.header,
            Party::Counterparty {
                client: Some(&supplier),
                missing: keys::SHEET_SELECT_SUPPLIER
            }
        );
        assert_eq!(parties.header_caption, Some(keys::SHEET_SUPPLIER));
        assert_eq!(parties.bill_to, Party::Account(&account));
        assert_eq!(parties.bill_to_caption, keys::SHEET_BILLED_TO);
    }
}
