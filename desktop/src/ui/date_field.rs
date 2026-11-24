use chrono::{Datelike, Months, NaiveDate};
use egui::{Button, Color32, CornerRadius, Id, PopupCloseBehavior, RichText, Stroke, Ui, Vec2};

use super::icons;
use super::ids;
use super::theme::{Palette, RADIUS_SM};
use crate::domain::format;
use crate::i18n::{keys, t};

pub const WEEKDAY_KEYS: [&str; 7] = [
    keys::WEEKDAY_MON,
    keys::WEEKDAY_TUE,
    keys::WEEKDAY_WED,
    keys::WEEKDAY_THU,
    keys::WEEKDAY_FRI,
    keys::WEEKDAY_SAT,
    keys::WEEKDAY_SUN,
];

pub const MONTH_KEYS: [&str; 12] = [
    keys::MONTH_01,
    keys::MONTH_02,
    keys::MONTH_03,
    keys::MONTH_04,
    keys::MONTH_05,
    keys::MONTH_06,
    keys::MONTH_07,
    keys::MONTH_08,
    keys::MONTH_09,
    keys::MONTH_10,
    keys::MONTH_11,
    keys::MONTH_12,
];

pub fn month_name(month: u32) -> String {
    t(MONTH_KEYS[(month.clamp(1, 12) - 1) as usize])
}

#[derive(Clone, Copy)]
struct CalendarView {
    year: i32,
    month: u32,
}

pub fn date_field(
    ui: &mut Ui,
    p: &Palette,
    id_salt: &str,
    value: &mut String,
    allow_clear: bool,
    width: f32,
) -> bool {
    let id = Id::new((ids::DATE_FIELD, id_salt));
    let mut changed = false;
    let invalid = !value.trim().is_empty() && format::parse_date(value).is_none();

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let mut edit = egui::TextEdit::singleline(value)
            .hint_text(t(keys::DATE_HINT))
            .desired_width(width - 62.0)
            .margin(egui::Margin::symmetric(10, 7))
            .char_limit(10);
        if invalid {
            edit = edit.text_color(p.danger);
        }
        let text_response = ui.add(edit);
        if invalid {
            text_response.clone().on_hover_text(t(keys::DATE_INVALID));
        }
        changed |= text_response.changed();

        let button = ui.add(
            Button::new(RichText::new(icons::CALENDAR).size(15.0))
                .fill(p.surface_alt)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(CornerRadius::same(RADIUS_SM))
                .min_size(Vec2::new(34.0, 32.0)),
        );
        if button.clicked() {
            let base =
                format::parse_date(value).unwrap_or_else(|| chrono::Local::now().date_naive());
            ui.data_mut(|d| {
                d.insert_temp(
                    id,
                    CalendarView {
                        year: base.year(),
                        month: base.month(),
                    },
                )
            });
        }
        let button = button.on_hover_text(t(keys::DATE_OPEN_CALENDAR));

        egui::Popup::from_toggle_button_response(&button)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                if let Some(picked) = calendar(ui, p, id, value, allow_clear) {
                    *value = picked;
                    changed = true;
                    ui.close();
                }
            });
    });
    changed
}

fn calendar(ui: &mut Ui, p: &Palette, id: Id, value: &str, allow_clear: bool) -> Option<String> {
    let today = chrono::Local::now().date_naive();
    let selected = format::parse_date(value);
    let mut view = ui
        .data(|d| d.get_temp::<CalendarView>(id))
        .unwrap_or(CalendarView {
            year: today.year(),
            month: today.month(),
        });
    let mut picked = None;

    ui.set_min_width(260.0);
    ui.horizontal(|ui| {
        if ui
            .small_button(icons::PREVIOUS)
            .on_hover_text(t(keys::DATE_PREVIOUS_MONTH))
            .clicked()
        {
            view = shift(view, -1);
        }
        let title = format!("{} {}", month_name(view.month), view.year);
        ui.add_sized(
            [186.0, 22.0],
            egui::Label::new(RichText::new(title).strong()),
        );
        if ui
            .small_button(icons::NEXT)
            .on_hover_text(t(keys::DATE_NEXT_MONTH))
            .clicked()
        {
            view = shift(view, 1);
        }
    });
    ui.add_space(4.0);

    let first = NaiveDate::from_ymd_opt(view.year, view.month, 1).unwrap_or(today);
    let next = first.checked_add_months(Months::new(1)).unwrap_or(first);
    let days = (next - first).num_days() as u32;
    let offset = first.weekday().num_days_from_monday();

    egui::Grid::new(id.with(ids::CALENDAR_GRID))
        .spacing([2.0, 2.0])
        .min_col_width(34.0)
        .show(ui, |ui| {
            for key in WEEKDAY_KEYS {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(t(key)).size(11.5).color(p.text_faint));
                });
            }
            ui.end_row();
            let cells = (offset + days).div_ceil(7) * 7;
            for cell in 0..cells {
                if cell >= offset && cell - offset < days {
                    let day = cell - offset + 1;
                    let date = NaiveDate::from_ymd_opt(view.year, view.month, day).unwrap_or(today);
                    let is_selected = selected == Some(date);
                    let is_today = date == today;
                    let (fill, fg, stroke) = if is_selected {
                        (p.accent, p.on_accent, Stroke::NONE)
                    } else if is_today {
                        (
                            Color32::TRANSPARENT,
                            p.accent_hover,
                            Stroke::new(1.0_f32, p.accent),
                        )
                    } else {
                        (Color32::TRANSPARENT, p.text, Stroke::NONE)
                    };
                    let response = ui.add(
                        Button::new(RichText::new(day.to_string()).color(fg))
                            .fill(fill)
                            .stroke(stroke)
                            .corner_radius(CornerRadius::same(RADIUS_SM))
                            .min_size(Vec2::new(34.0, 28.0)),
                    );
                    if response.clicked() {
                        picked = Some(date.format(format::ISO_DATE_FORMAT).to_string());
                    }
                } else {
                    ui.label(String::new());
                }
                if cell % 7 == 6 {
                    ui.end_row();
                }
            }
        });

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if ui.button(t(keys::DATE_TODAY)).clicked() {
            picked = Some(today.format(format::ISO_DATE_FORMAT).to_string());
        }
        if allow_clear && ui.button(t(keys::DATE_CLEAR)).clicked() {
            picked = Some(String::new());
        }
    });

    ui.data_mut(|d| d.insert_temp(id, view));
    picked
}

fn shift(view: CalendarView, delta: i32) -> CalendarView {
    let index = view.year * 12 + view.month as i32 - 1 + delta;
    CalendarView {
        year: index.div_euclid(12),
        month: (index.rem_euclid(12) + 1) as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_names_are_one_based_and_localized() {
        crate::i18n::set_locale(crate::domain::Locale::Es);
        assert_eq!(month_name(1), "Enero");
        assert_eq!(month_name(12), "Diciembre");
        crate::i18n::set_locale(crate::domain::Locale::En);
        assert_eq!(month_name(11), "November");
        crate::i18n::set_locale(crate::domain::Locale::Es);
    }

    #[test]
    fn shift_wraps_years() {
        let jan = CalendarView {
            year: 2026,
            month: 1,
        };
        let dec = shift(jan, -1);
        assert_eq!((dec.year, dec.month), (2025, 12));
        let back = shift(dec, 1);
        assert_eq!((back.year, back.month), (2026, 1));
    }
}
