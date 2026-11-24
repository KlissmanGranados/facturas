use egui::{Margin, RichText, Ui};

use crate::domain::client::DOCUMENT_TYPES;
use crate::domain::{Client, InvoiceFilter};
use crate::i18n::{keys, t, t_with};
use crate::ui::app::{FacturadorApp, View};
use crate::ui::theme::{SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::{icons, ids, labels, widgets};

const DOCUMENT_EXAMPLE: &str = "J-12345678-9";
const PHONE_EXAMPLE: &str = "0414-0000000";

enum RowAction {
    Edit(Client),
    Invoices(String),
    Delete(i64, String),
}

impl FacturadorApp {
    pub(crate) fn clients_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut create = false;
        let writable = self.can_write();
        widgets::page_header(
            ui,
            &p,
            &t(keys::NAV_CLIENTS),
            &t(keys::CLIENTS_SUBTITLE),
            |ui| {
                if writable {
                    create = ui
                        .add(widgets::primary_button(
                            &p,
                            &icons::with_icon(icons::ADD, &t(keys::CLIENTS_NEW)),
                        ))
                        .clicked();
                }
            },
        );
        if create {
            self.open_client_form(None, false);
        }

        let previous = (self.client_query.clone(), self.client_doc_filter.clone());
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(
                egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
                |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(SPACE_MD, SPACE_SM);
                    widgets::text_field(
                        ui,
                        &p,
                        &t(keys::CLIENTS_SEARCH),
                        &mut self.client_query,
                        &t(keys::CLIENTS_SEARCH_HINT),
                        false,
                        340.0,
                    );
                    ui.vertical(|ui| {
                        widgets::field_label(ui, &p, &t(keys::FIELD_DOCUMENT_TYPE), false);
                        let selected = if self.client_doc_filter.is_empty() {
                            t(keys::CLIENTS_ALL_TYPES)
                        } else {
                            labels::document_type(&self.client_doc_filter)
                        };
                        egui::ComboBox::from_id_salt(ids::CLIENT_DOC_FILTER)
                            .width(160.0)
                            .selected_text(selected)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.client_doc_filter,
                                    String::new(),
                                    t(keys::CLIENTS_ALL_TYPES),
                                );
                                for doc in DOCUMENT_TYPES {
                                    ui.selectable_value(
                                        &mut self.client_doc_filter,
                                        doc.to_string(),
                                        labels::document_type(doc),
                                    );
                                }
                            });
                    });
                    if !self.client_query.is_empty() || !self.client_doc_filter.is_empty() {
                        ui.vertical(|ui| {
                            let spacer = ui.text_style_height(&egui::TextStyle::Body)
                                + ui.spacing().item_spacing.y;
                            ui.add_space(spacer);
                            if ui
                                .add(widgets::secondary_button(&p, &t(keys::ACTION_CLEAR)))
                                .clicked()
                            {
                                self.client_query.clear();
                                self.client_doc_filter.clear();
                            }
                        });
                    }
                },
            );
        });
        if previous != (self.client_query.clone(), self.client_doc_filter.clone()) {
            self.client_page = 0;
        }
        ui.add_space(SPACE_LG);

        let needle = self.client_query.trim().to_lowercase();
        let visible: Vec<&Client> = self
            .clients
            .iter()
            .filter(|c| {
                self.client_doc_filter.is_empty() || c.document_type == self.client_doc_filter
            })
            .filter(|c| {
                needle.is_empty()
                    || [&c.name, &c.document_number, &c.email, &c.city, &c.phone]
                        .iter()
                        .any(|field| field.to_lowercase().contains(&needle))
            })
            .collect();
        let total = visible.len();
        let mut action = None;
        let mut new_page = self.client_page;

        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::section_title(ui, &p, &t(keys::CLIENTS_LIST));
                widgets::badge(ui, &total.to_string(), p.accent_hover, p.accent_soft);
            });
            ui.add_space(SPACE_SM);
            if visible.is_empty() {
                if self.clients.is_empty() {
                    widgets::empty_state(
                        ui,
                        &p,
                        icons::PEOPLE,
                        &t(keys::CLIENTS_EMPTY_TITLE),
                        &t(keys::CLIENTS_EMPTY_MESSAGE),
                    );
                } else {
                    widgets::empty_state(
                        ui,
                        &p,
                        icons::NO_RESULTS,
                        &t(keys::EMPTY_NO_RESULTS),
                        &t(keys::CLIENTS_EMPTY_FILTERED),
                    );
                }
                return;
            }

            let page = self
                .client_page
                .min(total.saturating_sub(1) / Self::PAGE_SIZE);
            let start = page * Self::PAGE_SIZE;
            let end = (start + Self::PAGE_SIZE).min(total);
            egui::ScrollArea::horizontal()
                .id_salt(ids::CLIENTS_TABLE_SCROLL)
                .show(ui, |ui| {
                    egui::Grid::new(ids::CLIENTS_TABLE)
                        .num_columns(6)
                        .striped(true)
                        .spacing([14.0, 10.0])
                        .min_col_width(50.0)
                        .show(ui, |ui| {
                            for key in [
                                keys::COL_CLIENT,
                                keys::COL_DOCUMENT,
                                keys::FIELD_PHONE,
                                keys::FIELD_CITY,
                                keys::NAV_INVOICES,
                                keys::COL_ACTIONS,
                            ] {
                                widgets::th(ui, &p, &t(key));
                            }
                            ui.end_row();
                            for client in &visible[start..end] {
                                let id = client.id.unwrap_or_default();
                                let invoices = self.invoice_counts.get(&id).copied().unwrap_or(0);
                                ui.vertical(|ui| {
                                    ui.set_max_width(240.0);
                                    ui.add(
                                        egui::Label::new(RichText::new(&client.name).strong())
                                            .truncate(),
                                    );
                                    if !client.email.is_empty() {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&client.email)
                                                    .size(12.0)
                                                    .color(p.text_muted),
                                            )
                                            .truncate(),
                                        );
                                    }
                                });
                                ui.label(format!(
                                    "{} {}",
                                    labels::document_type(&client.document_type),
                                    client.document_number
                                ));
                                ui.label(RichText::new(dash(&client.phone)).color(p.text_muted));
                                ui.label(RichText::new(dash(&client.city)).color(p.text_muted));
                                ui.label(invoices.to_string());
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if writable
                                        && widgets::icon_button(
                                            ui,
                                            &p,
                                            icons::EDIT,
                                            &t(keys::CLIENTS_EDIT),
                                        )
                                        .clicked()
                                    {
                                        action = Some(RowAction::Edit((*client).clone()));
                                    }
                                    if widgets::icon_button(
                                        ui,
                                        &p,
                                        icons::DOCUMENT,
                                        &t(keys::CLIENTS_SEE_INVOICES),
                                    )
                                    .clicked()
                                    {
                                        action = Some(RowAction::Invoices(
                                            client.document_number.clone(),
                                        ));
                                    }
                                    if writable {
                                        let delete = ui.add_enabled_ui(invoices == 0, |ui| {
                                            widgets::danger_icon_button(
                                                ui,
                                                &p,
                                                icons::DELETE,
                                                &t(keys::CONFIRM_DELETE_CLIENT_TITLE),
                                            )
                                        });
                                        let delete = delete.inner.on_disabled_hover_text(t(
                                            keys::CLIENTS_DELETE_BLOCKED,
                                        ));
                                        if delete.clicked() {
                                            action =
                                                Some(RowAction::Delete(id, client.name.clone()));
                                        }
                                    }
                                });
                                ui.end_row();
                            }
                        });
                });
            if total > Self::PAGE_SIZE {
                ui.separator();
                new_page = widgets::pagination(ui, &p, page, Self::PAGE_SIZE, total);
            }
        });
        self.client_page = new_page;

        match action {
            Some(RowAction::Edit(client)) => self.open_client_form(Some(client), false),
            Some(RowAction::Invoices(document)) => {
                self.invoice_filter = InvoiceFilter {
                    client_document: document,
                    ..InvoiceFilter::default()
                };
                self.invoice_page = 0;
                self.run_invoice_search();
                self.navigate(View::Invoices);
            }
            Some(RowAction::Delete(id, name)) => self.ask_delete_client(id, &name),
            None => {}
        }
    }

    pub(crate) fn client_form_modal(&mut self, ctx: &egui::Context) {
        let Some(form) = self.client_form.as_mut() else {
            return;
        };
        let p = self.palette;
        let editing = form.client.id.is_some();
        let mut save = false;
        let mut cancel = false;

        let modal = egui::Modal::new(egui::Id::new(ids::CLIENT_FORM))
            .frame(widgets::card(&p).inner_margin(Margin::same(28)))
            .show(ctx, |ui| {
                ui.set_width(560.0);
                ui.label(
                    RichText::new(t(if editing {
                        keys::CLIENTS_EDIT
                    } else {
                        keys::CLIENTS_NEW
                    }))
                    .size(20.0)
                    .strong(),
                );
                ui.label(
                    RichText::new(t(keys::FORM_REQUIRED_HINT))
                        .size(12.5)
                        .color(p.text_muted),
                );
                ui.add_space(SPACE_MD);

                let full = 560.0;
                let half = (full - SPACE_MD) / 2.0;
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                let c = &mut form.client;

                let name = widgets::text_field(
                    ui,
                    &p,
                    &t(keys::FIELD_NAME),
                    &mut c.name,
                    &t(keys::CLIENTS_NAME_HINT),
                    true,
                    full,
                );
                if !editing
                    && c.name.is_empty()
                    && !name.has_focus()
                    && ui.memory(|m| m.focused().is_none())
                {
                    name.request_focus();
                }
                ui.add_space(SPACE_SM);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = SPACE_MD;
                    ui.vertical(|ui| {
                        ui.set_width(half);
                        widgets::field_label(ui, &p, &t(keys::FIELD_DOCUMENT_TYPE), true);
                        egui::ComboBox::from_id_salt(ids::CLIENT_FORM_DOC_TYPE)
                            .width(half)
                            .selected_text(labels::document_type(&c.document_type))
                            .show_ui(ui, |ui| {
                                for doc in DOCUMENT_TYPES {
                                    ui.selectable_value(
                                        &mut c.document_type,
                                        doc.to_string(),
                                        labels::document_type(doc),
                                    );
                                }
                            });
                    });
                    widgets::text_field(
                        ui,
                        &p,
                        &t(keys::FIELD_DOCUMENT_NUMBER),
                        &mut c.document_number,
                        &t_with(keys::HINT_EXAMPLE, &[(keys::P_VALUE, DOCUMENT_EXAMPLE)]),
                        true,
                        half,
                    );
                });
                ui.add_space(SPACE_SM);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = SPACE_MD;
                    widgets::text_field(
                        ui,
                        &p,
                        &t(keys::FIELD_EMAIL),
                        &mut c.email,
                        &t(keys::CLIENTS_EMAIL_HINT),
                        false,
                        half,
                    );
                    widgets::text_field(
                        ui,
                        &p,
                        &t(keys::FIELD_PHONE),
                        &mut c.phone,
                        PHONE_EXAMPLE,
                        false,
                        half,
                    );
                });
                ui.add_space(SPACE_SM);
                widgets::text_field(
                    ui,
                    &p,
                    &t(keys::FIELD_ADDRESS),
                    &mut c.address,
                    &t(keys::CLIENTS_ADDRESS_HINT),
                    false,
                    full,
                );
                ui.add_space(SPACE_SM);
                widgets::text_field(
                    ui,
                    &p,
                    &t(keys::FIELD_CITY),
                    &mut c.city,
                    &t(keys::CLIENTS_CITY_HINT),
                    false,
                    half,
                );

                if let Some(error) = &form.error {
                    ui.add_space(SPACE_MD);
                    widgets::inline_alert(ui, &p, error);
                }
                ui.add_space(SPACE_LG);
                ui.horizontal(|ui| {
                    save = ui
                        .add(widgets::primary_button(
                            &p,
                            &icons::with_icon(icons::SAVE, &t(keys::CLIENTS_SAVE)),
                        ))
                        .clicked()
                        || enter;
                    cancel = ui
                        .add(widgets::secondary_button(&p, &t(keys::ACTION_CANCEL)))
                        .clicked();
                });
            });

        if cancel || (modal.should_close() && !save) {
            self.client_form = None;
            return;
        }
        if !save {
            return;
        }

        let Some(account) = self.account() else {
            return;
        };
        let Some(form) = self.client_form.as_mut() else {
            return;
        };
        let result = if editing {
            self.client_service.update(&account, &mut form.client)
        } else {
            self.client_service.create(&account, &mut form.client)
        };
        match result {
            Ok(()) => {
                let name = form.client.name.clone();
                let id = form.client.id;
                let from_editor = form.from_editor;
                self.client_form = None;
                self.reload();
                if from_editor && let Some(id) = id {
                    self.editor.invoice.client_id = id;
                }
                self.toast_ok(t_with(
                    if editing {
                        keys::TOAST_CLIENT_UPDATED
                    } else {
                        keys::TOAST_CLIENT_CREATED
                    },
                    &[(keys::P_NAME, &name)],
                ));
            }
            Err(error) => {
                if let Some(text) = self.fail(error)
                    && let Some(form) = self.client_form.as_mut()
                {
                    form.error = Some(text);
                }
            }
        }
    }
}

fn dash(value: &str) -> &str {
    if value.trim().is_empty() {
        icons::EMPTY_CELL
    } else {
        value
    }
}
