use egui::{DragValue, Margin, RichText, Ui};

use crate::domain::format;
use crate::domain::{
    DEFAULT_TAX_UNIT_FACTOR, PRESET_CURRENCIES, SubtrahendKind, Withholding, WithholdingBase,
};
use crate::i18n::{keys, t, t_with};
use crate::ui::app::{Confirm, ConfirmAction, FacturadorApp, WithholdingFormState};
use crate::ui::theme::{SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::{icons, ids, labels, widgets};

const PERCENT_SUFFIX: &str = " %";

enum RowAction {
    Edit(Withholding),
    Toggle(Withholding),
    Delete(i64, String, i64),
}

impl FacturadorApp {
    pub(crate) fn withholdings_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut create = false;
        let writable = self.can_write();
        widgets::page_header(
            ui,
            &p,
            &t(keys::NAV_WITHHOLDINGS),
            &t(keys::WITHHOLDINGS_SUBTITLE),
            |ui| {
                if writable {
                    create = ui
                        .add(widgets::primary_button(
                            &p,
                            &icons::with_icon(icons::ADD, &t(keys::WITHHOLDINGS_NEW)),
                        ))
                        .clicked();
                }
            },
        );
        if create {
            self.open_withholding_form(None);
        }

        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(t(keys::WITHHOLDINGS_EXPLANATION)).color(p.text_muted));
        });
        ui.add_space(SPACE_LG);

        let mut action = None;
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::section_title(ui, &p, &t(keys::WITHHOLDINGS_CATALOG));
                widgets::badge(
                    ui,
                    &self.withholdings.len().to_string(),
                    p.accent_hover,
                    p.accent_soft,
                );
            });
            ui.add_space(SPACE_SM);
            if self.withholdings.is_empty() {
                widgets::empty_state(
                    ui,
                    &p,
                    icons::PERCENT,
                    &t(keys::WITHHOLDINGS_EMPTY_TITLE),
                    &t(if writable {
                        keys::WITHHOLDINGS_EMPTY_MESSAGE
                    } else {
                        keys::WITHHOLDINGS_EMPTY_READ_ONLY
                    }),
                );
                return;
            }

            egui::Grid::new(ids::WITHHOLDINGS_TABLE)
                .num_columns(8)
                .striped(true)
                .spacing([18.0, 10.0])
                .min_col_width(60.0)
                .show(ui, |ui| {
                    for key in [
                        keys::WITHHOLDINGS_COL_WITHHOLDING,
                        keys::WITHHOLDINGS_COL_RATE,
                        keys::WITHHOLDINGS_COL_BASE,
                        keys::WITHHOLDINGS_COL_SUBTRAHEND,
                        keys::WITHHOLDINGS_COL_DEFAULT,
                        keys::COL_STATUS,
                        keys::WITHHOLDINGS_COL_USED_IN,
                        keys::COL_ACTIONS,
                    ] {
                        widgets::th(ui, &p, &t(key));
                    }
                    ui.end_row();
                    for withholding in &self.withholdings {
                        let id = withholding.id.unwrap_or_default();
                        let usage = self.withholding_usage.get(&id).copied().unwrap_or(0);
                        ui.label(RichText::new(&withholding.name).strong());
                        ui.label(format::percent(withholding.rate));
                        ui.label(labels::catalog_base_label(withholding, &self.taxes));
                        if withholding.subtrahend_kind == SubtrahendKind::TaxUnitFactor {
                            ui.label(labels::tax_unit_factor_summary(withholding));
                        } else {
                            match withholding.effective_subtrahend() {
                                Some(value) => {
                                    ui.label(format::money(
                                        value,
                                        &withholding.subtrahend_currency_symbol,
                                    ));
                                }
                                None => {
                                    ui.label(icons::EMPTY_CELL);
                                }
                            }
                        }
                        if withholding.is_default {
                            ui.label(t(keys::YES));
                        } else {
                            ui.label(icons::EMPTY_CELL);
                        }
                        if withholding.active {
                            widgets::badge(
                                ui,
                                &t(keys::WITHHOLDINGS_ACTIVE),
                                p.success,
                                p.success_soft,
                            );
                        } else {
                            widgets::badge(
                                ui,
                                &t(keys::WITHHOLDINGS_INACTIVE),
                                p.text_muted,
                                p.surface_alt,
                            );
                        }
                        ui.label(
                            RichText::new(t_with(
                                keys::WITHHOLDINGS_USAGE,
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
                            if widgets::icon_button(
                                ui,
                                &p,
                                icons::EDIT,
                                &t(keys::WITHHOLDINGS_EDIT),
                            )
                            .clicked()
                            {
                                action = Some(RowAction::Edit(withholding.clone()));
                            }
                            let (icon, tip) = if withholding.active {
                                (icons::PAUSE, keys::WITHHOLDINGS_DEACTIVATE_TIP)
                            } else {
                                (icons::NEXT, keys::WITHHOLDINGS_ACTIVATE_TIP)
                            };
                            if widgets::icon_button(ui, &p, icon, &t(tip)).clicked() {
                                action = Some(RowAction::Toggle(withholding.clone()));
                            }
                            if widgets::danger_icon_button(
                                ui,
                                &p,
                                icons::DELETE,
                                &t(keys::WITHHOLDINGS_DELETE),
                            )
                            .clicked()
                            {
                                action =
                                    Some(RowAction::Delete(id, withholding.name.clone(), usage));
                            }
                        });
                        ui.end_row();
                    }
                });
        });

        let Some(account) = self.account() else {
            return;
        };
        match action {
            Some(RowAction::Edit(withholding)) => self.open_withholding_form(Some(withholding)),
            Some(RowAction::Toggle(mut withholding)) => {
                withholding.active = !withholding.active;
                let key = if withholding.active {
                    keys::TOAST_WITHHOLDING_ACTIVATED
                } else {
                    keys::TOAST_WITHHOLDING_DEACTIVATED
                };
                let result = self.withholding_service.update(&account, &mut withholding);
                if self.take(result).is_some() {
                    self.toast_ok(t_with(key, &[(keys::P_NAME, &withholding.name)]));
                    self.reload();
                }
            }
            Some(RowAction::Delete(id, name, usage)) => {
                let message = t_with(
                    keys::CONFIRM_DELETE_WITHHOLDING_MESSAGE,
                    &[(keys::P_NAME, &name)],
                );
                let message = if usage > 0 {
                    format!(
                        "{message} {}",
                        t_with(
                            keys::CONFIRM_DELETE_WITHHOLDING_USED,
                            &[(keys::P_COUNT, &usage.to_string())],
                        )
                    )
                } else {
                    message
                };
                self.confirm = Some(Confirm {
                    title: t(keys::WITHHOLDINGS_DELETE),
                    message,
                    confirm_label: t(keys::WITHHOLDINGS_DELETE),
                    action: ConfirmAction::DeleteWithholding(id),
                });
            }
            None => {}
        }
    }

    pub(crate) fn open_withholding_form(&mut self, withholding: Option<Withholding>) {
        if !self.can_write() {
            return;
        }
        self.withholding_form = Some(WithholdingFormState {
            withholding: withholding.unwrap_or_else(Withholding::new),
            error: None,
        });
    }

    pub(crate) fn withholding_form_modal(&mut self, ctx: &egui::Context) {
        let Some(form) = self.withholding_form.as_mut() else {
            return;
        };
        let p = self.palette;
        let taxes = self.taxes.clone();
        let editing = form.withholding.id.is_some();
        let mut save = false;
        let mut cancel = false;

        let modal = egui::Modal::new(egui::Id::new(ids::WITHHOLDING_FORM))
            .frame(widgets::card(&p).inner_margin(Margin::same(28)))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(
                    RichText::new(t(if editing {
                        keys::WITHHOLDINGS_EDIT
                    } else {
                        keys::WITHHOLDINGS_NEW
                    }))
                    .size(20.0)
                    .strong(),
                );
                if editing {
                    ui.label(
                        RichText::new(t(keys::WITHHOLDINGS_EDIT_HINT))
                            .size(12.5)
                            .color(p.text_muted),
                    );
                }
                ui.add_space(SPACE_MD);
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                let withholding = &mut form.withholding;

                let name = widgets::text_field(
                    ui,
                    &p,
                    &t(keys::WITHHOLDINGS_FIELD_NAME),
                    &mut withholding.name,
                    &t(keys::WITHHOLDINGS_NAME_HINT),
                    true,
                    420.0,
                );
                if !editing && withholding.name.is_empty() && ui.memory(|m| m.focused().is_none()) {
                    name.request_focus();
                }
                ui.add_space(SPACE_SM);
                widgets::field_label(ui, &p, &t(keys::WITHHOLDINGS_COL_RATE), true);
                ui.add_sized(
                    [140.0, 32.0],
                    DragValue::new(&mut withholding.rate)
                        .speed(0.1)
                        .range(0.0..=100.0)
                        .max_decimals(2)
                        .suffix(PERCENT_SUFFIX),
                );
                ui.add_space(SPACE_SM);
                widgets::field_label(ui, &p, &t(keys::WITHHOLDINGS_FIELD_BASE), true);
                egui::ComboBox::from_id_salt(ids::WITHHOLDING_BASE)
                    .selected_text(labels::withholding_base_name(withholding.base))
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for base in [
                            WithholdingBase::Subtotal,
                            WithholdingBase::Taxes,
                            WithholdingBase::Tax,
                        ] {
                            ui.selectable_value(
                                &mut withholding.base,
                                base,
                                labels::withholding_base_name(base),
                            );
                        }
                    });
                if withholding.base == WithholdingBase::Tax {
                    ui.add_space(SPACE_SM);
                    widgets::field_label(ui, &p, &t(keys::WITHHOLDINGS_FIELD_BASE_TAX), true);
                    let selected = match withholding.base_tax_id {
                        Some(_) => labels::catalog_base_label(withholding, &taxes),
                        None => t(keys::WITHHOLDINGS_BASE_TAX_REQUIRED),
                    };
                    egui::ComboBox::from_id_salt(ids::WITHHOLDING_BASE_TAX)
                        .selected_text(selected)
                        .width(260.0)
                        .show_ui(ui, |ui| {
                            for tax in taxes.iter().filter(|tax| tax.id.is_some()) {
                                ui.selectable_value(
                                    &mut withholding.base_tax_id,
                                    tax.id,
                                    format!("{} ({})", tax.name, format::percent(tax.rate)),
                                );
                            }
                        });
                }
                ui.add_space(SPACE_SM);
                widgets::field_label(ui, &p, &t(keys::WITHHOLDINGS_FIELD_SUBTRAHEND_KIND), false);
                let mut kind = withholding.subtrahend_kind;
                egui::ComboBox::from_id_salt(ids::WITHHOLDING_SUBTRAHEND_KIND)
                    .selected_text(labels::subtrahend_kind_name(kind))
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for option in [
                            SubtrahendKind::None,
                            SubtrahendKind::Fixed,
                            SubtrahendKind::TaxUnitFactor,
                        ] {
                            ui.selectable_value(
                                &mut kind,
                                option,
                                labels::subtrahend_kind_name(option),
                            );
                        }
                    });
                if kind != withholding.subtrahend_kind {
                    withholding.set_kind(kind);
                }
                if withholding.subtrahend_kind == SubtrahendKind::TaxUnitFactor {
                    ui.add_space(SPACE_SM);
                    widgets::field_label(ui, &p, &t(keys::WITHHOLDINGS_FIELD_FACTOR), true);
                    let mut factor = withholding
                        .subtrahend_factor
                        .unwrap_or(DEFAULT_TAX_UNIT_FACTOR);
                    ui.add_sized(
                        [140.0, 32.0],
                        DragValue::new(&mut factor)
                            .speed(0.01)
                            .range(0.0..=1_000_000.0)
                            .max_decimals(4),
                    );
                    withholding.subtrahend_factor = Some(factor);
                    ui.label(
                        RichText::new(t(keys::WITHHOLDINGS_FACTOR_HINT))
                            .size(12.5)
                            .color(p.text_muted),
                    );
                }
                if withholding.subtrahend_kind == SubtrahendKind::Fixed {
                    ui.add_space(SPACE_SM);
                    widgets::field_label(ui, &p, &t(keys::WITHHOLDINGS_FIELD_SUBTRAHEND), false);
                    let mut subtrahend = withholding.subtrahend.unwrap_or(0.0);
                    ui.add_sized(
                        [140.0, 32.0],
                        DragValue::new(&mut subtrahend)
                            .speed(1.0)
                            .range(0.0..=f64::MAX)
                            .max_decimals(2),
                    );
                    withholding.subtrahend = (subtrahend > 0.0).then_some(subtrahend);
                    ui.add_space(SPACE_SM);
                    widgets::field_label(ui, &p, &t(keys::SHEET_CURRENCY), false);
                    egui::ComboBox::from_id_salt(ids::WITHHOLDING_SUBTRAHEND_CURRENCY)
                        .selected_text(format!(
                            "{}  {}",
                            withholding.subtrahend_currency_symbol,
                            withholding.subtrahend_currency_code
                        ))
                        .width(260.0)
                        .show_ui(ui, |ui| {
                            for (code, symbol) in PRESET_CURRENCIES {
                                let selected = withholding
                                    .subtrahend_currency_code
                                    .eq_ignore_ascii_case(code);
                                if ui
                                    .selectable_label(
                                        selected,
                                        format!(
                                            "{symbol}  {code} \u{2014} {}",
                                            labels::currency_name(code)
                                        ),
                                    )
                                    .clicked()
                                {
                                    withholding.subtrahend_currency_code = code.to_string();
                                    withholding.subtrahend_currency_symbol = symbol.to_string();
                                }
                            }
                        });
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = SPACE_MD;
                        widgets::text_field(
                            ui,
                            &p,
                            &t(keys::SETTINGS_CODE),
                            &mut withholding.subtrahend_currency_code,
                            "USD",
                            false,
                            120.0,
                        );
                        widgets::text_field(
                            ui,
                            &p,
                            &t(keys::SETTINGS_SYMBOL),
                            &mut withholding.subtrahend_currency_symbol,
                            "$",
                            false,
                            100.0,
                        );
                    });
                }
                ui.add_space(SPACE_MD);
                ui.checkbox(&mut withholding.active, t(keys::WITHHOLDINGS_ACTIVE_CHECK));
                ui.add_enabled_ui(withholding.active, |ui| {
                    ui.checkbox(
                        &mut withholding.is_default,
                        t(keys::WITHHOLDINGS_DEFAULT_CHECK),
                    );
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
                            &icons::with_icon(icons::SAVE, &t(keys::WITHHOLDINGS_SAVE)),
                        ))
                        .clicked()
                        || enter;
                    cancel = ui
                        .add(widgets::secondary_button(&p, &t(keys::ACTION_CANCEL)))
                        .clicked();
                });
            });

        if cancel || (modal.should_close() && !save) {
            self.withholding_form = None;
            return;
        }
        if !save {
            return;
        }
        let Some(account) = self.account() else {
            return;
        };
        let Some(form) = self.withholding_form.as_mut() else {
            return;
        };
        if form.withholding.base == WithholdingBase::Tax && form.withholding.base_tax_id.is_none() {
            form.error = Some(t(keys::WITHHOLDINGS_BASE_TAX_REQUIRED));
            return;
        }
        if form.withholding.factor_invalid() {
            form.error = Some(t(keys::WITHHOLDINGS_FACTOR_INVALID));
            return;
        }
        let result = if editing {
            self.withholding_service
                .update(&account, &mut form.withholding)
        } else {
            self.withholding_service
                .create(&account, &mut form.withholding)
        };
        match result {
            Ok(()) => {
                let name = form.withholding.name.clone();
                self.withholding_form = None;
                self.reload();
                self.toast_ok(t_with(
                    if editing {
                        keys::TOAST_WITHHOLDING_UPDATED
                    } else {
                        keys::TOAST_WITHHOLDING_CREATED
                    },
                    &[(keys::P_NAME, &name)],
                ));
            }
            Err(error) => {
                if let Some(text) = self.fail(error)
                    && let Some(form) = self.withholding_form.as_mut()
                {
                    form.error = Some(text);
                }
            }
        }
    }
}
