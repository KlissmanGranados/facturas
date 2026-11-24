use chrono::{Datelike, Months, NaiveDate};
use egui::{Align2, CornerRadius, FontId, Rect, RichText, Sense, Ui, Vec2};

use crate::domain::format;
use crate::i18n::{keys, t, t_with};
use crate::ui::app::{FacturadorApp, LINE_SEPARATOR, View};
use crate::ui::date_field::month_name;
use crate::ui::theme::{SPACE_LG, SPACE_MD};
use crate::ui::{icons, ids, widgets};

const SHORT_MONTH_CHARS: usize = 3;
const CSV_EXTENSION: &str = "csv";

impl FacturadorApp {
    pub(crate) fn dashboard_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let today = chrono::Local::now().date_naive();
        let subtitle = t_with(
            keys::DASHBOARD_SUBTITLE,
            &[(
                keys::P_DATE,
                &today.format(format::DISPLAY_DATE_FORMAT).to_string(),
            )],
        );
        let mut new_invoice = false;
        let writable = self.can_write();
        widgets::page_header(ui, &p, &t(keys::NAV_HOME), &subtitle, |ui| {
            if writable {
                new_invoice = ui
                    .add(widgets::primary_button(&p, &t(keys::ACTION_CREATE_INVOICE)))
                    .clicked();
            }
        });
        if new_invoice {
            self.new_invoice();
        }

        let month_prefix = today.format(format::MONTH_FORMAT).to_string();
        let month_totals = self.display_totals(
            self.invoices
                .iter()
                .filter(|i| i.date.starts_with(&month_prefix)),
        );
        let month_count = self
            .invoices
            .iter()
            .filter(|i| i.date.starts_with(&month_prefix))
            .count();
        let grand_totals = self.display_totals(&self.invoices);
        let month_others = Self::others_text(&month_totals, LINE_SEPARATOR);
        let grand_others = Self::others_text(&grand_totals, LINE_SEPARATOR);

        let width = ui.available_width();
        let stats = [
            (
                icons::MONEY,
                t(keys::DASHBOARD_MONTH_BILLED),
                self.money(month_totals.converted),
                month_others.as_deref(),
                p.accent,
            ),
            (
                icons::DOCUMENT,
                t(keys::DASHBOARD_MONTH_COUNT),
                month_count.to_string(),
                None,
                p.success,
            ),
            (
                icons::CHART,
                t(keys::DASHBOARD_TOTAL_BILLED),
                self.money(grand_totals.converted),
                grand_others.as_deref(),
                p.warning,
            ),
            (
                icons::PEOPLE,
                t(keys::NAV_CLIENTS),
                self.clients.len().to_string(),
                None,
                p.accent_hover,
            ),
        ];
        let per_row = if width > 980.0 { 4 } else { 2 };
        for (i, row) in stats.chunks(per_row).enumerate() {
            if i > 0 {
                ui.add_space(SPACE_MD);
            }
            ui.columns(per_row, |columns| {
                for (column, (icon, label, value, note, color)) in columns.iter_mut().zip(row) {
                    let card_width = column.available_width();
                    widgets::stat_card(column, &p, icon, label, value, *note, *color, card_width);
                }
            });
        }
        ui.add_space(SPACE_LG);

        let chart_card = |app: &Self, ui: &mut Ui| {
            let card_width = ui.available_width();
            widgets::card_column(ui, &p, card_width, |ui| {
                widgets::section_title(ui, &p, &t(keys::DASHBOARD_CHART_TITLE));
                let code = &app.settings.currency_code;
                let caption = t_with(
                    if app.invoices.iter().all(|i| i.total_in(code).is_some()) {
                        keys::DASHBOARD_AMOUNTS_IN
                    } else {
                        keys::DASHBOARD_AMOUNTS_PARTIAL
                    },
                    &[(keys::P_CODE, code)],
                );
                ui.label(RichText::new(caption).size(12.5).color(p.text_muted));
                app.monthly_chart(ui, today);
            });
        };
        if width > 900.0 {
            ui.columns(2, |columns| {
                chart_card(self, &mut columns[0]);
                let card_width = columns[1].available_width();
                widgets::card_column(&mut columns[1], &p, card_width, |ui| {
                    self.recent_invoices(ui)
                });
            });
        } else {
            chart_card(self, ui);
            ui.add_space(SPACE_MD);
            widgets::card_column(ui, &p, width, |ui| self.recent_invoices(ui));
        }
        ui.add_space(SPACE_LG);

        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Sides::new().show(
                ui,
                |ui| {
                    ui.vertical(|ui| {
                        widgets::section_title(ui, &p, &t(keys::DASHBOARD_EXPORT_TITLE));
                        ui.label(RichText::new(t(keys::DASHBOARD_EXPORT_HINT)).color(p.text_muted));
                    });
                },
                |ui| {
                    if ui
                        .add_enabled(
                            !self.invoices.is_empty(),
                            widgets::secondary_button(
                                &p,
                                &icons::with_icon(icons::DOWNLOAD, &t(keys::DASHBOARD_EXPORT_ALL)),
                            ),
                        )
                        .clicked()
                    {
                        let invoices = self.invoices.clone();
                        self.export_csv(&invoices, &t(keys::FILE_EXPORT_ALL));
                    }
                },
            );
        });
    }

    fn monthly_chart(&self, ui: &mut Ui, today: NaiveDate) {
        let p = self.palette;
        let first_of_month = today.with_day(1).unwrap_or(today);
        let months: Vec<NaiveDate> = (0..6u32)
            .rev()
            .filter_map(|back| first_of_month.checked_sub_months(Months::new(back)))
            .collect();
        let totals: Vec<f64> = months
            .iter()
            .map(|m| {
                let prefix = m.format(format::MONTH_FORMAT).to_string();
                self.invoices
                    .iter()
                    .filter(|i| i.date.starts_with(&prefix))
                    .filter_map(|i| i.total_in(&self.settings.currency_code))
                    .fold(0.0, |acc, total| crate::domain::round_money(acc + total))
            })
            .collect();
        let max = totals.iter().cloned().fold(0.0_f64, f64::max);

        let height = 190.0;
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
        let painter = ui.painter_at(rect);
        let label_h = 22.0;
        let chart = Rect::from_min_max(
            rect.min + Vec2::new(0.0, 18.0),
            rect.max - Vec2::new(0.0, label_h),
        );
        let slot = chart.width() / months.len() as f32;
        let bar_w = (slot * 0.5).min(46.0);

        painter.line_segment(
            [chart.left_bottom(), chart.right_bottom()],
            egui::Stroke::new(1.0_f32, p.border),
        );
        for (i, (month, total)) in months.iter().zip(&totals).enumerate() {
            let cx = chart.left() + slot * (i as f32 + 0.5);
            let ratio = if max > 0.0 { (total / max) as f32 } else { 0.0 };
            let bar_h = (chart.height() * ratio).max(if *total > 0.0 { 4.0 } else { 2.0 });
            let bar = Rect::from_min_max(
                egui::pos2(cx - bar_w / 2.0, chart.bottom() - bar_h),
                egui::pos2(cx + bar_w / 2.0, chart.bottom()),
            );
            let is_current = i == months.len() - 1;
            let hovered = response
                .hover_pos()
                .is_some_and(|pos| (pos.x - cx).abs() < slot / 2.0);
            let color = if is_current || hovered {
                p.accent
            } else {
                p.accent.gamma_multiply(0.45)
            };
            painter.rect_filled(
                bar,
                CornerRadius {
                    nw: 6,
                    ne: 6,
                    sw: 0,
                    se: 0,
                },
                color,
            );
            painter.text(
                egui::pos2(cx, rect.bottom() - label_h / 2.0),
                Align2::CENTER_CENTER,
                month_name(month.month())
                    .chars()
                    .take(SHORT_MONTH_CHARS)
                    .collect::<String>(),
                FontId::proportional(12.0),
                p.text_muted,
            );
            if hovered || (is_current && response.hover_pos().is_none()) {
                let label_x = cx.clamp(rect.left() + 60.0, rect.right() - 60.0);
                painter.text(
                    egui::pos2(label_x, bar.top() - 10.0),
                    Align2::CENTER_CENTER,
                    self.money(*total),
                    FontId::proportional(12.0),
                    p.text,
                );
            }
        }
    }

    fn recent_invoices(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut open = None;
        let mut see_all = false;
        egui::Sides::new().show(
            ui,
            |ui| widgets::section_title(ui, &p, &t(keys::DASHBOARD_RECENT)),
            |ui| see_all = ui.link(t(keys::DASHBOARD_SEE_ALL)).clicked(),
        );
        if self.invoices.is_empty() {
            widgets::empty_state(
                ui,
                &p,
                icons::DOCUMENT,
                &t(keys::INVOICES_EMPTY_TITLE),
                &t(keys::INVOICES_EMPTY_MESSAGE),
            );
        } else {
            let client_width = (ui.available_width() - 340.0).clamp(120.0, 320.0);
            egui::Grid::new(ids::RECENT_INVOICES)
                .num_columns(4)
                .striped(true)
                .spacing([18.0, 10.0])
                .min_col_width(60.0)
                .show(ui, |ui| {
                    widgets::th(ui, &p, &t(keys::COL_DATE));
                    widgets::th(ui, &p, &t(keys::COL_NUMBER));
                    widgets::th(ui, &p, &t(keys::COL_CLIENT));
                    widgets::right_cell(
                        ui,
                        120.0,
                        16.0,
                        RichText::new(t(keys::COL_TOTAL).to_uppercase())
                            .size(11.5)
                            .strong()
                            .color(p.text_faint),
                    );
                    ui.end_row();
                    for invoice in self.invoices.iter().take(6) {
                        ui.label(
                            RichText::new(format::display_date(&invoice.date)).color(p.text_muted),
                        );
                        if ui
                            .link(RichText::new(&invoice.invoice_number).strong())
                            .on_hover_text(t(keys::ACTION_VIEW_DETAIL))
                            .clicked()
                        {
                            open = invoice.id;
                        }
                        widgets::left_cell(
                            ui,
                            client_width,
                            18.0,
                            RichText::new(self.client_label(invoice.client_id)),
                        )
                        .on_hover_text(self.client_label(invoice.client_id));
                        widgets::right_cell(
                            ui,
                            120.0,
                            18.0,
                            RichText::new(Self::invoice_money(invoice, invoice.total())).strong(),
                        );
                        ui.end_row();
                    }
                });
        }
        if let Some(id) = open {
            self.open_detail(id);
        }
        if see_all {
            self.navigate(View::Invoices);
        }
    }

    pub(crate) fn export_csv(&mut self, invoices: &[crate::domain::Invoice], base_name: &str) {
        let default_name = format!(
            "{base_name}_{}.{CSV_EXTENSION}",
            chrono::Local::now().format(format::ISO_DATE_FORMAT)
        );
        let Some(path) = rfd::FileDialog::new()
            .set_title(t(keys::EXPORT_DIALOG_TITLE))
            .set_file_name(&default_name)
            .add_filter(t(keys::EXPORT_FILTER_CSV), &[CSV_EXTENSION])
            .save_file()
        else {
            return;
        };
        let result =
            self.documents
                .export_csv(&path, invoices, &self.clients, &self.settings.currency_code);
        if let Some(count) = self.take(result) {
            self.toast_ok(t_with(
                keys::TOAST_EXPORTED,
                &[
                    (keys::P_COUNT, &count.to_string()),
                    (keys::P_PATH, &path.display().to_string()),
                ],
            ));
        }
    }
}
