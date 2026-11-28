use egui::{Margin, RichText, Ui};

use crate::domain::format;
use crate::domain::{Attachment, Invoice, InvoiceDirection, InvoiceFilter, InvoiceStatus};
use crate::i18n::{keys, t, t_with};
use crate::ui::app::{FacturadorApp, INLINE_SEPARATOR};
use crate::ui::date_field::date_field;
use crate::ui::document::invoice_sheet;
use crate::ui::selection::MasterState;
use crate::ui::theme::{RADIUS_LG, SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::widgets::{self, Status};
use crate::ui::{icons, ids, labels};

const NUMBER_EXAMPLE: &str = "000123";
const DOCUMENT_EXAMPLE: &str = "J-12345678-9";

const AMOUNT_COLUMN: f32 = 150.0;
const FIXED_COLUMNS: f32 = 700.0;

enum RowAction {
    Select(i64),
    SelectAll,
    SetStatus(i64, InvoiceStatus),
    View(i64),
    DownloadPdf(Box<Invoice>),
    Edit(i64),
    Delete(i64, String),
}

impl FacturadorApp {
    pub(crate) fn invoices_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut new_invoice = false;
        let mut export = false;
        let mut view_exports = false;
        let selected = self.invoice_selection.count();
        let writable = self.can_write();
        let direction = self.list_direction();
        let (title, subtitle, create_label) = match direction {
            InvoiceDirection::Issued => (
                keys::NAV_INVOICES,
                keys::INVOICES_SUBTITLE,
                keys::ACTION_CREATE_INVOICE,
            ),
            InvoiceDirection::Received => (
                keys::NAV_RECEIVED_INVOICES,
                keys::RECEIVED_SUBTITLE,
                keys::NAV_RECORD_INVOICE,
            ),
        };
        widgets::page_header(ui, &p, &t(title), &t(subtitle), |ui| {
            if writable {
                new_invoice = ui
                    .add(widgets::primary_button(&p, &t(create_label)))
                    .clicked();
            }
            export = ui
                .add(widgets::secondary_button(
                    &p,
                    &icons::with_icon(icons::DOWNLOAD, &t(keys::INVOICES_EXPORT)),
                ))
                .on_hover_text(t(keys::INVOICES_EXPORT_TIP))
                .clicked();
            view_exports = ui
                .add(widgets::secondary_button(
                    &p,
                    &t(keys::INVOICES_VIEW_EXPORTS),
                ))
                .clicked();
            ui.label(
                RichText::new(t_with(
                    keys::INVOICES_SELECTED,
                    &[(keys::P_COUNT, &selected.to_string())],
                ))
                .color(p.text_muted),
            );
        });
        if new_invoice {
            self.new_invoice(direction);
        }
        if export {
            self.export_selected_invoices();
        }
        if view_exports {
            self.navigate(crate::ui::app::View::Exports);
        }

        self.invoice_filters(ui);
        ui.add_space(SPACE_LG);
        self.invoice_table(ui);
    }

    fn invoice_filters(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut search = false;
        let mut clear = false;
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(
                ui,
                &p,
                &icons::with_icon(icons::SEARCH, &t(keys::INVOICES_FILTERS)),
            );
            ui.label(
                RichText::new(t(keys::INVOICES_FILTERS_HINT))
                    .size(13.0)
                    .color(p.text_muted),
            );
            ui.add_space(SPACE_MD);
            let field = ((ui.available_width() - 3.0 * SPACE_MD - 8.0) / 4.0).clamp(130.0, 240.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(SPACE_MD, SPACE_MD);
                let number = widgets::text_field(
                    ui,
                    &p,
                    &t(keys::FIELD_INVOICE_NUMBER),
                    &mut self.invoice_filter.invoice_number,
                    &t_with(keys::HINT_EXAMPLE, &[(keys::P_VALUE, NUMBER_EXAMPLE)]),
                    false,
                    field,
                );
                let document = widgets::text_field(
                    ui,
                    &p,
                    &t(if self.invoice_filter.direction.is_received() {
                        keys::RECEIVED_FILTER_DOCUMENT
                    } else {
                        keys::INVOICES_FILTER_DOCUMENT
                    }),
                    &mut self.invoice_filter.client_document,
                    &t_with(keys::HINT_EXAMPLE, &[(keys::P_VALUE, DOCUMENT_EXAMPLE)]),
                    false,
                    field,
                );
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                search |= (number.lost_focus() || document.lost_focus()) && enter;

                ui.vertical(|ui| {
                    widgets::field_label(ui, &p, &t(keys::INVOICES_FILTER_FROM), false);
                    search |= date_field(
                        ui,
                        &p,
                        ids::FILTER_FROM,
                        &mut self.invoice_filter.date_from,
                        true,
                        field,
                    ) && valid_or_empty(&self.invoice_filter.date_from);
                });
                ui.vertical(|ui| {
                    widgets::field_label(ui, &p, &t(keys::INVOICES_FILTER_TO), false);
                    search |= date_field(
                        ui,
                        &p,
                        ids::FILTER_TO,
                        &mut self.invoice_filter.date_to,
                        true,
                        field,
                    ) && valid_or_empty(&self.invoice_filter.date_to);
                });
            });
            ui.add_space(SPACE_SM);
            ui.horizontal(|ui| {
                search |= ui
                    .add(widgets::primary_button(
                        &p,
                        &icons::with_icon(icons::SEARCH, &t(keys::ACTION_SEARCH)),
                    ))
                    .clicked();
                clear = ui
                    .add_enabled(
                        self.invoice_filter.is_active(),
                        widgets::secondary_button(&p, &t(keys::INVOICES_CLEAR_FILTERS)),
                    )
                    .clicked();
            });
            if let Some(error) = &self.invoice_filter_error {
                ui.add_space(SPACE_SM);
                widgets::inline_alert(ui, &p, error);
            }
        });
        if clear {
            self.invoice_filter = InvoiceFilter {
                direction: self.invoice_filter.direction,
                ..InvoiceFilter::default()
            };
            search = true;
        }
        if search {
            self.search_invoices_anew();
        }
    }

    fn invoice_table(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut action = None;
        let filtered = self.invoice_filter.is_active();
        let direction = self.list_direction();
        let writable = self.can_write();
        let master = self.invoice_selection.state();
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let totals = self.display_totals(&self.invoice_results);
            let sum = match Self::others_text(&totals, INLINE_SEPARATOR) {
                Some(others) => format!("{}  {others}", self.money(totals.converted)),
                None => self.money(totals.converted),
            };
            egui::Sides::new().show(
                ui,
                |ui| {
                    widgets::section_title(
                        ui,
                        &p,
                        &t(match (filtered, direction) {
                            (true, _) => keys::INVOICES_RESULTS,
                            (false, InvoiceDirection::Issued) => keys::INVOICES_ALL,
                            (false, InvoiceDirection::Received) => keys::INVOICES_RECEIVED_ALL,
                        }),
                    );
                    widgets::badge(
                        ui,
                        &self.invoice_results.len().to_string(),
                        p.accent_hover,
                        p.accent_soft,
                    );
                },
                |ui| {
                    ui.label(RichText::new(&sum).strong());
                    ui.label(RichText::new(t(keys::INVOICES_SUM)).color(p.text_muted));
                },
            );
            ui.add_space(SPACE_SM);

            if self.invoice_results.is_empty() {
                if filtered {
                    widgets::empty_state(
                        ui,
                        &p,
                        icons::NO_RESULTS,
                        &t(keys::EMPTY_NO_RESULTS),
                        &t(keys::INVOICES_EMPTY_FILTERED),
                    );
                } else {
                    let (title, message) = match direction {
                        InvoiceDirection::Issued => {
                            (keys::INVOICES_EMPTY_TITLE, keys::INVOICES_EMPTY_MESSAGE)
                        }
                        InvoiceDirection::Received => {
                            (keys::RECEIVED_EMPTY_TITLE, keys::RECEIVED_EMPTY_MESSAGE)
                        }
                    };
                    widgets::empty_state(ui, &p, icons::DOCUMENT, &t(title), &t(message));
                }
                return;
            }

            let start = self.invoice_page * Self::PAGE_SIZE;
            let end = (start + Self::PAGE_SIZE).min(self.invoice_results.len());
            let display_code = self.settings.currency_code.clone();
            let client_column = (ui.available_width() - FIXED_COLUMNS).clamp(200.0, 460.0);
            egui::ScrollArea::horizontal()
                .id_salt(ids::INVOICE_TABLE_SCROLL)
                .show(ui, |ui| {
                    egui::Grid::new(ids::INVOICE_TABLE)
                        .num_columns(7)
                        .striped(true)
                        .spacing([18.0, 12.0])
                        .min_col_width(40.0)
                        .show(ui, |ui| {
                            let mut all = master == MasterState::All;
                            if ui
                                .add(
                                    egui::Checkbox::without_text(&mut all)
                                        .indeterminate(master == MasterState::Partial),
                                )
                                .on_hover_text(t(keys::INVOICES_SELECT_ALL))
                                .clicked()
                            {
                                action = Some(RowAction::SelectAll);
                            }
                            widgets::th(ui, &p, &t(keys::COL_DATE));
                            widgets::th(ui, &p, &t(keys::COL_NUMBER));
                            widgets::th(ui, &p, &labels::counterparty(direction));
                            widgets::th(ui, &p, &t(keys::COL_STATUS));
                            widgets::right_cell(
                                ui,
                                AMOUNT_COLUMN,
                                16.0,
                                RichText::new(t(keys::COL_TOTAL).to_uppercase())
                                    .size(11.5)
                                    .strong()
                                    .color(p.text_faint),
                            );
                            ui.label(String::new());
                            ui.end_row();

                            for invoice in &self.invoice_results[start..end] {
                                let id = invoice.id.unwrap_or_default();
                                let mut checked = self.invoice_selection.is_selected(id);
                                if ui
                                    .add(egui::Checkbox::without_text(&mut checked))
                                    .on_hover_text(t(keys::INVOICES_SELECT_ROW))
                                    .clicked()
                                {
                                    action = Some(RowAction::Select(id));
                                }
                                ui.label(
                                    RichText::new(format::display_date(&invoice.date))
                                        .color(p.text_muted),
                                );
                                ui.vertical(|ui| {
                                    if ui
                                        .link(RichText::new(&invoice.invoice_number).strong())
                                        .on_hover_text(t(keys::ACTION_VIEW_DETAIL))
                                        .clicked()
                                    {
                                        action = Some(RowAction::View(id));
                                    }
                                    if let Some(reference) = labels::list_number_note(invoice) {
                                        ui.label(
                                            RichText::new(reference).size(11.0).color(p.text_muted),
                                        );
                                    }
                                });
                                ui.vertical(|ui| {
                                    ui.set_width(client_column);
                                    match self.client(invoice.client_id) {
                                        Some(c) => {
                                            ui.add(
                                                egui::Label::new(RichText::new(&c.name).strong())
                                                    .truncate(),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} {}",
                                                    c.document_type, c.document_number
                                                ))
                                                .size(12.0)
                                                .color(p.text_muted),
                                            );
                                        }
                                        None => {
                                            ui.label(
                                                RichText::new(t_with(
                                                    keys::CLIENT_FALLBACK,
                                                    &[(keys::P_ID, &invoice.client_id.to_string())],
                                                ))
                                                .color(p.text_muted),
                                            );
                                        }
                                    }
                                });
                                ui.horizontal(|ui| {
                                    widgets::invoice_status_badge(
                                        ui,
                                        &p,
                                        invoice.direction,
                                        invoice.status,
                                    );
                                    if self.invoice_status(invoice) == Status::Unsaved {
                                        widgets::status_badge(ui, &p, Status::Unsaved);
                                    }
                                });
                                ui.vertical(|ui| {
                                    widgets::right_cell(
                                        ui,
                                        AMOUNT_COLUMN,
                                        18.0,
                                        RichText::new(Self::invoice_money(
                                            invoice,
                                            invoice.total(),
                                        ))
                                        .strong(),
                                    );
                                    if let Some(total) =
                                        invoice.total_in(&display_code).filter(|_| {
                                            !invoice
                                                .currency_code
                                                .eq_ignore_ascii_case(&display_code)
                                        })
                                    {
                                        widgets::right_cell(
                                            ui,
                                            AMOUNT_COLUMN,
                                            14.0,
                                            RichText::new(format!("≈ {}", self.money(total)))
                                                .size(12.0)
                                                .color(p.text_muted),
                                        );
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if ui
                                        .add(widgets::secondary_button(&p, &t(keys::ACTION_VIEW)))
                                        .on_hover_text(t(keys::ACTION_VIEW_INVOICE))
                                        .clicked()
                                    {
                                        action = Some(RowAction::View(id));
                                    }
                                    ui.menu_button(
                                        RichText::new(icons::MORE).size(16.0).strong(),
                                        |ui| {
                                            ui.set_min_width(190.0);
                                            if ui
                                                .button(icons::with_icon(
                                                    icons::DOWNLOAD,
                                                    &t(keys::ACTION_DOWNLOAD),
                                                ))
                                                .clicked()
                                            {
                                                action = Some(RowAction::DownloadPdf(Box::new(
                                                    invoice.clone(),
                                                )));
                                                ui.close();
                                            }
                                            if writable {
                                                ui.menu_button(
                                                    t(keys::INVOICE_STATUS_CHANGE),
                                                    |ui| {
                                                        if let Some(status) =
                                                            widgets::invoice_status_choices(
                                                                ui,
                                                                invoice.direction,
                                                                invoice.status,
                                                            )
                                                        {
                                                            action = Some(RowAction::SetStatus(
                                                                id, status,
                                                            ));
                                                        }
                                                    },
                                                );
                                                if ui
                                                    .button(icons::with_icon(
                                                        icons::EDIT,
                                                        &t(keys::ACTION_EDIT),
                                                    ))
                                                    .clicked()
                                                {
                                                    action = Some(RowAction::Edit(id));
                                                    ui.close();
                                                }
                                                ui.separator();
                                                if ui
                                                    .button(
                                                        RichText::new(icons::with_icon(
                                                            icons::DELETE,
                                                            &t(keys::ACTION_DELETE),
                                                        ))
                                                        .color(p.danger),
                                                    )
                                                    .clicked()
                                                {
                                                    action = Some(RowAction::Delete(
                                                        id,
                                                        invoice.invoice_number.clone(),
                                                    ));
                                                    ui.close();
                                                }
                                            }
                                        },
                                    )
                                    .response
                                    .on_hover_text(t(keys::ACTION_MORE));
                                });
                                ui.end_row();
                            }
                        });
                });

            if self.invoice_results.len() > Self::PAGE_SIZE {
                ui.separator();
                self.invoice_page = widgets::pagination(
                    ui,
                    &p,
                    self.invoice_page,
                    Self::PAGE_SIZE,
                    self.invoice_results.len(),
                );
            }
        });

        match action {
            Some(RowAction::Select(id)) => self.invoice_selection.toggle(id),
            Some(RowAction::SelectAll) => self.invoice_selection.toggle_all(),
            Some(RowAction::SetStatus(id, status)) => self.set_invoice_status(id, status),
            Some(RowAction::View(id)) => self.open_detail(id),
            Some(RowAction::DownloadPdf(invoice)) => self.download_invoice_pdf(&invoice),
            Some(RowAction::Edit(id)) => self.edit_invoice(id),
            Some(RowAction::Delete(id, number)) => self.ask_delete_invoice(id, &number),
            None => {}
        }
    }

    pub(crate) fn invoice_status(&self, invoice: &Invoice) -> Status {
        if invoice.id.is_some() && self.editor.invoice.id == invoice.id && self.editor.is_dirty() {
            Status::Unsaved
        } else {
            Status::saved(invoice.direction)
        }
    }

    pub(crate) fn detail_modal(&mut self, ctx: &egui::Context) {
        let Some(detail) = &self.detail else { return };
        let p = self.palette;
        let invoice = detail.invoice.clone();
        let attachments = detail.attachments.clone();
        let client = self.client(invoice.client_id).cloned();
        let status = self.invoice_status(&invoice);
        let mut close = false;
        let mut download_pdf = false;
        let mut edit = false;
        let mut delete = false;
        let mut new_status = None;
        let mut open_file: Option<Attachment> = None;
        let writable = self.can_write();
        let width = (ctx.screen_rect().width() - 80.0).clamp(560.0, 820.0);
        let sheet_height = (ctx.screen_rect().height() - 260.0).max(240.0);

        let modal = egui::Modal::new(egui::Id::new(ids::INVOICE_DETAIL))
            .frame(widgets::card(&p).inner_margin(Margin::same(20)))
            .show(ctx, |ui| {
                ui.set_width(width);
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.label(
                            RichText::new(labels::invoice_edit_title(
                                invoice.direction,
                                &invoice.invoice_number,
                            ))
                            .size(20.0)
                            .strong(),
                        );
                        widgets::invoice_status_badge(ui, &p, invoice.direction, invoice.status);
                        if status == Status::Unsaved {
                            widgets::status_badge(ui, &p, status);
                        }
                    },
                    |ui| {
                        if widgets::icon_button(ui, &p, icons::CLOSE, &t(keys::ACTION_CLOSE))
                            .clicked()
                        {
                            close = true;
                        }
                        ui.add_space(SPACE_SM);
                        download_pdf = ui
                            .add(widgets::primary_button(
                                &p,
                                &icons::with_icon(icons::DOWNLOAD, &t(keys::ACTION_DOWNLOAD)),
                            ))
                            .clicked();
                        if writable {
                            edit = ui
                                .add(widgets::secondary_button(
                                    &p,
                                    &icons::with_icon(icons::EDIT, &t(keys::ACTION_EDIT)),
                                ))
                                .clicked();
                            delete = widgets::danger_icon_button(
                                ui,
                                &p,
                                icons::DELETE,
                                &t(keys::CONFIRM_DELETE_INVOICE_TITLE),
                            )
                            .clicked();
                            ui.menu_button(t(keys::INVOICE_STATUS_CHANGE), |ui| {
                                if let Some(status) = widgets::invoice_status_choices(
                                    ui,
                                    invoice.direction,
                                    invoice.status,
                                ) {
                                    new_status = Some(status);
                                }
                            });
                        }
                    },
                );
                ui.add_space(SPACE_MD);

                egui::Frame::new()
                    .fill(p.canvas)
                    .corner_radius(egui::CornerRadius::same(RADIUS_LG))
                    .inner_margin(Margin::same(16))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(ids::DETAIL_SHEET_SCROLL)
                            .max_height(sheet_height)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                invoice_sheet(ui, &p, &invoice, client.as_ref(), &self.settings);
                            });
                    });

                if let Some(id) = invoice.id {
                    self.detail_recon_section(ui, id);
                }

                if !attachments.is_empty() {
                    ui.add_space(SPACE_MD);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(t(keys::ATTACHMENTS_TITLE).to_uppercase())
                                .size(11.5)
                                .strong()
                                .color(p.text_faint),
                        );
                        for attachment in &attachments {
                            if ui
                                .link(format!("{} {}", icons::ATTACH, attachment.file_name))
                                .on_hover_text(t(keys::ATTACHMENTS_OPEN))
                                .clicked()
                            {
                                open_file = Some(attachment.clone());
                            }
                        }
                    });
                }
            });

        if modal.should_close() || close {
            self.detail = None;
        }
        if download_pdf {
            self.download_invoice_pdf(&invoice);
        }
        if edit && let Some(id) = invoice.id {
            self.edit_invoice(id);
        }
        if let (Some(status), Some(id)) = (new_status, invoice.id) {
            self.set_invoice_status(id, status);
        }
        if delete && let Some(id) = invoice.id {
            self.ask_delete_invoice(id, &invoice.invoice_number);
        }
        if let Some(attachment) = open_file {
            self.open_attachment(&attachment);
        }
    }
}

fn valid_or_empty(value: &str) -> bool {
    value.trim().is_empty() || format::parse_date(value).is_some()
}
