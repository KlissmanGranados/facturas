use egui::{Button, CornerRadius, RichText, Stroke, Ui, Vec2};

use crate::domain::{Locale, PRESET_CURRENCIES, ThemeMode};
use crate::i18n::{keys, t, t_with};
use crate::ui::app::FacturadorApp;
use crate::ui::theme::{SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::{icons, ids, labels, widgets};

const PREVIEW_AMOUNT: f64 = 1234.56;
const CODE_HINT: &str = "USD";
const SYMBOL_HINT: &str = "$";
const DOCUMENT_HINT: &str = "J-12345678-9";
const PHONE_HINT: &str = "0261-0000000";

impl FacturadorApp {
    pub(crate) fn settings_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let writable = self.can_write();
        let dirty = self.settings_draft != self.settings;
        let mut save = false;
        let mut revert = false;
        widgets::page_header(
            ui,
            &p,
            &t(keys::NAV_SETTINGS),
            &t(keys::SETTINGS_SUBTITLE),
            |ui| {
                if writable {
                    save = ui
                        .add_enabled(
                            dirty,
                            widgets::primary_button(
                                &p,
                                &icons::with_icon(icons::SAVE, &t(keys::SETTINGS_SAVE)),
                            ),
                        )
                        .clicked();
                    revert = ui
                        .add_enabled(
                            dirty,
                            widgets::secondary_button(&p, &t(keys::SETTINGS_UNDO)),
                        )
                        .clicked();
                }
            },
        );
        if !writable {
            let owner = self
                .account()
                .map(|a| a.owner.display_name)
                .unwrap_or_default();
            widgets::card(&p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(icons::with_icon(
                        icons::READ_ONLY,
                        &t_with(keys::SETTINGS_READ_ONLY, &[(keys::P_NAME, &owner)]),
                    ))
                    .color(p.warning),
                );
            });
            ui.add_space(SPACE_LG);
        }

        self.security_notice(ui);
        let mut theme_choice = None;
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &p, &t(keys::SETTINGS_APPEARANCE));
            ui.label(RichText::new(t(keys::SETTINGS_THEME_HINT)).color(p.text_muted));
            ui.add_space(SPACE_SM);
            ui.horizontal(|ui| {
                for (mode, icon, key) in [
                    (ThemeMode::Dark, icons::MOON, keys::SETTINGS_THEME_DARK),
                    (ThemeMode::Light, icons::SUN, keys::SETTINGS_THEME_LIGHT),
                ] {
                    let label = icons::with_icon(icon, &t(key));
                    if choice_button(ui, &p, &label, self.own_settings.theme == mode).clicked() {
                        theme_choice = Some(mode);
                    }
                }
            });
        });
        if let Some(mode) = theme_choice {
            self.set_theme(ui.ctx(), mode);
        }
        ui.add_space(SPACE_LG);

        self.security_section(ui);
        ui.add_space(SPACE_LG);

        ui.add_enabled_ui(writable, |ui| {
            self.settings_form(ui);
        });

        if revert {
            self.settings_draft = self.settings.clone();
        }
        if save {
            self.save_settings();
        }
    }

    fn save_settings(&mut self) {
        let Some(account) = self.account() else {
            return;
        };
        let mut draft = self.settings_draft.clone();
        draft.theme = self.own_settings.theme;
        let result = self.settings_service.save(&account, &draft);
        let Some(saved) = self.take(result) else {
            return;
        };
        if self.session.as_ref().is_some_and(|s| s.is_own_active()) {
            self.own_settings = saved.clone();
        }
        let locale_changed = saved.locale != crate::i18n::locale();
        self.settings = saved.clone();
        self.settings_draft = saved;
        if locale_changed {
            self.apply_locale(self.settings.locale);
        }
        self.reload();
        self.toast_ok(t(keys::TOAST_SETTINGS_SAVED));
    }

    fn settings_form(&mut self, ui: &mut Ui) {
        let p = self.palette;
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &p, &t(keys::SETTINGS_LANGUAGE));
            ui.label(RichText::new(t(keys::SETTINGS_LANGUAGE_HINT)).color(p.text_muted));
            ui.add_space(SPACE_SM);
            egui::ComboBox::from_id_salt(ids::SETTINGS_LOCALE)
                .width(200.0)
                .selected_text(labels::locale_name(self.settings_draft.locale))
                .show_ui(ui, |ui| {
                    for locale in Locale::ALL {
                        ui.selectable_value(
                            &mut self.settings_draft.locale,
                            locale,
                            labels::locale_name(locale),
                        );
                    }
                });
        });
        ui.add_space(SPACE_LG);

        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &p, &t(keys::SHEET_CURRENCY));
            ui.label(RichText::new(t(keys::SETTINGS_CURRENCY_HINT)).color(p.text_muted));
            ui.add_space(SPACE_SM);
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    icons::INFO,
                    t(keys::SETTINGS_CURRENCY_NOTE)
                ))
                .size(12.5)
                .color(p.text_muted),
            );
            ui.add_space(SPACE_SM);
            ui.with_layout(
                egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
                |ui| {
                    for (code, symbol) in PRESET_CURRENCIES {
                        let selected = self.settings_draft.currency_code == code
                            && self.settings_draft.currency_symbol == symbol;
                        if choice_button(ui, &p, &format!("{symbol}  {code}"), selected)
                            .on_hover_text(labels::currency_name(code))
                            .clicked()
                        {
                            self.settings_draft.currency_code = code.to_string();
                            self.settings_draft.currency_symbol = symbol.to_string();
                        }
                    }
                },
            );
            ui.add_space(SPACE_MD);
            ui.with_layout(
                egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
                |ui| {
                    ui.spacing_mut().item_spacing.x = SPACE_MD;
                    widgets::text_field(
                        ui,
                        &p,
                        &t(keys::SETTINGS_CODE),
                        &mut self.settings_draft.currency_code,
                        CODE_HINT,
                        true,
                        120.0,
                    );
                    widgets::text_field(
                        ui,
                        &p,
                        &t(keys::SETTINGS_SYMBOL),
                        &mut self.settings_draft.currency_symbol,
                        SYMBOL_HINT,
                        true,
                        120.0,
                    );
                    ui.vertical(|ui| {
                        widgets::field_label(ui, &p, &t(keys::EDITOR_PANE_PREVIEW), false);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(crate::domain::format::money(
                                PREVIEW_AMOUNT,
                                &self.settings_draft.currency_symbol,
                            ))
                            .size(20.0)
                            .strong()
                            .color(p.accent_hover),
                        );
                    });
                },
            );
        });
        ui.add_space(SPACE_LG);

        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &p, &t(keys::SETTINGS_ISSUER));
            ui.label(RichText::new(t(keys::SETTINGS_ISSUER_HINT)).color(p.text_muted));
            ui.add_space(SPACE_MD);
            let full = ui.available_width().min(720.0);
            let half = (full - SPACE_MD) / 2.0;
            let s = &mut self.settings_draft;
            ui.with_layout(
                egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
                |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(SPACE_MD, SPACE_SM);
                    widgets::text_field(
                        ui,
                        &p,
                        &t(keys::FIELD_NAME),
                        &mut s.issuer_name,
                        &t(keys::SETTINGS_ISSUER_NAME_HINT),
                        false,
                        half,
                    );
                    widgets::text_field(
                        ui,
                        &p,
                        &t(keys::SETTINGS_ISSUER_DOCUMENT),
                        &mut s.issuer_document,
                        DOCUMENT_HINT,
                        false,
                        half,
                    );
                },
            );
            ui.add_space(SPACE_SM);
            widgets::text_field(
                ui,
                &p,
                &t(keys::FIELD_ADDRESS),
                &mut s.issuer_address,
                &t(keys::SETTINGS_ISSUER_ADDRESS_HINT),
                false,
                full,
            );
            ui.add_space(SPACE_SM);
            ui.with_layout(
                egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
                |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(SPACE_MD, SPACE_SM);
                    widgets::text_field(
                        ui,
                        &p,
                        &t(keys::FIELD_PHONE),
                        &mut s.issuer_phone,
                        PHONE_HINT,
                        false,
                        half,
                    );
                    widgets::text_field(
                        ui,
                        &p,
                        &t(keys::FIELD_EMAIL),
                        &mut s.issuer_email,
                        &t(keys::SETTINGS_ISSUER_EMAIL_HINT),
                        false,
                        half,
                    );
                },
            );
        });
    }
}

fn choice_button(
    ui: &mut Ui,
    p: &crate::ui::theme::Palette,
    label: &str,
    selected: bool,
) -> egui::Response {
    let (fill, stroke, fg) = if selected {
        (p.accent_soft, Stroke::new(1.5_f32, p.accent), p.text)
    } else {
        (p.surface_alt, Stroke::new(1.0_f32, p.border), p.text_muted)
    };
    ui.add(
        Button::new(RichText::new(label).color(fg))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(8))
            .min_size(Vec2::new(110.0, 36.0)),
    )
}
