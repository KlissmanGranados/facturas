use egui::{DragValue, Margin, RichText, Ui};

use crate::domain::Tax;
use crate::domain::format;
use crate::i18n::{keys, t, t_with};
use crate::ui::app::{Confirm, ConfirmAction, FacturadorApp, TaxFormState};
use crate::ui::theme::{SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::{icons, ids, widgets};

const QUICK_TAX_RATE: f64 = 16.0;
const PERCENT_SUFFIX: &str = " %";

enum RowAction {
    Edit(Tax),
    Toggle(Tax),
    Delete(i64, String, i64),
}

impl FacturadorApp {
    pub(crate) fn taxes_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut create = false;
        let writable = self.can_write();
        widgets::page_header(
            ui,
            &p,
            &t(keys::NAV_TAXES),
            &t(keys::TAXES_SUBTITLE),
            |ui| {
                if writable {
                    create = ui
                        .add(widgets::primary_button(
                            &p,
                            &icons::with_icon(icons::ADD, &t(keys::TAXES_NEW)),
                        ))
                        .clicked();
                }
            },
        );
        if create {
            self.open_tax_form(None);
        }

        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(t(keys::TAXES_EXPLANATION)).color(p.text_muted));
        });
        ui.add_space(SPACE_LG);

        let mut action = None;
        let mut quick_iva = false;
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::section_title(ui, &p, &t(keys::TAXES_CATALOG));
                widgets::badge(
                    ui,
                    &self.taxes.len().to_string(),
                    p.accent_hover,
                    p.accent_soft,
                );
            });
            ui.add_space(SPACE_SM);
            if self.taxes.is_empty() {
                widgets::empty_state(
                    ui,
                    &p,
                    icons::PERCENT,
                    &t(keys::TAXES_EMPTY_TITLE),
                    &t(if writable {
                        keys::TAXES_EMPTY_MESSAGE
                    } else {
                        keys::TAXES_EMPTY_READ_ONLY
                    }),
                );
                if writable {
                    ui.vertical_centered(|ui| {
                        quick_iva = ui
                            .add(widgets::secondary_button(
                                &p,
                                &icons::with_icon(icons::ADD, &t(keys::TAXES_QUICK_CREATE)),
                            ))
                            .clicked();
                    });
                }
                return;
            }

            egui::Grid::new(ids::TAXES_TABLE)
                .num_columns(6)
                .striped(true)
                .spacing([18.0, 10.0])
                .min_col_width(60.0)
                .show(ui, |ui| {
                    for key in [
                        keys::TAXES_COL_TAX,
                        keys::TAXES_COL_RATE,
                        keys::TAXES_COL_DEFAULT,
                        keys::COL_STATUS,
                        keys::TAXES_COL_USED_IN,
                        keys::COL_ACTIONS,
                    ] {
                        widgets::th(ui, &p, &t(key));
                    }
                    ui.end_row();
                    for tax in &self.taxes {
                        let id = tax.id.unwrap_or_default();
                        let usage = self.tax_usage.get(&id).copied().unwrap_or(0);
                        ui.label(RichText::new(&tax.name).strong());
                        ui.label(format::percent(tax.rate));
                        if tax.is_default {
                            ui.label(t(keys::YES));
                        } else {
                            ui.label(icons::EMPTY_CELL);
                        }
                        if tax.active {
                            widgets::badge(ui, &t(keys::TAXES_ACTIVE), p.success, p.success_soft);
                        } else {
                            widgets::badge(
                                ui,
                                &t(keys::TAXES_INACTIVE),
                                p.text_muted,
                                p.surface_alt,
                            );
                        }
                        ui.label(
                            RichText::new(t_with(
                                keys::TAXES_USAGE,
                                &[(keys::P_COUNT, &usage.to_string())],
                            ))
                            .color(p.text_muted),
                        );
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if !writable {
                                ui.label(icons::EMPTY_CELL);
                                return;
                            }
                            if widgets::icon_button(ui, &p, icons::EDIT, &t(keys::TAXES_EDIT))
                                .clicked()
                            {
                                action = Some(RowAction::Edit(tax.clone()));
                            }
                            let (icon, tip) = if tax.active {
                                (icons::PAUSE, keys::TAXES_DEACTIVATE_TIP)
                            } else {
                                (icons::NEXT, keys::TAXES_ACTIVATE_TIP)
                            };
                            if widgets::icon_button(ui, &p, icon, &t(tip)).clicked() {
                                action = Some(RowAction::Toggle(tax.clone()));
                            }
                            if widgets::danger_icon_button(
                                ui,
                                &p,
                                icons::DELETE,
                                &t(keys::TAXES_DELETE),
                            )
                            .clicked()
                            {
                                action = Some(RowAction::Delete(id, tax.name.clone(), usage));
                            }
                        });
                        ui.end_row();
                    }
                });
        });

        let Some(account) = self.account() else {
            return;
        };
        if quick_iva {
            let mut iva = Tax {
                name: t(keys::TAXES_QUICK_NAME),
                rate: QUICK_TAX_RATE,
                is_default: true,
                ..Tax::new()
            };
            let result = self.tax_service.create(&account, &mut iva);
            if self.take(result).is_some() {
                self.toast_ok(t_with(
                    keys::TOAST_TAX_CREATED,
                    &[(keys::P_NAME, &iva.name)],
                ));
                self.reload();
            }
        }

        match action {
            Some(RowAction::Edit(tax)) => self.open_tax_form(Some(tax)),
            Some(RowAction::Toggle(mut tax)) => {
                tax.active = !tax.active;
                let key = if tax.active {
                    keys::TOAST_TAX_ACTIVATED
                } else {
                    keys::TOAST_TAX_DEACTIVATED
                };
                let result = self.tax_service.update(&account, &mut tax);
                if self.take(result).is_some() {
                    self.toast_ok(t_with(key, &[(keys::P_NAME, &tax.name)]));
                    self.reload();
                }
            }
            Some(RowAction::Delete(id, name, usage)) => {
                let message = t_with(keys::CONFIRM_DELETE_TAX_MESSAGE, &[(keys::P_NAME, &name)]);
                let message = if usage > 0 {
                    format!(
                        "{message} {}",
                        t_with(
                            keys::CONFIRM_DELETE_TAX_USED,
                            &[(keys::P_COUNT, &usage.to_string())],
                        )
                    )
                } else {
                    message
                };
                self.confirm = Some(Confirm {
                    title: t(keys::TAXES_DELETE),
                    message,
                    confirm_label: t(keys::TAXES_DELETE),
                    action: ConfirmAction::DeleteTax(id),
                });
            }
            None => {}
        }
    }

    pub(crate) fn open_tax_form(&mut self, tax: Option<Tax>) {
        if !self.can_write() {
            return;
        }
        self.tax_form = Some(TaxFormState {
            tax: tax.unwrap_or_else(Tax::new),
            error: None,
        });
    }

    pub(crate) fn tax_form_modal(&mut self, ctx: &egui::Context) {
        let Some(form) = self.tax_form.as_mut() else {
            return;
        };
        let p = self.palette;
        let editing = form.tax.id.is_some();
        let mut save = false;
        let mut cancel = false;

        let modal = egui::Modal::new(egui::Id::new(ids::TAX_FORM))
            .frame(widgets::card(&p).inner_margin(Margin::same(28)))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(
                    RichText::new(t(if editing {
                        keys::TAXES_EDIT
                    } else {
                        keys::TAXES_NEW
                    }))
                    .size(20.0)
                    .strong(),
                );
                if editing {
                    ui.label(
                        RichText::new(t(keys::TAXES_EDIT_HINT))
                            .size(12.5)
                            .color(p.text_muted),
                    );
                }
                ui.add_space(SPACE_MD);
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                let tax = &mut form.tax;

                let name = widgets::text_field(
                    ui,
                    &p,
                    &t(keys::TAXES_FIELD_NAME),
                    &mut tax.name,
                    &t(keys::TAXES_NAME_HINT),
                    true,
                    420.0,
                );
                if !editing && tax.name.is_empty() && ui.memory(|m| m.focused().is_none()) {
                    name.request_focus();
                }
                ui.add_space(SPACE_SM);
                widgets::field_label(ui, &p, &t(keys::TAXES_COL_RATE), true);
                ui.add_sized(
                    [140.0, 32.0],
                    DragValue::new(&mut tax.rate)
                        .speed(0.1)
                        .range(0.0..=100.0)
                        .max_decimals(2)
                        .suffix(PERCENT_SUFFIX),
                );
                ui.add_space(SPACE_MD);
                ui.checkbox(&mut tax.active, t(keys::TAXES_ACTIVE_CHECK));
                ui.add_enabled_ui(tax.active, |ui| {
                    ui.checkbox(&mut tax.is_default, t(keys::TAXES_DEFAULT_CHECK));
                });

                if let Some(error) = &form.error {
                    ui.add_space(SPACE_MD);
                    widgets::inline_alert(ui, &p, error);
                }
                ui.add_space(SPACE_LG);
                ui.horizontal(|ui| {
                    save = ui
                        .add(widgets::primary_button(
                            &p,
                            &icons::with_icon(icons::SAVE, &t(keys::TAXES_SAVE)),
                        ))
                        .clicked()
                        || enter;
                    cancel = ui
                        .add(widgets::secondary_button(&p, &t(keys::ACTION_CANCEL)))
                        .clicked();
                });
            });

        if cancel || (modal.should_close() && !save) {
            self.tax_form = None;
            return;
        }
        if !save {
            return;
        }
        let Some(account) = self.account() else {
            return;
        };
        let Some(form) = self.tax_form.as_mut() else {
            return;
        };
        let result = if editing {
            self.tax_service.update(&account, &mut form.tax)
        } else {
            self.tax_service.create(&account, &mut form.tax)
        };
        match result {
            Ok(()) => {
                let name = form.tax.name.clone();
                self.tax_form = None;
                self.reload();
                self.toast_ok(t_with(
                    if editing {
                        keys::TOAST_TAX_UPDATED
                    } else {
                        keys::TOAST_TAX_CREATED
                    },
                    &[(keys::P_NAME, &name)],
                ));
            }
            Err(error) => {
                if let Some(text) = self.fail(error)
                    && let Some(form) = self.tax_form.as_mut()
                {
                    form.error = Some(text);
                }
            }
        }
    }
}
