use egui::{Frame, Margin, RichText};

use crate::domain::Locale;
use crate::i18n::{keys, t};
use crate::ui::app::FacturadorApp;
use crate::ui::theme::{SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::{icons, ids, labels, widgets};

const CARD_WIDTH: f32 = 420.0;
const TOP_GAP: f32 = 60.0;

impl FacturadorApp {
    pub(crate) fn login_view(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let mut submit = false;
        let mut locale_choice = None;
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(ids::LOGIN_SCROLL)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_space(TOP_GAP);
                        let pad = ((ui.available_width() - CARD_WIDTH) / 2.0).max(0.0);
                        ui.horizontal_top(|ui| {
                            ui.add_space(pad);
                            widgets::card_column(ui, &p, CARD_WIDTH, |ui| {
                                ui.horizontal(|ui| {
                                    widgets::brand_mark(ui, &p, icons::BRAND);
                                    ui.add_space(SPACE_SM);
                                    ui.label(
                                        RichText::new(t(keys::APP_NAME))
                                            .size(22.0)
                                            .strong()
                                            .color(p.text),
                                    );
                                });
                                ui.add_space(SPACE_SM);
                                ui.label(
                                    RichText::new(t(keys::LOGIN_SUBTITLE)).color(p.text_muted),
                                );
                                ui.add_space(SPACE_MD);
                                let width = ui.available_width();
                                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let server = widgets::text_field(
                                    ui,
                                    &p,
                                    &t(keys::LOGIN_SERVER),
                                    &mut self.login.server_url,
                                    &t(keys::LOGIN_SERVER_HINT),
                                    true,
                                    width,
                                );
                                ui.add_space(SPACE_SM);
                                let username = widgets::text_field(
                                    ui,
                                    &p,
                                    &t(keys::LOGIN_USERNAME),
                                    &mut self.login.username,
                                    &t(keys::LOGIN_USERNAME_HINT),
                                    true,
                                    width,
                                );
                                if self.login.username.is_empty()
                                    && ui.memory(|m| m.focused().is_none())
                                {
                                    username.request_focus();
                                }
                                ui.add_space(SPACE_SM);
                                let password = widgets::secret_field(
                                    ui,
                                    &p,
                                    &t(keys::LOGIN_PASSWORD),
                                    &mut self.login.password,
                                    true,
                                    width,
                                );
                                ui.add_space(SPACE_SM);
                                widgets::field_label(ui, &p, &t(keys::LOGIN_LANGUAGE), false);
                                let mut locale = self.login.locale;
                                egui::ComboBox::from_id_salt(ids::LOGIN_LOCALE)
                                    .width(width - 20.0)
                                    .selected_text(labels::locale_name(locale))
                                    .show_ui(ui, |ui| {
                                        for option in Locale::ALL {
                                            ui.selectable_value(
                                                &mut locale,
                                                option,
                                                labels::locale_name(option),
                                            );
                                        }
                                    });
                                if locale != self.login.locale {
                                    locale_choice = Some(locale);
                                }
                                if let Some(error) = &self.login.error {
                                    ui.add_space(SPACE_MD);
                                    widgets::inline_alert(ui, &p, error);
                                }
                                ui.add_space(SPACE_LG);
                                let ready = !self.login.server_url.trim().is_empty()
                                    && !self.login.username.trim().is_empty()
                                    && !self.login.password.is_empty();
                                let clicked = ui
                                    .add_enabled(
                                        ready,
                                        widgets::primary_button(&p, &t(keys::LOGIN_SUBMIT)),
                                    )
                                    .clicked();
                                let typed = enter
                                    && (server.lost_focus()
                                        || username.lost_focus()
                                        || password.lost_focus());
                                submit = clicked || (typed && ready);
                            });
                        });
                    });
            });
        if let Some(locale) = locale_choice {
            self.apply_locale(locale);
        }
        if submit {
            self.sign_in(ctx);
        }
    }
}
