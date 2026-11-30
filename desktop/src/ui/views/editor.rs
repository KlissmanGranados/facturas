use std::path::PathBuf;

use egui::{Button, CornerRadius, DragValue, Frame, Margin, RichText, Stroke, Ui, Vec2};

use std::time::Duration;

use crate::domain::format;
use crate::domain::invoice::billable_items;
use crate::domain::{
    AmountsIn, Attachment, Invoice, InvoiceItem, PRESET_CURRENCIES, Tax, Withholding,
};
use crate::i18n::{keys, t, t_with};
use crate::ui::app::{EditorPane, FacturadorApp, View, error_text};
use crate::ui::date_field::date_field;
use crate::ui::document::invoice_sheet;
use crate::ui::theme::{Palette, RADIUS_LG, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS};
use crate::ui::widgets::{self, Status};
use crate::ui::{icons, ids, labels};

const RATE_AGE_REPAINT: Duration = Duration::from_secs(30);

const NUMBER_HINT: &str = "000001";
const LIST_SEPARATOR: &str = "  ·  ";

enum AttachmentAction {
    OpenStored(Attachment),
    OpenPending(PathBuf),
    RemoveStored(usize),
    RemovePending(usize),
}

const TWO_PANE_MIN_WIDTH: f32 = 1164.0;

impl FacturadorApp {
    pub(crate) fn editor_status(&self) -> Status {
        if !self.editor.is_editing() {
            Status::Draft
        } else if self.editor.is_dirty() {
            Status::Unsaved
        } else {
            Status::saved(self.editor.invoice.direction)
        }
    }

    pub(crate) fn editor_document(&self) -> Invoice {
        let mut items = billable_items(&self.editor.items);
        self.editor.invoice.reprice_from_base(&mut items);
        Invoice {
            items,
            ..self.editor.invoice.clone()
        }
    }

    pub(crate) fn editor_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        // Base mode: the prices on screen are always round(base * rate).
        self.editor
            .invoice
            .reprice_from_base(&mut self.editor.items);
        let editing = self.editor.is_editing();
        let received = self.editor.invoice.direction.is_received();
        let title = if editing {
            labels::invoice_edit_title(
                self.editor.invoice.direction,
                &self.editor.invoice.invoice_number,
            )
        } else if received {
            t(keys::EDITOR_TITLE_NEW_RECEIVED)
        } else {
            t(keys::EDITOR_TITLE_NEW)
        };
        let subtitle = t(if self.editor.is_dirty() {
            keys::EDITOR_SUBTITLE_DIRTY
        } else if editing {
            keys::EDITOR_SUBTITLE_CLEAN
        } else if received {
            keys::EDITOR_SUBTITLE_NEW_RECEIVED
        } else {
            keys::EDITOR_SUBTITLE_NEW
        });
        let two_panes = ui.available_width() >= TWO_PANE_MIN_WIDTH;

        let base_conflict = self.editor.invoice.base_currency_conflict();
        let blocked = !self.editor.invoice.unconvertible_withholdings().is_empty()
            || !self.editor.invoice.withholdings_missing_tax().is_empty()
            || base_conflict;
        let mut save = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S));
        save &= !blocked;
        let mut cancel = false;
        let mut pane = self.editor_pane;
        widgets::page_header_with_status(
            ui,
            &p,
            &title,
            Some(self.editor_status()),
            &subtitle,
            |ui| {
                save |= ui
                    .add_enabled(!blocked, widgets::primary_button(&p, &t(keys::EDITOR_SAVE)))
                    .on_hover_text(
                        match (
                            self.editor.invoice.unconvertible_withholdings().first(),
                            self.editor.invoice.withholdings_missing_tax().first(),
                        ) {
                            (Some(w), _) => labels::subtrahend_unavailable_message(w),
                            (None, Some(w)) => labels::tax_unresolved_message(w),
                            (None, None) if base_conflict => t(keys::EDITOR_BASE_CURRENCY_SAME),
                            (None, None) => t(keys::EDITOR_SAVE_SHORTCUT),
                        },
                    )
                    .clicked();
                cancel = ui
                    .add(widgets::secondary_button(&p, &t(keys::ACTION_CANCEL)))
                    .clicked();
                if !two_panes {
                    ui.add_space(SPACE_SM);
                    widgets::segmented(
                        ui,
                        &p,
                        &mut pane,
                        &[
                            (EditorPane::Edit, t(keys::EDITOR_PANE_EDIT).as_str()),
                            (EditorPane::Preview, t(keys::EDITOR_PANE_PREVIEW).as_str()),
                        ],
                    );
                }
            },
        );
        self.editor_pane = pane;

        if let Some(error) = self.editor.error.clone() {
            widgets::inline_alert(ui, &p, &error);
            ui.add_space(SPACE_MD);
        }

        if two_panes {
            ui.spacing_mut().item_spacing.x = SPACE_LG;
            ui.columns(2, |columns| {
                columns[0].spacing_mut().item_spacing.x = SPACE_SM;
                columns[1].spacing_mut().item_spacing.x = SPACE_SM;
                self.editor_form_pane(&mut columns[0]);
                self.editor_preview_pane(&mut columns[1]);
            });
        } else {
            match self.editor_pane {
                EditorPane::Edit => self.editor_form_pane(ui),
                EditorPane::Preview => self.editor_preview_pane(ui),
            }
        }

        if save {
            self.save_invoice();
        } else if cancel {
            self.cancel_editor();
        }
    }

    fn editor_form_pane(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical()
            .id_salt(ids::EDITOR_FORM_SCROLL)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width() - 10.0);
                self.editor_client_card(ui);
                ui.add_space(SPACE_MD);
                self.editor_details_card(ui);
                ui.add_space(SPACE_MD);
                self.editor_items_card(ui);
                ui.add_space(SPACE_MD);
                self.editor_taxes_card(ui);
                ui.add_space(SPACE_MD);
                self.editor_withholdings_card(ui);
                ui.add_space(SPACE_MD);
                self.editor_extras_card(ui);
                ui.add_space(SPACE_MD);
                self.editor_recon_card(ui);
                ui.add_space(SPACE_MD);
            });
    }

    fn editor_preview_pane(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let document = self.editor_document();
        let client = self.client(document.client_id).cloned();
        Frame::new()
            .fill(p.canvas)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(RADIUS_LG))
            .inner_margin(Margin::same(20))
            .show(ui, |ui| {
                ui.set_min_height(ui.available_height());
                egui::ScrollArea::vertical()
                    .id_salt(ids::EDITOR_PREVIEW_SCROLL)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(t(keys::EDITOR_PANE_PREVIEW))
                                    .strong()
                                    .color(p.text_muted),
                            );
                            ui.label(
                                RichText::new(t(keys::EDITOR_PREVIEW_HINT))
                                    .size(12.5)
                                    .color(p.text_faint),
                            );
                        });
                        ui.add_space(SPACE_SM);
                        invoice_sheet(ui, &p, &document, client.as_ref(), &self.settings);
                        ui.add_space(SPACE_SM);
                    });
            });
    }

    fn editor_client_card(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut new_client = false;
        let received = self.editor.invoice.direction.is_received();
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (title, new_label, new_tip) = if received {
                (
                    keys::COUNTERPARTY_SUPPLIER,
                    keys::EDITOR_NEW_SUPPLIER,
                    keys::EDITOR_NEW_SUPPLIER_TIP,
                )
            } else {
                (
                    keys::SHEET_BILL_TO,
                    keys::CLIENTS_NEW,
                    keys::EDITOR_NEW_CLIENT_TIP,
                )
            };
            egui::Sides::new().show(
                ui,
                |ui| widgets::section_title(ui, &p, &t(title)),
                |ui| {
                    new_client = ui
                        .link(format!("{} {}", icons::ADD, t(new_label)))
                        .on_hover_text(t(new_tip))
                        .clicked();
                },
            );
            let width = ui.available_width();
            self.client_picker(ui, width - 24.0);
            if let Some(c) = self.client(self.editor.invoice.client_id) {
                let contact: Vec<&str> = [c.email.as_str(), c.phone.as_str(), c.city.as_str()]
                    .into_iter()
                    .filter(|s| !s.trim().is_empty())
                    .collect();
                if !contact.is_empty() {
                    ui.label(
                        RichText::new(contact.join(LIST_SEPARATOR))
                            .size(12.5)
                            .color(p.text_muted),
                    );
                }
            }
        });
        if new_client {
            self.open_client_form(None, true);
        }
    }

    fn editor_details_card(&mut self, ui: &mut Ui) {
        let p = self.palette;
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &p, &t(keys::EDITOR_DETAILS));
            ui.add_space(SPACE_XS);
            let field = ((ui.available_width() - 2.0 * SPACE_MD) / 3.0 - 6.0).clamp(140.0, 220.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(SPACE_MD, SPACE_MD);

                ui.vertical(|ui| {
                    ui.set_width(field);
                    widgets::field_label(ui, &p, &t(keys::FIELD_INVOICE_NUMBER), true);
                    // The server assigns the number of every note.
                    let mut shown = self.editor.invoice.invoice_number.as_str();
                    ui.add(
                        egui::TextEdit::singleline(&mut shown)
                            .hint_text(NUMBER_HINT)
                            .desired_width(field - 20.0)
                            .margin(Margin::symmetric(10, 7)),
                    );
                    if !self.editor.is_editing() {
                        ui.label(
                            RichText::new(t(keys::EDITOR_NUMBER_ASSIGNED_HINT))
                                .size(11.5)
                                .color(p.text_muted),
                        );
                    }
                });

                if self.editor.invoice.direction.has_supplier_reference() {
                    ui.vertical(|ui| {
                        ui.set_width(field);
                        widgets::field_label(ui, &p, &t(keys::FIELD_SUPPLIER_REFERENCE), true);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.editor.invoice.supplier_reference)
                                .hint_text(t(keys::EDITOR_SUPPLIER_REFERENCE_HINT))
                                .desired_width(field - 20.0)
                                .margin(Margin::symmetric(10, 7)),
                        );
                    });
                }

                if self.editor.invoice.direction.has_fiscal_choice() {
                    ui.vertical(|ui| {
                        ui.set_width(field);
                        widgets::field_label(ui, &p, &t(keys::EDITOR_FISCAL_KIND), false);
                        if self.editor.is_editing() {
                            ui.label(RichText::new(labels::fiscal_kind(
                                self.editor.invoice.fiscal,
                            )));
                        } else {
                            ui.horizontal(|ui| {
                                for fiscal in [true, false] {
                                    let selected = self.editor.invoice.fiscal == fiscal;
                                    if ui
                                        .selectable_label(selected, labels::fiscal_kind(fiscal))
                                        .clicked()
                                    {
                                        self.set_editor_fiscal(fiscal);
                                    }
                                }
                            });
                        }
                    });
                }

                ui.vertical(|ui| {
                    ui.set_width(field);
                    widgets::field_label(ui, &p, &t(keys::SHEET_ISSUE_DATE), true);
                    date_field(
                        ui,
                        &p,
                        ids::EDITOR_DATE,
                        &mut self.editor.invoice.date,
                        false,
                        field,
                    );
                });
            });
            ui.add_space(SPACE_SM);
            self.amounts_in_block(ui, field - 20.0);
            if self.editor.invoice.needs_exchange_rate() {
                ui.add_space(SPACE_SM);
                self.exchange_rate_row(ui);
            }
        });
    }

    /// "¿En qué moneda fijas los montos?": the mode radio and the two
    /// currency pickers (the note's final currency and the base/reference).
    fn amounts_in_block(&mut self, ui: &mut Ui, width: f32) {
        let p = self.palette;
        widgets::field_label(ui, &p, &t(keys::EDITOR_AMOUNTS_IN), true);
        ui.horizontal(|ui| {
            for (mode, key) in [
                (AmountsIn::Invoice, keys::EDITOR_AMOUNTS_IN_INVOICE),
                (AmountsIn::Base, keys::EDITOR_AMOUNTS_IN_BASE),
            ] {
                if ui
                    .radio(self.editor.invoice.amounts_in == mode, t(key))
                    .clicked()
                {
                    self.editor
                        .invoice
                        .set_amounts_in(mode, &mut self.editor.items);
                }
            }
        });
        let base_mode = self.editor.invoice.amounts_in.is_base();
        ui.add_space(SPACE_XS);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE_MD;
            ui.vertical(|ui| {
                widgets::field_label(ui, &p, &t(keys::EDITOR_NOTE_CURRENCY), true);
                self.currency_picker(ui, width, false);
            });
            ui.vertical(|ui| {
                let label = if base_mode {
                    keys::EDITOR_BASE_CURRENCY
                } else {
                    keys::EDITOR_REFERENCE_CURRENCY
                };
                widgets::field_label(ui, &p, &t(label), true);
                self.currency_picker(ui, width, true);
            });
        });
        if self.editor.invoice.base_currency_conflict() {
            ui.add(
                egui::Label::new(
                    RichText::new(t(keys::EDITOR_BASE_CURRENCY_SAME))
                        .size(12.5)
                        .color(p.danger),
                )
                .wrap(),
            );
        }
    }

    /// Picker of the note's currency, or of the base/reference one when
    /// `base` is set. Either change asks for the rate of the new pair.
    fn currency_picker(&mut self, ui: &mut Ui, width: f32, base: bool) {
        let rate_code = self.editor.invoice.rate_currency_code.clone();
        let mut options: Vec<(String, String, String)> = PRESET_CURRENCIES
            .iter()
            .map(|(c, s)| (c.to_string(), s.to_string(), labels::currency_name(c)))
            .collect();
        for (code, symbol) in [
            (
                rate_code.clone(),
                self.editor.invoice.rate_currency_symbol.clone(),
            ),
            (
                self.settings.currency_code.clone(),
                self.settings.currency_symbol.clone(),
            ),
            (
                self.editor.invoice.currency_code.clone(),
                self.editor.invoice.currency_symbol.clone(),
            ),
        ] {
            if !options
                .iter()
                .any(|(c, _, _)| c.eq_ignore_ascii_case(&code))
            {
                options.push((code.clone(), symbol, code));
            }
        }

        let (current, current_symbol) = if base {
            (
                rate_code.clone(),
                self.editor.invoice.rate_currency_symbol.clone(),
            )
        } else {
            (
                self.editor.invoice.currency_code.clone(),
                self.editor.invoice.currency_symbol.clone(),
            )
        };
        let mut picked = None;
        egui::ComboBox::from_id_salt((ids::EDITOR_CURRENCY, base))
            .width(width)
            .selected_text(format!("{current_symbol}  {current}"))
            .show_ui(ui, |ui| {
                for (code, symbol, name) in &options {
                    let label = format!("{symbol}  {code} — {name}");
                    let label = if !base && code.eq_ignore_ascii_case(&rate_code) {
                        format!("{label} · {}", t(keys::EDITOR_RATE_REFERENCE))
                    } else {
                        label
                    };
                    if ui
                        .selectable_label(code.eq_ignore_ascii_case(&current), label)
                        .clicked()
                    {
                        picked = Some((code.clone(), symbol.clone()));
                    }
                }
            });

        if let Some((code, symbol)) = picked
            && !code.eq_ignore_ascii_case(&current)
        {
            // Synchronous like every other request of the app; stale answers
            // cannot arrive, and the editor was just changed by the user.
            let (invoice_code, rate_code) = if base {
                (self.editor.invoice.currency_code.clone(), code.clone())
            } else {
                (code.clone(), rate_code)
            };
            let fill = self
                .invoice_service
                .rate_for_currency(&invoice_code, &rate_code);
            self.editor.apply_rate_fill(fill);
            if base {
                self.editor.invoice.rate_currency_code = code;
                self.editor.invoice.rate_currency_symbol = symbol;
            } else {
                self.editor.invoice.currency_code = code;
                self.editor.invoice.currency_symbol = symbol;
            }
        }
    }

    fn exchange_rate_row(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let code = self.editor.invoice.currency_code.clone();
        let base = self.editor.invoice.rate_currency_code.clone();
        widgets::field_label(ui, &p, &t(keys::SHEET_EXCHANGE_RATE), true);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("1 {base} =")).strong());
            ui.add_sized(
                [150.0, 32.0],
                DragValue::new(&mut self.editor.invoice.exchange_rate)
                    .speed(0.01)
                    .range(0.0..=1_000_000_000.0)
                    .min_decimals(2)
                    .max_decimals(4),
            );
            ui.label(RichText::new(&code).strong());
        });
        if let Some(suggestion) = self.editor.shown_suggestion() {
            let source = t_with(
                keys::EDITOR_RATE_SOURCE,
                &[
                    (keys::P_SOURCE, &suggestion.source),
                    (
                        keys::P_TIME,
                        &format::display_local_timestamp(&suggestion.fetched_at),
                    ),
                ],
            );
            ui.add(egui::Label::new(RichText::new(source).size(12.5).color(p.text_muted)).wrap());
            if let Some(age) = self.editor.shown_rate_age_seconds() {
                ui.add(
                    egui::Label::new(
                        RichText::new(labels::rate_age_label(age))
                            .size(12.5)
                            .color(p.text_muted),
                    )
                    .wrap(),
                );
                // Keep the label live without user input.
                ui.ctx().request_repaint_after(RATE_AGE_REPAINT);
            }
            if suggestion.stale {
                ui.add(
                    egui::Label::new(
                        RichText::new(t(keys::EDITOR_RATE_STALE))
                            .size(12.5)
                            .color(p.warning),
                    )
                    .wrap(),
                );
            }
            ui.add(
                egui::Label::new(
                    RichText::new(t(keys::EDITOR_RATE_SUGGESTED))
                        .size(12.5)
                        .color(p.text_muted),
                )
                .wrap(),
            );
            return;
        }
        let (hint, color) = if self.editor.invoice.exchange_rate > 0.0 {
            (
                t_with(keys::EDITOR_RATE_HINT, &[(keys::P_CODE, &base)]),
                p.text_muted,
            )
        } else if self.editor.rate_unavailable {
            (t(keys::EDITOR_RATE_UNAVAILABLE), p.danger)
        } else {
            (t(keys::EDITOR_RATE_MISSING), p.danger)
        };
        ui.add(egui::Label::new(RichText::new(hint).size(12.5).color(color)).wrap());
    }

    fn editor_taxes_card(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut manage = false;
        let mut removed_tax: Option<usize> = None;
        let subtotal = self.editor_document().subtotal();
        let symbol = self.editor.invoice.currency_symbol.clone();
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Sides::new().show(
                ui,
                |ui| widgets::section_title(ui, &p, &t(keys::NAV_TAXES)),
                |ui| manage = ui.link(t(keys::EDITOR_MANAGE_TAXES)).clicked(),
            );
            let applied = &mut self.editor.invoice.taxes;
            let active: Vec<&Tax> = self.taxes.iter().filter(|t| t.active).collect();
            if active.is_empty() && applied.is_empty() {
                ui.label(RichText::new(t(keys::EDITOR_NO_TAXES)).color(p.text_muted));
                return;
            }
            ui.label(
                RichText::new(t(keys::EDITOR_TAXES_HINT))
                    .size(12.5)
                    .color(p.text_muted),
            );
            ui.add_space(SPACE_SM);
            ui.with_layout(
                egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
                |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(SPACE_LG, SPACE_SM);
                    for tax in &active {
                        let position = applied.iter().position(|a| a.tax_id == tax.id);
                        let mut on = position.is_some();
                        let rate = position.map(|i| applied[i].rate).unwrap_or(tax.rate);
                        let amount = crate::domain::format::money(
                            crate::domain::InvoiceTax {
                                rate,
                                ..tax.to_invoice_tax()
                            }
                            .amount(subtotal),
                            &symbol,
                        );
                        let label = format!(
                            "{} ({})  ·  {amount}",
                            tax.name,
                            crate::domain::format::percent(rate)
                        );
                        let response = ui.checkbox(&mut on, label);
                        if position.is_some() && (rate - tax.rate).abs() > f64::EPSILON {
                            response.clone().on_hover_text(t_with(
                                keys::EDITOR_TAX_RATE_CHANGED,
                                &[
                                    (keys::P_RATE, &crate::domain::format::percent(rate)),
                                    (keys::P_CATALOG, &crate::domain::format::percent(tax.rate)),
                                ],
                            ));
                        }
                        if response.changed() {
                            match position {
                                Some(i) => removed_tax = Some(i),
                                None => crate::domain::push_tax(applied, tax.to_invoice_tax()),
                            }
                        }
                    }
                    let mut remove = None;
                    for (i, tax) in applied.iter().enumerate() {
                        let in_catalog =
                            active.iter().any(|t| t.id.is_some() && t.id == tax.tax_id);
                        if in_catalog {
                            continue;
                        }
                        let mut on = true;
                        let label = format!(
                            "{} ({})  ·  {}",
                            tax.name,
                            crate::domain::format::percent(tax.rate),
                            crate::domain::format::money(tax.amount(subtotal), &symbol)
                        );
                        if ui
                            .checkbox(&mut on, label)
                            .on_hover_text(t(keys::EDITOR_TAX_INACTIVE))
                            .changed()
                        {
                            remove = Some(i);
                        }
                    }
                    if remove.is_some() {
                        removed_tax = remove;
                    }
                },
            );
        });
        if let Some(i) = removed_tax {
            let dropped = self.editor.invoice.remove_tax_line(i);
            if !dropped.is_empty() {
                let names: Vec<String> = dropped
                    .iter()
                    .map(|w| crate::domain::prefixed_name(&w.name))
                    .collect();
                self.toast_ok(t_with(
                    keys::EDITOR_TAX_REMOVED_WITHHOLDINGS,
                    &[(keys::P_NAME, &names.join(", "))],
                ));
            }
        }
        if manage {
            self.navigate(View::Taxes);
        }
    }

    /// Resolves the U.T. of the issue date for the tax unit withholdings.
    /// Synchronous like the rate suggestion: the lookup only runs when the
    /// user applied one or changed the date.
    fn sync_tax_unit(&mut self) {
        self.editor.fill_known_tax_unit();
        if let Some(date) = self.editor.tax_unit_lookup_due() {
            let fill = self.invoice_service.tax_unit_for(&date);
            self.editor.apply_tax_unit_fill(date, fill);
        }
    }

    fn editor_withholdings_card(&mut self, ui: &mut Ui) {
        self.sync_tax_unit();
        let p = self.palette;
        let mut manage = false;
        let document = self.editor_document();
        let subtotal = document.subtotal();
        let taxes_total = document.taxes_total();
        let document_taxes = document.taxes.clone();
        let tax_unit_unavailable = self.editor.tax_unit_unavailable;
        let symbol = self.editor.invoice.currency_symbol.clone();
        let currency = self.editor.invoice.currency_code.clone();
        let rate_currency = self.editor.invoice.rate_currency_code.clone();
        let ctx = crate::domain::RateContext {
            currency: &currency,
            rate_currency: &rate_currency,
            exchange_rate: self.editor.invoice.exchange_rate,
        };
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Sides::new().show(
                ui,
                |ui| widgets::section_title(ui, &p, &t(keys::NAV_WITHHOLDINGS)),
                |ui| manage = ui.link(t(keys::EDITOR_MANAGE_WITHHOLDINGS)).clicked(),
            );
            let applied = &mut self.editor.invoice.withholdings;
            let active: Vec<&Withholding> = self.withholdings.iter().filter(|w| w.active).collect();
            if active.is_empty() && applied.is_empty() {
                ui.label(RichText::new(t(keys::EDITOR_NO_WITHHOLDINGS)).color(p.text_muted));
                return;
            }
            ui.label(
                RichText::new(t(keys::EDITOR_WITHHOLDINGS_HINT))
                    .size(12.5)
                    .color(p.text_muted),
            );
            ui.add_space(SPACE_SM);
            ui.with_layout(
                egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
                |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(SPACE_LG, SPACE_SM);
                    for w in &active {
                        let position = applied.iter().position(|a| a.withholding_id == w.id);
                        let mut on = position.is_some();
                        let current = match (position, w.to_invoice_withholding(&document_taxes)) {
                            (Some(i), _) => applied[i].clone(),
                            (None, Ok(fresh)) => fresh,
                            (None, Err(_)) => {
                                let message = t_with(
                                    keys::EDITOR_WITHHOLDING_TAX_MISSING,
                                    &[(keys::P_TAX, &labels::catalog_tax_name(w, &self.taxes))],
                                );
                                let label = format!(
                                    "{} ({})  ·  {}",
                                    crate::domain::prefixed_name(&w.name),
                                    crate::domain::format::percent(w.rate),
                                    labels::catalog_base_label(w, &self.taxes)
                                );
                                ui.add_enabled(false, egui::Checkbox::new(&mut false, label))
                                    .on_disabled_hover_text(&message);
                                ui.label(RichText::new(message).size(12.5).color(p.warning));
                                continue;
                            }
                        };
                        let amount = crate::domain::format::money(
                            current.amount(subtotal, taxes_total, &document_taxes, &ctx),
                            &symbol,
                        );
                        let label = format!(
                            "{}  ·  {amount}",
                            labels::withholding_label(&current, &document_taxes, &ctx, &symbol)
                        );
                        let response = ui.checkbox(&mut on, label);
                        let changed_in_catalog = position.is_some()
                            && ((current.rate - w.rate).abs() > f64::EPSILON
                                || current.base != w.base
                                || current.subtrahend != w.subtrahend
                                || current.subtrahend_kind != w.subtrahend_kind
                                || current.subtrahend_factor != w.subtrahend_factor
                                || current.subtrahend_currency_code != w.subtrahend_currency_code);
                        if changed_in_catalog {
                            response.clone().on_hover_text(t_with(
                                keys::EDITOR_WITHHOLDING_RATE_CHANGED,
                                &[
                                    (keys::P_RATE, &crate::domain::format::percent(current.rate)),
                                    (keys::P_CATALOG, &crate::domain::format::percent(w.rate)),
                                ],
                            ));
                        }
                        if response.changed() {
                            match position {
                                Some(i) => {
                                    applied.remove(i);
                                }
                                None => {
                                    if let Ok(fresh) = w.to_invoice_withholding(&document_taxes) {
                                        applied.push(fresh);
                                    }
                                }
                            }
                        }
                    }
                    let mut remove = None;
                    for (i, w) in applied.iter().enumerate() {
                        let in_catalog = active
                            .iter()
                            .any(|c| c.id.is_some() && c.id == w.withholding_id);
                        if in_catalog {
                            continue;
                        }
                        let mut on = true;
                        let label = format!(
                            "{}  ·  {}",
                            labels::withholding_label(w, &document_taxes, &ctx, &symbol),
                            crate::domain::format::money(
                                w.amount(subtotal, taxes_total, &document_taxes, &ctx),
                                &symbol
                            )
                        );
                        if ui
                            .checkbox(&mut on, label)
                            .on_hover_text(t(keys::EDITOR_WITHHOLDING_INACTIVE))
                            .changed()
                        {
                            remove = Some(i);
                        }
                    }
                    if let Some(i) = remove {
                        applied.remove(i);
                    }
                },
            );
            for w in applied
                .iter()
                .filter(|w| w.base_tax_missing(&document_taxes))
            {
                ui.add_space(SPACE_SM);
                ui.label(
                    RichText::new(labels::tax_unresolved_message(w))
                        .size(12.5)
                        .color(p.danger),
                );
            }
            for formula in applied.iter().filter_map(labels::subtrahend_formula) {
                ui.add_space(SPACE_SM);
                ui.label(RichText::new(formula).size(12.5).color(p.text_muted));
            }
            if tax_unit_unavailable {
                ui.add_space(SPACE_SM);
                ui.label(
                    RichText::new(t(keys::EDITOR_TAX_UNIT_UNAVAILABLE))
                        .size(12.5)
                        .color(p.warning),
                );
            }
            for w in applied.iter().filter(|w| w.subtrahend_unavailable(&ctx)) {
                ui.add_space(SPACE_SM);
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        w.name,
                        labels::subtrahend_unavailable_message(w)
                    ))
                    .size(12.5)
                    .color(p.danger),
                );
            }
        });
        if manage {
            self.navigate(View::Withholdings);
        }
    }

    fn client_picker(&mut self, ui: &mut Ui, width: f32) {
        let p = self.palette;
        let received = self.editor.invoice.direction.is_received();
        let selected = self
            .client(self.editor.invoice.client_id)
            .map(|c| format!("{} · {} {}", c.name, c.document_type, c.document_number))
            .unwrap_or_else(|| {
                t(if received {
                    keys::EDITOR_SELECT_SUPPLIER
                } else {
                    keys::EDITOR_SELECT_CLIENT
                })
            });
        let clients = &self.clients;
        let query = &mut self.editor.client_query;
        let client_id = &mut self.editor.invoice.client_id;

        egui::ComboBox::from_id_salt(ids::EDITOR_CLIENT)
            .width(width)
            .height(360.0)
            .selected_text(selected)
            .show_ui(ui, |ui| {
                ui.set_min_width(width);
                let search = ui.add(
                    egui::TextEdit::singleline(query)
                        .hint_text(format!(
                            "{} {}",
                            icons::SEARCH,
                            t(keys::EDITOR_CLIENT_SEARCH)
                        ))
                        .desired_width(f32::INFINITY),
                );
                if !search.has_focus() && query.is_empty() {
                    search.request_focus();
                }
                ui.separator();
                if clients.is_empty() {
                    ui.label(
                        RichText::new(t(if received {
                            keys::EDITOR_NO_SUPPLIERS
                        } else {
                            keys::EDITOR_NO_CLIENTS
                        }))
                        .color(p.warning),
                    );
                    return;
                }
                let needle = query.trim().to_lowercase();
                let mut shown = 0;
                for client in clients {
                    let haystack =
                        format!("{} {}", client.name, client.document_number).to_lowercase();
                    if !needle.is_empty() && !haystack.contains(&needle) {
                        continue;
                    }
                    shown += 1;
                    let label = format!(
                        "{}  ·  {} {}",
                        client.name, client.document_type, client.document_number
                    );
                    if let Some(id) = client.id
                        && ui.selectable_label(*client_id == id, label).clicked()
                    {
                        *client_id = id;
                        query.clear();
                        ui.close();
                    }
                }
                if shown == 0 {
                    ui.label(RichText::new(t(keys::EDITOR_NO_MATCHES)).color(p.text_muted));
                }
            });
    }

    fn editor_items_card(&mut self, ui: &mut Ui) {
        const QTY: f32 = 72.0;
        const PRICE: f32 = 116.0;
        const AMOUNT: f32 = 108.0;
        const REMOVE: f32 = 30.0;
        let p = self.palette;
        let symbol = self.editor.invoice.currency_symbol.clone();
        let base_mode = self.editor.invoice.amounts_in.is_base();
        let base_symbol = self.editor.invoice.rate_currency_symbol.clone();
        let focus = self.focus_item.take();
        let mut next_focus = None;
        let mut remove = None;
        let mut add = false;
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &p, &t(keys::EDITOR_ITEMS));
            ui.label(
                RichText::new(t(keys::EDITOR_ITEMS_HINT))
                    .size(12.5)
                    .color(p.text_muted),
            );
            ui.add_space(SPACE_SM);

            let gap = 8.0;
            let columns = if base_mode { 5.0 } else { 4.0 };
            let converted_width = if base_mode { PRICE } else { 0.0 };
            let description_width = (ui.available_width()
                - QTY
                - PRICE
                - converted_width
                - AMOUNT
                - REMOVE
                - columns * gap)
                .max(160.0);
            let can_remove = self.editor.items.len() > 1;
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let count = self.editor.items.len();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let head = |text: &str| RichText::new(text).size(11.5).strong().color(p.text_faint);
                widgets::left_cell(
                    ui,
                    description_width,
                    16.0,
                    head(&t(keys::COL_DESCRIPTION).to_uppercase()),
                );
                widgets::right_cell(ui, QTY, 16.0, head(&t(keys::COL_QUANTITY).to_uppercase()));
                if base_mode {
                    widgets::right_cell(
                        ui,
                        PRICE,
                        16.0,
                        head(&t(keys::EDITOR_COL_BASE_PRICE).to_uppercase()),
                    );
                }
                widgets::right_cell(
                    ui,
                    PRICE,
                    16.0,
                    head(&t(keys::COL_UNIT_PRICE).to_uppercase()),
                );
                widgets::right_cell(ui, AMOUNT, 16.0, head(&t(keys::COL_AMOUNT).to_uppercase()));
            });
            widgets::hairline(ui, &p);
            ui.add_space(SPACE_XS);

            for (i, item) in self.editor.items.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.spacing_mut().button_padding = Vec2::new(4.0, 4.0);
                    let description = ui.add_sized(
                        [description_width, 32.0],
                        egui::TextEdit::singleline(&mut item.description)
                            .id(egui::Id::new((ids::ITEM_DESCRIPTION, i)))
                            .hint_text(t(keys::EDITOR_ITEM_HINT))
                            .margin(Margin::symmetric(10, 7)),
                    );
                    if focus == Some(i) {
                        description.request_focus();
                    }
                    if description.lost_focus() && enter {
                        next_focus = Some(i + 1);
                        if i + 1 == count {
                            add = true;
                        }
                    }
                    ui.add_sized(
                        [QTY, 32.0],
                        DragValue::new(&mut item.quantity)
                            .speed(0.1)
                            .range(0.0..=1_000_000_000.0)
                            .max_decimals(3),
                    )
                    .on_hover_text(t(keys::EDITOR_DRAG_HINT));
                    if base_mode {
                        let mut base = item.base_unit_price.unwrap_or(0.0);
                        let changed = ui
                            .add_sized(
                                [PRICE, 32.0],
                                DragValue::new(&mut base)
                                    .speed(0.5)
                                    .range(0.0..=1_000_000_000_000.0)
                                    .fixed_decimals(2)
                                    .prefix(format!("{} ", base_symbol.trim())),
                            )
                            .on_hover_text(t(keys::EDITOR_DRAG_HINT))
                            .changed();
                        if changed || item.base_unit_price.is_none() {
                            item.base_unit_price = Some(base);
                        }
                        widgets::right_cell(
                            ui,
                            PRICE,
                            32.0,
                            RichText::new(crate::domain::format::money(item.unit_price, &symbol))
                                .color(p.text_muted),
                        );
                    } else {
                        ui.add_sized(
                            [PRICE, 32.0],
                            DragValue::new(&mut item.unit_price)
                                .speed(0.5)
                                .range(0.0..=1_000_000_000_000.0)
                                .fixed_decimals(2)
                                .prefix(format!("{} ", symbol.trim())),
                        )
                        .on_hover_text(t(keys::EDITOR_DRAG_HINT));
                    }
                    widgets::right_cell(
                        ui,
                        AMOUNT,
                        32.0,
                        RichText::new(crate::domain::format::money(item.subtotal(), &symbol))
                            .strong(),
                    );
                    let response = ui.add_enabled(
                        can_remove,
                        Button::new(RichText::new(icons::CLOSE).color(p.text_muted))
                            .fill(egui::Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(REMOVE, 30.0)),
                    );
                    if response
                        .on_hover_text(t(keys::EDITOR_REMOVE_LINE))
                        .clicked()
                    {
                        remove = Some(i);
                    }
                });
            }

            ui.add_space(SPACE_XS);
            if ui
                .add(
                    Button::new(
                        RichText::new(icons::with_icon(icons::ADD, &t(keys::EDITOR_ADD_LINE)))
                            .color(p.accent_hover)
                            .strong(),
                    )
                    .fill(egui::Color32::TRANSPARENT)
                    .stroke(Stroke::NONE),
                )
                .clicked()
            {
                add = true;
                next_focus = Some(count);
            }
            ui.add_space(SPACE_SM);
            widgets::hairline(ui, &p);
            ui.add_space(SPACE_SM);
            totals_panel(ui, &p, &self.editor_document());
        });
        if let Some(i) = remove {
            self.editor.items.remove(i);
        }
        if add {
            self.editor.items.push(InvoiceItem::new());
        }
        self.focus_item = next_focus.filter(|&i| i < self.editor.items.len());
    }

    fn editor_extras_card(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut pick_files = false;
        let mut action = None;
        let mut removal = None;
        let wide = ui.available_width() > 820.0;
        let notes = &mut self.editor.invoice.notes;
        let stored = &self.editor.attachments;
        let pending = &self.editor.pending_files;

        let mut notes_card = |ui: &mut Ui| {
            widgets::card(&p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::section_title(ui, &p, &t(keys::SHEET_NOTES));
                ui.add(
                    egui::TextEdit::multiline(notes)
                        .hint_text(t(keys::EDITOR_NOTES_HINT))
                        .desired_rows(5)
                        .desired_width(f32::INFINITY)
                        .margin(Margin::symmetric(10, 8)),
                );
            });
        };
        let mut attachments_card = |ui: &mut Ui| {
            widgets::card(&p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::Sides::new().show(
                    ui,
                    |ui| widgets::section_title(ui, &p, &t(keys::ATTACHMENTS_TITLE)),
                    |ui| {
                        pick_files = ui
                            .add(widgets::secondary_button(
                                &p,
                                &icons::with_icon(icons::ATTACH, &t(keys::ATTACHMENTS_ADD)),
                            ))
                            .clicked()
                    },
                );
                if stored.is_empty() && pending.is_empty() {
                    ui.label(RichText::new(t(keys::ATTACHMENTS_EMPTY)).color(p.text_muted));
                }
                let open_tip = t(keys::ATTACHMENTS_OPEN);
                let remove_tip = t(keys::ATTACHMENTS_REMOVE);
                for (i, attachment) in stored.iter().enumerate() {
                    egui::Sides::new().truncate().show(
                        ui,
                        |ui| {
                            if ui
                                .link(format!("{} {}", icons::DOCUMENT, attachment.file_name))
                                .on_hover_text(&open_tip)
                                .clicked()
                            {
                                action = Some(AttachmentAction::OpenStored(attachment.clone()));
                            }
                        },
                        |ui| {
                            if widgets::danger_icon_button(ui, &p, icons::DELETE, &remove_tip)
                                .clicked()
                            {
                                removal = Some(AttachmentAction::RemoveStored(i));
                            }
                        },
                    );
                }
                for (i, path) in pending.iter().enumerate() {
                    let name = path
                        .file_name()
                        .map(|f| f.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string());
                    egui::Sides::new().truncate().show(
                        ui,
                        |ui| {
                            if ui
                                .link(format!("{} {name}", icons::DOCUMENT))
                                .on_hover_text(&open_tip)
                                .clicked()
                            {
                                action = Some(AttachmentAction::OpenPending(path.clone()));
                            }
                            widgets::badge(
                                ui,
                                &t(keys::ATTACHMENTS_NEW),
                                p.success,
                                p.success_soft,
                            );
                        },
                        |ui| {
                            if widgets::danger_icon_button(ui, &p, icons::DELETE, &remove_tip)
                                .clicked()
                            {
                                removal = Some(AttachmentAction::RemovePending(i));
                            }
                        },
                    );
                }
            });
        };

        if wide {
            ui.columns(2, |columns| {
                notes_card(&mut columns[0]);
                attachments_card(&mut columns[1]);
            });
        } else {
            notes_card(ui);
            ui.add_space(SPACE_MD);
            attachments_card(ui);
        }

        if pick_files
            && let Some(paths) = rfd::FileDialog::new()
                .set_title(t(keys::ATTACHMENTS_ADD))
                .pick_files()
        {
            self.attach_files(paths);
        }
        match action.or(removal) {
            Some(AttachmentAction::OpenStored(attachment)) => self.open_attachment(&attachment),
            Some(AttachmentAction::OpenPending(path)) => self.open_local_file(&path),
            Some(AttachmentAction::RemoveStored(i)) => {
                let attachment = self.editor.attachments.remove(i);
                self.editor.removed_attachments.push(attachment);
            }
            Some(AttachmentAction::RemovePending(i)) => {
                self.editor.pending_files.remove(i);
            }
            None => {}
        }
    }

    fn attach_files(&mut self, paths: Vec<PathBuf>) {
        let count = paths.len();
        for path in paths {
            if !self.editor.pending_files.contains(&path) {
                self.editor.pending_files.push(path);
            }
        }
        self.toast_ok(t_with(
            keys::TOAST_FILES_ATTACHED,
            &[(keys::P_COUNT, &count.to_string())],
        ));
    }

    fn save_invoice(&mut self) {
        let Some(account) = self.account() else {
            return;
        };
        let editing = self.editor.is_editing();
        let direction = self.editor.invoice.direction;
        self.editor.sync_rate_source();
        let result = self.invoice_service.save(
            &account,
            &self.editor.invoice,
            &self.editor.items,
            &self.editor.pending_files,
            &self.editor.removed_attachments,
        );
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => {
                if let Some(text) = self.fail(error) {
                    self.editor.error = Some(text.clone());
                    self.toast_error(text);
                }
                return;
            }
        };
        let number = outcome.invoice.invoice_number.clone();
        let invoice_id = outcome.invoice.id.unwrap_or_default();
        self.toast_ok(t_with(
            if editing {
                keys::TOAST_INVOICE_UPDATED
            } else {
                keys::TOAST_INVOICE_CREATED
            },
            &[(keys::P_NUMBER, &number)],
        ));
        let mut expired = false;
        for problem in outcome.problems {
            if problem.is_unauthorized() {
                expired = true;
            } else {
                self.toast_error(error_text(&problem));
            }
        }
        if expired {
            self.report(crate::application::AppError::Unauthorized {
                message: String::new(),
            });
            return;
        }
        self.editor.pending_files.clear();
        self.editor.removed_attachments.clear();
        self.set_list_direction(direction);
        self.reload();
        self.reset_editor();
        self.view = View::Invoices;
        self.open_detail(invoice_id);
    }

    fn cancel_editor(&mut self) {
        let direction = self.editor.invoice.direction;
        if self.editor.is_dirty() {
            self.open_invoices(direction);
        } else {
            self.set_list_direction(direction);
            self.view = View::Invoices;
        }
        if self.view == View::Invoices {
            self.reset_editor();
        }
    }
}

pub(crate) fn totals_panel(ui: &mut Ui, p: &Palette, invoice: &Invoice) {
    const PANEL_WIDTH: f32 = 340.0;
    const AMOUNT_WIDTH: f32 = 150.0;
    let money = |value: f64| crate::domain::format::money(value, &invoice.currency_symbol);
    let subtotal = invoice.subtotal();
    let taxes_total = invoice.taxes_total();
    let panel = PANEL_WIDTH.min(ui.available_width());
    let label_width = panel - AMOUNT_WIDTH - 8.0;
    let row = |ui: &mut Ui, label: RichText, value: RichText, height: f32| {
        ui.horizontal(|ui| {
            widgets::left_cell(ui, label_width, height, label);
            widgets::right_cell(ui, AMOUNT_WIDTH, height, value);
        });
    };
    ui.horizontal(|ui| {
        ui.add_space((ui.available_width() - panel).max(0.0));
        ui.vertical(|ui| {
            ui.set_width(panel);
            ui.spacing_mut().item_spacing.y = 4.0;
            row(
                ui,
                RichText::new(t(keys::TOTALS_SUBTOTAL)).color(p.text_muted),
                RichText::new(money(subtotal)),
                20.0,
            );
            for tax in &invoice.taxes {
                row(
                    ui,
                    RichText::new(format!(
                        "{} ({})",
                        tax.name,
                        crate::domain::format::percent(tax.rate)
                    ))
                    .color(p.text_muted),
                    RichText::new(money(tax.amount(subtotal))),
                    20.0,
                );
            }
            let total_label = RichText::new(t_with(
                keys::TOTALS_TOTAL,
                &[(keys::P_CODE, &invoice.currency_code)],
            ))
            .strong();
            if invoice.withholdings.is_empty() {
                row(
                    ui,
                    total_label,
                    RichText::new(money(invoice.total())).size(20.0).strong(),
                    30.0,
                );
            } else {
                row(
                    ui,
                    total_label,
                    RichText::new(money(invoice.total())).strong(),
                    22.0,
                );
                let ctx = invoice.rate_context();
                for w in &invoice.withholdings {
                    row(
                        ui,
                        RichText::new(labels::withholding_label(
                            w,
                            &invoice.taxes,
                            &ctx,
                            &invoice.currency_symbol,
                        ))
                        .color(p.text_muted),
                        RichText::new(money(-w.amount(
                            subtotal,
                            taxes_total,
                            &invoice.taxes,
                            &ctx,
                        ))),
                        20.0,
                    );
                    if let Some(formula) = labels::subtrahend_formula(w) {
                        ui.label(RichText::new(formula).size(12.5).color(p.text_muted));
                    }
                }
                row(
                    ui,
                    RichText::new(t(keys::TOTALS_AMOUNT_DUE))
                        .strong()
                        .color(p.accent),
                    RichText::new(money(invoice.amount_due()))
                        .size(20.0)
                        .strong()
                        .color(p.accent),
                    30.0,
                );
            }
            if invoice.needs_exchange_rate() && invoice.exchange_rate > 0.0 {
                row(
                    ui,
                    RichText::new(t_with(
                        keys::TOTALS_APPROX_IN,
                        &[
                            (keys::P_CODE, &invoice.rate_currency_code),
                            (keys::P_FROM, &invoice.currency_code),
                            (
                                keys::P_RATE,
                                &crate::domain::format::rate(invoice.exchange_rate),
                            ),
                        ],
                    ))
                    .size(12.5)
                    .color(p.text_muted),
                    RichText::new(crate::domain::format::money(
                        invoice.amount_due_in_rate_currency(),
                        &invoice.rate_currency_symbol,
                    ))
                    .color(p.text_muted),
                    20.0,
                );
            }
        });
    });
}
