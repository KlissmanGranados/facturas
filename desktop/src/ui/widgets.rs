use egui::{
    Align, Button, Color32, CornerRadius, Frame, Layout, Margin, Response, RichText, Sense, Stroke,
    Ui, Vec2,
};

use super::theme::{NAV_HEIGHT, Palette, RADIUS_LG, RADIUS_MD, RADIUS_SM, SPACE_SM, SPACE_XS};
use super::{icons, labels};
use crate::domain::{InvoiceDirection, InvoiceStatus};
use crate::i18n::{keys, t, t_with};

const PILL: CornerRadius = CornerRadius::same(255);

pub fn card(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .inner_margin(Margin::same(20))
}

pub fn card_column<R>(ui: &mut Ui, p: &Palette, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    card(p)
        .show(ui, |ui| {
            ui.set_width(width - 42.0);
            ui.vertical(add).inner
        })
        .inner
}

pub fn primary_button(p: &Palette, text: &str) -> Button<'static> {
    Button::new(RichText::new(text.to_string()).color(p.on_accent).strong())
        .fill(p.accent)
        .stroke(Stroke::NONE)
        .corner_radius(PILL)
        .min_size(Vec2::new(0.0, 34.0))
}

pub fn secondary_button(p: &Palette, text: &str) -> Button<'static> {
    Button::new(RichText::new(text.to_string()).color(p.text))
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.text_faint))
        .corner_radius(PILL)
        .min_size(Vec2::new(0.0, 34.0))
}

pub fn danger_button(p: &Palette, text: &str) -> Button<'static> {
    Button::new(
        RichText::new(text.to_string())
            .color(Color32::WHITE)
            .strong(),
    )
    .fill(p.danger)
    .stroke(Stroke::NONE)
    .corner_radius(PILL)
    .min_size(Vec2::new(0.0, 34.0))
}

pub fn icon_button(ui: &mut Ui, p: &Palette, icon: &str, tooltip: &str) -> Response {
    ui.add(
        Button::new(RichText::new(icon).size(14.0).color(p.text_muted))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(RADIUS_SM))
            .min_size(Vec2::new(30.0, 28.0)),
    )
    .on_hover_text(tooltip)
}

pub fn danger_icon_button(ui: &mut Ui, p: &Palette, icon: &str, tooltip: &str) -> Response {
    let response = ui.add(
        Button::new(RichText::new(icon).size(14.0).color(p.danger))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(RADIUS_SM))
            .min_size(Vec2::new(30.0, 28.0)),
    );
    response.on_hover_text(tooltip)
}

pub fn page_header(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    subtitle: &str,
    actions: impl FnOnce(&mut Ui),
) {
    page_header_with_status(ui, p, title, None, subtitle, actions);
}

pub fn page_header_with_status(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    status: Option<Status>,
    subtitle: &str,
    actions: impl FnOnce(&mut Ui),
) {
    egui::Sides::new().show(
        ui,
        |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).size(24.0).strong().color(p.text));
                    if let Some(status) = status {
                        status_badge(ui, p, status);
                    }
                });
                if !subtitle.is_empty() {
                    ui.label(RichText::new(subtitle).size(13.0).color(p.text_muted));
                }
            });
        },
        actions,
    );
    ui.add_space(18.0);
}

pub fn section_title(ui: &mut Ui, p: &Palette, title: &str) {
    ui.label(RichText::new(title).size(16.0).strong().color(p.text));
    ui.add_space(SPACE_XS);
}

pub fn field_label(ui: &mut Ui, p: &Palette, text: &str, required: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.label(RichText::new(text).size(12.5).strong().color(p.text_muted));
        if required {
            ui.label(
                RichText::new(icons::REQUIRED)
                    .size(12.5)
                    .strong()
                    .color(p.danger),
            );
        }
    });
}

pub fn text_field(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    value: &mut String,
    hint: &str,
    required: bool,
    width: f32,
) -> Response {
    input_field(ui, p, label, value, hint, required, width, false)
}

pub fn secret_field(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    value: &mut String,
    required: bool,
    width: f32,
) -> Response {
    input_field(ui, p, label, value, "", required, width, true)
}

#[allow(clippy::too_many_arguments)]
fn input_field(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    value: &mut String,
    hint: &str,
    required: bool,
    width: f32,
    password: bool,
) -> Response {
    ui.vertical(|ui| {
        ui.set_width(width);
        field_label(ui, p, label, required);
        ui.add(
            egui::TextEdit::singleline(value)
                .hint_text(hint)
                .password(password)
                .desired_width(width - 20.0)
                .margin(Margin::symmetric(10, 7)),
        )
    })
    .inner
}

pub fn badge(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_string(), egui::FontId::proportional(12.0), fg);
    let padding = Vec2::new(10.0, 3.0);
    let (rect, _) = ui.allocate_exact_size(galley.size() + 2.0 * padding, Sense::hover());
    ui.painter().rect_filled(rect, PILL, bg);
    ui.painter().galley(rect.min + padding, galley, fg);
}

pub fn left_cell(ui: &mut Ui, width: f32, height: f32, text: RichText) -> Response {
    ui.allocate_ui_with_layout(
        Vec2::new(width, height),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_size(Vec2::new(width, height));
            ui.add(egui::Label::new(text).truncate())
        },
    )
    .inner
}

pub fn brand_mark(ui: &mut Ui, p: &Palette, letter: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_MD), p.accent);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        letter,
        egui::FontId::proportional(16.0),
        p.on_accent,
    );
    response
}

#[allow(clippy::too_many_arguments)]
pub fn stat_card(
    ui: &mut Ui,
    p: &Palette,
    icon: &str,
    label: &str,
    value: &str,
    note: Option<&str>,
    accent: Color32,
    width: f32,
) {
    card_column(ui, p, width, |ui| {
        ui.horizontal(|ui| {
            Frame::new()
                .fill(accent.gamma_multiply(0.18))
                .corner_radius(CornerRadius::same(RADIUS_MD))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.label(RichText::new(icon).size(20.0).color(accent));
                });
            ui.add_space(SPACE_SM);
            ui.vertical(|ui| {
                ui.label(RichText::new(label).size(12.5).color(p.text_muted));
                ui.label(RichText::new(value).size(21.0).strong().color(p.text));
                if let Some(note) = note {
                    ui.label(RichText::new(note).size(12.0).color(p.text_muted));
                }
            });
        });
    });
}

pub fn empty_state(ui: &mut Ui, p: &Palette, icon: &str, title: &str, message: &str) {
    ui.add_space(SPACE_SM);
    ui.vertical_centered(|ui| {
        ui.add_space(24.0);
        ui.label(RichText::new(icon).size(40.0).color(p.text_faint));
        ui.add_space(SPACE_SM);
        ui.label(RichText::new(title).size(16.0).strong().color(p.text));
        ui.label(RichText::new(message).size(13.5).color(p.text_muted));
        ui.add_space(24.0);
    });
}

pub fn th(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .size(11.5)
            .strong()
            .color(p.text_faint),
    );
}

pub fn pagination(ui: &mut Ui, p: &Palette, page: usize, page_size: usize, total: usize) -> usize {
    let pages = total.div_ceil(page_size).max(1);
    let page = page.min(pages - 1);
    let mut new_page = page;
    ui.add_space(SPACE_SM);
    let from = if total == 0 { 0 } else { page * page_size + 1 };
    let to = ((page + 1) * page_size).min(total);
    egui::Sides::new().show(
        ui,
        |ui| {
            ui.label(
                RichText::new(t_with(
                    keys::PAGINATION_SHOWING,
                    &[
                        (keys::P_FROM, &from.to_string()),
                        (keys::P_TO, &to.to_string()),
                        (keys::P_TOTAL, &total.to_string()),
                    ],
                ))
                .size(13.0)
                .color(p.text_muted),
            );
        },
        |ui| {
            if ui
                .add_enabled(
                    page + 1 < pages,
                    secondary_button(p, &format!("{} {}", t(keys::PAGINATION_NEXT), icons::NEXT)),
                )
                .clicked()
            {
                new_page = page + 1;
            }
            ui.label(
                RichText::new(t_with(
                    keys::PAGINATION_PAGE,
                    &[
                        (keys::P_PAGE, &(page + 1).to_string()),
                        (keys::P_PAGES, &pages.to_string()),
                    ],
                ))
                .size(13.0)
                .color(p.text_muted),
            );
            if ui
                .add_enabled(
                    page > 0,
                    secondary_button(
                        p,
                        &format!("{} {}", icons::PREVIOUS, t(keys::PAGINATION_PREVIOUS)),
                    ),
                )
                .clicked()
            {
                new_page = page - 1;
            }
        },
    );
    new_page
}

pub fn inline_alert(ui: &mut Ui, p: &Palette, text: &str) {
    Frame::new()
        .fill(p.danger_soft)
        .stroke(Stroke::new(1.0_f32, p.danger.gamma_multiply(0.6)))
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(icons::with_icon(icons::ERROR, text)).color(p.danger));
        });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Draft,
    Unsaved,
    Issued,
    /// A saved received invoice (the supplier issued it, the account records it).
    Recorded,
}

impl Status {
    /// Status of a saved, unchanged invoice.
    pub fn saved(direction: InvoiceDirection) -> Self {
        match direction {
            InvoiceDirection::Issued => Status::Issued,
            InvoiceDirection::Received => Status::Recorded,
        }
    }

    pub fn label(self) -> String {
        t(match self {
            Status::Draft => keys::STATUS_DRAFT,
            Status::Unsaved => keys::STATUS_UNSAVED,
            Status::Issued => keys::STATUS_ISSUED,
            Status::Recorded => keys::STATUS_RECORDED,
        })
    }

    pub fn colors(self, p: &Palette) -> (Color32, Color32) {
        match self {
            Status::Draft => (p.text_muted, p.border),
            Status::Unsaved => (p.warning, p.warning_soft),
            Status::Issued | Status::Recorded => (p.success, p.success_soft),
        }
    }
}

pub fn status_badge(ui: &mut Ui, p: &Palette, status: Status) {
    let (fg, bg) = status.colors(p);
    badge(ui, &status.label(), fg, bg);
}

pub fn invoice_status_badge(
    ui: &mut Ui,
    p: &Palette,
    direction: InvoiceDirection,
    status: InvoiceStatus,
) {
    let (fg, bg) = match status {
        InvoiceStatus::Pending => (p.warning, p.warning_soft),
        InvoiceStatus::Paid => (p.success, p.success_soft),
        InvoiceStatus::Void => (p.danger, p.danger_soft),
    };
    badge(ui, &labels::invoice_status_in(direction, status), fg, bg);
}

/// Radio options for every payment status inside a menu; returns the one
/// picked when it differs from `current`.
pub fn invoice_status_choices(
    ui: &mut Ui,
    direction: InvoiceDirection,
    current: InvoiceStatus,
) -> Option<InvoiceStatus> {
    let mut picked = None;
    for status in InvoiceStatus::ALL {
        if ui
            .radio(
                status == current,
                labels::invoice_status_in(direction, status),
            )
            .clicked()
        {
            if status != current {
                picked = Some(status);
            }
            ui.close();
        }
    }
    picked
}

pub fn right_cell(ui: &mut Ui, width: f32, height: f32, text: RichText) -> Response {
    ui.allocate_ui_with_layout(
        Vec2::new(width, height),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.set_min_size(Vec2::new(width, height));
            ui.add(egui::Label::new(text).extend())
        },
    )
    .inner
}

pub fn segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    p: &Palette,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(p.surface_alt)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(PILL)
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let reversed = ui.layout().main_dir() == egui::Direction::RightToLeft;
                let ordered: Vec<&(T, &str)> = if reversed {
                    options.iter().rev().collect()
                } else {
                    options.iter().collect()
                };
                for (option, label) in ordered {
                    let selected = *value == *option;
                    let (fill, fg) = if selected {
                        (p.surface, p.text)
                    } else {
                        (Color32::TRANSPARENT, p.text_muted)
                    };
                    let mut text = RichText::new(*label).color(fg);
                    if selected {
                        text = text.strong();
                    }
                    let button = Button::new(text)
                        .fill(fill)
                        .stroke(if selected {
                            Stroke::new(1.0_f32, p.border)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(PILL)
                        .min_size(Vec2::new(0.0, 26.0));
                    if ui.add(button).clicked() && !selected {
                        *value = *option;
                        changed = true;
                    }
                }
            });
        });
    changed
}

pub fn nav_tab(ui: &mut Ui, p: &Palette, label: &str, active: bool) -> Response {
    let font = egui::FontId::proportional(14.0);
    let color = if active { p.text } else { p.text_muted };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, color);
    let size = Vec2::new(galley.size().x + 24.0, NAV_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    let text_color = if active || hovered {
        p.text
    } else {
        p.text_muted
    };
    let text_pos = rect.center() - galley.size() / 2.0;
    ui.painter()
        .galley_with_override_text_color(text_pos, galley, text_color);
    if active || hovered {
        let line = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 8.0, rect.bottom() - 3.0),
            egui::pos2(rect.right() - 8.0, rect.bottom()),
        );
        let color = if active { p.accent } else { p.border };
        ui.painter().rect_filled(line, CornerRadius::same(1), color);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn hairline(ui: &mut Ui, p: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, p.border);
}
