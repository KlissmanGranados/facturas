use egui::{Frame, Margin, RichText};

use crate::application::login_flow::{LoginFlow, is_code};
use crate::domain::Locale;
use crate::i18n::{keys, t, t_with};
use crate::ui::app::FacturadorApp;
use crate::ui::theme::{SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::{icons, ids, labels, widgets};

const CARD_WIDTH: f32 = 420.0;
const TOP_GAP: f32 = 60.0;
const CODE_HINT: &str = "123456";

/// What the user asked for on the login card.
#[derive(Clone, Copy, PartialEq)]
enum LoginAction {
    None,
    Password,
    Code,
    LostFactor,
    ResendEmail,
    Back,
}

impl FacturadorApp {
    pub(crate) fn login_view(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let mut action = LoginAction::None;
        let flow = self.login.flow.clone();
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
                                if flow != LoginFlow::Password {
                                    action = self.second_step(ui, &flow);
                                    return;
                                }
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
                                if clicked || (typed && ready) {
                                    action = LoginAction::Password;
                                }
                            });
                        });
                    });
            });
        if let Some(locale) = locale_choice {
            self.apply_locale(locale);
        }
        match action {
            LoginAction::None => {}
            LoginAction::Password => self.sign_in(ctx),
            LoginAction::Code => self.submit_second_factor(ctx),
            LoginAction::LostFactor | LoginAction::ResendEmail => self.send_recovery_email(),
            LoginAction::Back => self.back_in_login(),
        }
    }

    /// The card after the password: the authenticator code, or the recovery
    /// by email code.
    fn second_step(&mut self, ui: &mut egui::Ui, flow: &LoginFlow) -> LoginAction {
        let p = self.palette;
        let mut action = LoginAction::None;
        ui.label(
            RichText::new(t(keys::LOGIN_MFA_TITLE))
                .size(18.0)
                .strong()
                .color(p.text),
        );
        ui.add_space(SPACE_SM);
        let intro = match flow {
            LoginFlow::Recovery {
                email_hint: None, ..
            } => keys::LOGIN_MFA_RECOVERY_SUBTITLE,
            _ => keys::LOGIN_MFA_SUBTITLE,
        };
        if let Some(hint) = flow.email_hint() {
            ui.label(
                RichText::new(t_with(keys::LOGIN_MFA_EMAIL_SENT, &[(keys::P_EMAIL, hint)]))
                    .color(p.text),
            );
            ui.add_space(SPACE_SM);
            ui.label(RichText::new(t(keys::LOGIN_MFA_RECOVERY_NOTE)).color(p.text_muted));
        } else {
            ui.label(RichText::new(t(intro)).color(p.text_muted));
        }
        ui.add_space(SPACE_MD);
        if flow.can_submit() {
            let width = ui.available_width();
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let field = widgets::text_field(
                ui,
                &p,
                &t(keys::LOGIN_MFA_CODE),
                &mut self.login.code,
                CODE_HINT,
                true,
                width,
            );
            if !field.has_focus() && self.login.code.is_empty() {
                field.request_focus();
            }
            if enter && field.lost_focus() && is_code(&self.login.code) {
                action = LoginAction::Code;
            }
        }
        if let Some(error) = &self.login.error {
            ui.add_space(SPACE_MD);
            widgets::inline_alert(ui, &p, error);
        }
        ui.add_space(SPACE_LG);
        ui.horizontal_wrapped(|ui| {
            if flow.can_submit()
                && ui
                    .add_enabled(
                        is_code(&self.login.code),
                        widgets::primary_button(&p, &t(keys::LOGIN_MFA_VERIFY)),
                    )
                    .clicked()
            {
                action = LoginAction::Code;
            }
            match flow {
                LoginFlow::Code { .. } => {
                    if ui
                        .add(widgets::secondary_button(&p, &t(keys::LOGIN_MFA_LOST)))
                        .clicked()
                    {
                        action = LoginAction::LostFactor;
                    }
                }
                LoginFlow::Recovery { email_hint, .. } => {
                    let label = if email_hint.is_some() {
                        keys::LOGIN_MFA_RESEND_EMAIL
                    } else {
                        keys::LOGIN_MFA_SEND_EMAIL
                    };
                    let button = if email_hint.is_some() {
                        widgets::secondary_button(&p, &t(label))
                    } else {
                        widgets::primary_button(&p, &t(label))
                    };
                    if ui.add(button).clicked() {
                        action = LoginAction::ResendEmail;
                    }
                }
                LoginFlow::Password => {}
            }
            if ui
                .add(widgets::secondary_button(&p, &t(keys::LOGIN_MFA_BACK)))
                .clicked()
            {
                action = LoginAction::Back;
            }
        });
        action
    }
}
