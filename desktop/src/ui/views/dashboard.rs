use chrono::{Datelike, Months, NaiveDate};
use egui::{Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Ui, Vec2};

use crate::domain::{
    DirectionSummary, DisplayTotals, InvoiceDirection, format, monthly_totals, net_balance, recent,
};
use crate::i18n::{keys, t, t_with};
use crate::ui::app::{FacturadorApp, LINE_SEPARATOR};
use crate::ui::date_field::month_name;
use crate::ui::theme::{SPACE_LG, SPACE_MD};
use crate::ui::{icons, ids, labels, widgets};

const SHORT_MONTH_CHARS: usize = 3;
const CSV_EXTENSION: &str = "csv";

/// One summary card of the dashboard.
struct StatCard {
    icon: &'static str,
    label: String,
    value: String,
    note: Option<String>,
    color: Color32,
}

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
        let mut new_invoice = None;
        let writable = self.can_write();
        widgets::page_header(ui, &p, &t(keys::NAV_HOME), &subtitle, |ui| {
            if writable {
                if ui
                    .add(widgets::secondary_button(&p, &t(keys::NAV_RECORD_INVOICE)))
                    .clicked()
                {
                    new_invoice = Some(InvoiceDirection::Received);
                }
                if ui
                    .add(widgets::primary_button(&p, &t(keys::ACTION_CREATE_INVOICE)))
                    .clicked()
                {
                    new_invoice = Some(InvoiceDirection::Issued);
                }
            }
        });
        if let Some(direction) = new_invoice {
            self.new_invoice(direction);
        }

        let month_prefix = today.format(format::MONTH_FORMAT).to_string();
        let code = self.settings.currency_code.clone();
        let receivable = DirectionSummary::of(&self.invoices, &month_prefix, &code);
        let payable = DirectionSummary::of(&self.received_invoices, &month_prefix, &code);
        let net = net_balance(&receivable, &payable);

        let width = ui.available_width();
        let per_row = if width > 980.0 { 4 } else { 2 };
        let amount_card = |app: &Self,
                           icon: &'static str,
                           label: String,
                           totals: &DisplayTotals,
                           color: Color32|
         -> StatCard {
            StatCard {
                icon,
                label,
                value: app.money(totals.converted),
                note: Self::others_text(totals, LINE_SEPARATOR),
                color,
            }
        };

        widgets::section_title(ui, &p, &t(keys::DASHBOARD_RECEIVABLE_TITLE));
        self.stat_cards(
            ui,
            per_row,
            &[
                amount_card(
                    self,
                    icons::MONEY,
                    t(keys::DASHBOARD_MONTH_BILLED),
                    &receivable.month,
                    p.accent,
                ),
                StatCard {
                    icon: icons::DOCUMENT,
                    label: t(keys::DASHBOARD_MONTH_COUNT),
                    value: receivable.month_count.to_string(),
                    note: None,
                    color: p.success,
                },
                amount_card(
                    self,
                    icons::CHART,
                    t(keys::DASHBOARD_TOTAL_BILLED),
                    &receivable.total,
                    p.warning,
                ),
                amount_card(
                    self,
                    icons::MONEY,
                    t(keys::DASHBOARD_PENDING_RECEIVABLE),
                    &receivable.pending,
                    p.accent_hover,
                ),
            ],
        );
        ui.add_space(SPACE_MD);

        widgets::section_title(ui, &p, &t(keys::DASHBOARD_PAYABLE_TITLE));
        self.stat_cards(
            ui,
            per_row,
            &[
                amount_card(
                    self,
                    icons::MONEY,
                    t(keys::DASHBOARD_MONTH_PAID_OUT),
                    &payable.month,
                    p.accent,
                ),
                amount_card(
                    self,
                    icons::CHART,
                    t(keys::DASHBOARD_TOTAL_RECEIVED),
                    &payable.total,
                    p.warning,
                ),
                amount_card(
                    self,
                    icons::MONEY,
                    t(keys::DASHBOARD_PENDING_PAYABLE),
                    &payable.pending,
                    p.accent_hover,
                ),
            ],
        );
        ui.add_space(SPACE_MD);

        self.stat_cards(
            ui,
            per_row,
            &[
                StatCard {
                    icon: icons::CHART,
                    label: t(keys::DASHBOARD_NET_BALANCE),
                    value: self.money(net),
                    note: Some(t(keys::DASHBOARD_NET_HINT)),
                    color: if net < 0.0 { p.danger } else { p.success },
                },
                StatCard {
                    icon: icons::PEOPLE,
                    label: t(keys::NAV_CLIENTS),
                    value: self.clients.len().to_string(),
                    note: None,
                    color: p.accent_hover,
                },
            ],
        );
        ui.add_space(SPACE_LG);

        let chart_card = |app: &Self, ui: &mut Ui| {
            let card_width = ui.available_width();
            widgets::card_column(ui, &p, card_width, |ui| {
                widgets::section_title(ui, &p, &t(keys::DASHBOARD_CHART_TITLE_BOTH));
                let code = &app.settings.currency_code;
                let caption = t_with(
                    if app
                        .invoices
                        .iter()
                        .chain(&app.received_invoices)
                        .all(|i| i.total_in(code).is_some())
                    {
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
                    let mut export = None;
                    for (direction, key) in [
                        (
                            InvoiceDirection::Received,
                            keys::DASHBOARD_EXPORT_ALL_PAYABLES,
                        ),
                        (InvoiceDirection::Issued, keys::DASHBOARD_EXPORT_ALL),
                    ] {
                        if ui
                            .add_enabled(
                                !self.invoices_of(direction).is_empty(),
                                widgets::secondary_button(
                                    &p,
                                    &icons::with_icon(icons::DOWNLOAD, &t(key)),
                                ),
                            )
                            .clicked()
                        {
                            export = Some(direction);
                        }
                    }
                    if let Some(direction) = export {
                        let invoices = self.invoices_of(direction).to_vec();
                        let base_name = t(match direction {
                            InvoiceDirection::Issued => keys::FILE_EXPORT_ALL,
                            InvoiceDirection::Received => keys::FILE_EXPORT_RECEIVED,
                        });
                        self.export_csv(direction, &invoices, &base_name);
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
        let prefixes: Vec<String> = months
            .iter()
            .map(|m| m.format(format::MONTH_FORMAT).to_string())
            .collect();
        let code = &self.settings.currency_code;
        let series = [
            (
                t(keys::DASHBOARD_RECEIVABLE_TITLE),
                p.accent,
                monthly_totals(&self.invoices, &prefixes, code),
            ),
            (
                t(keys::DASHBOARD_PAYABLE_TITLE),
                p.warning,
                monthly_totals(&self.received_invoices, &prefixes, code),
            ),
        ];
        let max = series
            .iter()
            .flat_map(|(_, _, totals)| totals.iter().copied())
            .fold(0.0_f64, f64::max);

        ui.horizontal(|ui| {
            for (name, color, _) in &series {
                ui.label(RichText::new("●").color(*color));
                ui.label(RichText::new(name).size(12.5).color(p.text_muted));
                ui.add_space(SPACE_MD);
            }
        });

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
        let bar_w = (slot * 0.3).min(30.0);

        painter.line_segment(
            [chart.left_bottom(), chart.right_bottom()],
            egui::Stroke::new(1.0_f32, p.border),
        );
        for (i, month) in months.iter().enumerate() {
            let cx = chart.left() + slot * (i as f32 + 0.5);
            let is_current = i == months.len() - 1;
            let hovered = response
                .hover_pos()
                .is_some_and(|pos| (pos.x - cx).abs() < slot / 2.0);
            for (n, (_, base, totals)) in series.iter().enumerate() {
                let total = totals[i];
                let ratio = if max > 0.0 { (total / max) as f32 } else { 0.0 };
                let bar_h = (chart.height() * ratio).max(if total > 0.0 { 4.0 } else { 2.0 });
                let offset = if n == 0 { -bar_w } else { 0.0 };
                let bar = Rect::from_min_max(
                    egui::pos2(cx + offset, chart.bottom() - bar_h),
                    egui::pos2(cx + offset + bar_w, chart.bottom()),
                );
                let color = if is_current || hovered {
                    *base
                } else {
                    base.gamma_multiply(0.45)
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
                if hovered || (is_current && response.hover_pos().is_none()) {
                    let label_x = (bar.center().x).clamp(rect.left() + 40.0, rect.right() - 40.0);
                    painter.text(
                        egui::pos2(label_x, bar.top() - 10.0),
                        Align2::CENTER_CENTER,
                        self.money(total),
                        FontId::proportional(11.0),
                        p.text,
                    );
                }
            }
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
        }
    }

    fn stat_cards(&self, ui: &mut Ui, per_row: usize, cards: &[StatCard]) {
        let p = self.palette;
        for (i, row) in cards.chunks(per_row).enumerate() {
            if i > 0 {
                ui.add_space(SPACE_MD);
            }
            ui.columns(per_row, |columns| {
                for (column, card) in columns.iter_mut().zip(row) {
                    let card_width = column.available_width();
                    widgets::stat_card(
                        column,
                        &p,
                        card.icon,
                        &card.label,
                        &card.value,
                        card.note.as_deref(),
                        card.color,
                        card_width,
                    );
                }
            });
        }
    }

    fn recent_invoices(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut open = None;
        let mut see = None;
        egui::Sides::new().show(
            ui,
            |ui| widgets::section_title(ui, &p, &t(keys::DASHBOARD_RECENT_BOTH)),
            |ui| {
                if ui.link(t(keys::DASHBOARD_SEE_ALL_PAYABLES)).clicked() {
                    see = Some(InvoiceDirection::Received);
                }
                if ui.link(t(keys::DASHBOARD_SEE_ALL)).clicked() {
                    see = Some(InvoiceDirection::Issued);
                }
            },
        );
        let latest = recent(&self.invoices, &self.received_invoices, 6);
        if latest.is_empty() {
            widgets::empty_state(
                ui,
                &p,
                icons::DOCUMENT,
                &t(keys::INVOICES_EMPTY_TITLE),
                &t(keys::INVOICES_EMPTY_MESSAGE),
            );
        } else {
            let client_width = (ui.available_width() - 440.0).clamp(120.0, 320.0);
            egui::Grid::new(ids::RECENT_INVOICES)
                .num_columns(5)
                .striped(true)
                .spacing([18.0, 10.0])
                .min_col_width(60.0)
                .show(ui, |ui| {
                    widgets::th(ui, &p, &t(keys::COL_DATE));
                    widgets::th(ui, &p, &t(keys::COL_DIRECTION));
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
                    for invoice in latest {
                        ui.label(
                            RichText::new(format::display_date(&invoice.date)).color(p.text_muted),
                        );
                        ui.label(
                            RichText::new(labels::direction(invoice.direction)).color(p.text_muted),
                        );
                        if ui
                            .link(RichText::new(&invoice.invoice_number).strong())
                            .on_hover_text(t(keys::ACTION_VIEW_DETAIL))
                            .clicked()
                        {
                            open = invoice.id;
                        }
                        let name = self.counterparty_label(invoice.direction, invoice.client_id);
                        widgets::left_cell(ui, client_width, 18.0, RichText::new(&name))
                            .on_hover_text(name);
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
        if let Some(direction) = see {
            self.open_invoices(direction);
        }
    }

    pub(crate) fn export_csv(
        &mut self,
        direction: InvoiceDirection,
        invoices: &[crate::domain::Invoice],
        base_name: &str,
    ) {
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
        let result = self.documents.export_csv(
            &path,
            direction,
            invoices,
            &self.clients,
            &self.settings.currency_code,
        );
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
