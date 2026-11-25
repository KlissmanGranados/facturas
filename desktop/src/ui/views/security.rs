use egui::{RichText, TextureOptions, Ui, Vec2};

use crate::application::login_flow::is_code;
use crate::application::ports::MfaSetup;
use crate::application::security::{EmailStatus, can_set_up, email_status};
use crate::domain::User;
use crate::i18n::{keys, t, t_with};
use crate::ui::app::FacturadorApp;
use crate::ui::theme::{SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::{ids, qr, widgets};

const QR_SIZE: f32 = 200.0;
const FIELD_WIDTH: f32 = 280.0;
const CODE_HINT: &str = "123456";

/// What the user did in the Security section this frame.
#[derive(Default)]
struct Actions {
    edit_email: bool,
    cancel_email: bool,
    save_email: bool,
    verify_email: bool,
    resend_email: bool,
    start_setup: bool,
    cancel_setup: bool,
    copy_secret: bool,
    enable: bool,
    start_disable: bool,
    cancel_disable: bool,
    send_disable_code: bool,
    disable: bool,
}

impl FacturadorApp {
    /// Settings > Security: recovery email and two-step verification.
    pub(crate) fn security_section(&mut self, ui: &mut Ui) {
        let Some(user) = self.session.as_ref().map(|s| s.user.clone()) else {
            return;
        };
        let p = self.palette;
        let mut actions = Actions::default();
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &p, &t(keys::SETTINGS_SECURITY));
            ui.label(RichText::new(t(keys::SECURITY_SUBTITLE)).color(p.text_muted));
            ui.add_space(SPACE_MD);
            self.email_block(ui, &user, &mut actions);
            ui.add_space(SPACE_MD);
            widgets::hairline(ui, &p);
            ui.add_space(SPACE_MD);
            self.mfa_block(ui, &user, &mut actions);
            if let Some(error) = &self.security.error {
                ui.add_space(SPACE_MD);
                widgets::inline_alert(ui, &p, error);
            }
        });
        self.apply_security_actions(ui.ctx(), actions);
    }

    fn email_block(&mut self, ui: &mut Ui, user: &User, actions: &mut Actions) {
        let p = self.palette;
        let status = email_status(user);
        ui.label(
            RichText::new(t(keys::SECURITY_EMAIL_TITLE))
                .strong()
                .color(p.text),
        );
        ui.label(RichText::new(t(keys::SECURITY_EMAIL_HINT)).color(p.text_muted));
        ui.add_space(SPACE_SM);
        ui.horizontal(|ui| {
            match (&user.email, status) {
                (Some(email), EmailStatus::Verified) => {
                    ui.label(RichText::new(email).color(p.text));
                    widgets::badge(
                        ui,
                        &t(keys::SECURITY_EMAIL_VERIFIED),
                        p.success,
                        p.success_soft,
                    );
                }
                (Some(email), _) => {
                    ui.label(RichText::new(email).color(p.text));
                    widgets::badge(
                        ui,
                        &t(keys::SECURITY_EMAIL_UNVERIFIED),
                        p.warning,
                        p.warning_soft,
                    );
                }
                (None, _) => {
                    ui.label(RichText::new(t(keys::SECURITY_EMAIL_NONE)).color(p.text_muted));
                }
            }
            if !self.security.editing_email {
                let label = if user.email.is_some() {
                    keys::SECURITY_EMAIL_CHANGE
                } else {
                    keys::SECURITY_EMAIL_ADD
                };
                // Changing the email is refused while the second factor is on.
                if ui
                    .add_enabled(!user.mfa_enabled, widgets::secondary_button(&p, &t(label)))
                    .clicked()
                {
                    actions.edit_email = true;
                }
            }
        });
        if self.security.editing_email {
            ui.add_space(SPACE_SM);
            widgets::text_field(
                ui,
                &p,
                &t(keys::SECURITY_EMAIL_FIELD),
                &mut self.security.email_input,
                &t(keys::SECURITY_EMAIL_PLACEHOLDER),
                true,
                FIELD_WIDTH,
            );
            ui.add_space(SPACE_SM);
            ui.horizontal(|ui| {
                let ready = !self.security.email_input.trim().is_empty();
                if ui
                    .add_enabled(
                        ready,
                        widgets::primary_button(&p, &t(keys::SECURITY_EMAIL_SEND_CODE)),
                    )
                    .clicked()
                {
                    actions.save_email = true;
                }
                if ui
                    .add(widgets::secondary_button(&p, &t(keys::ACTION_CANCEL)))
                    .clicked()
                {
                    actions.cancel_email = true;
                }
            });
        } else if status == EmailStatus::Unverified {
            ui.add_space(SPACE_SM);
            widgets::text_field(
                ui,
                &p,
                &t(keys::SECURITY_EMAIL_CODE),
                &mut self.security.email_code,
                CODE_HINT,
                true,
                FIELD_WIDTH,
            );
            ui.add_space(SPACE_SM);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        is_code(&self.security.email_code),
                        widgets::primary_button(&p, &t(keys::SECURITY_EMAIL_VERIFY)),
                    )
                    .clicked()
                {
                    actions.verify_email = true;
                }
                if ui
                    .add(widgets::secondary_button(
                        &p,
                        &t(keys::SECURITY_EMAIL_RESEND),
                    ))
                    .clicked()
                {
                    actions.resend_email = true;
                }
            });
        }
    }

    fn mfa_block(&mut self, ui: &mut Ui, user: &User, actions: &mut Actions) {
        let p = self.palette;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(t(keys::SECURITY_MFA_TITLE))
                    .strong()
                    .color(p.text),
            );
            if user.mfa_enabled {
                widgets::badge(ui, &t(keys::SECURITY_MFA_ON), p.success, p.success_soft);
            } else {
                widgets::badge(ui, &t(keys::SECURITY_MFA_OFF), p.text_muted, p.surface_alt);
            }
        });
        ui.label(RichText::new(t(keys::SECURITY_MFA_HINT)).color(p.text_muted));
        ui.add_space(SPACE_SM);
        if user.mfa_enabled {
            self.disable_block(ui, actions);
        } else if self.security.setup.is_some() {
            self.setup_block(ui, actions);
        } else if can_set_up(user) {
            if ui
                .add(widgets::primary_button(&p, &t(keys::SECURITY_MFA_START)))
                .clicked()
            {
                actions.start_setup = true;
            }
        } else {
            ui.label(RichText::new(t(keys::SECURITY_MFA_NEEDS_EMAIL)).color(p.warning));
        }
    }

    fn setup_block(&mut self, ui: &mut Ui, actions: &mut Actions) {
        let p = self.palette;
        let Some(secret) = self.security.setup.as_ref().map(|s| s.secret.clone()) else {
            return;
        };
        ui.label(RichText::new(t(keys::SECURITY_MFA_SCAN)).color(p.text));
        ui.add_space(SPACE_SM);
        match &self.security_qr {
            Some(texture) => {
                ui.add(
                    egui::Image::from_texture(egui::load::SizedTexture::from_handle(texture))
                        .fit_to_exact_size(Vec2::splat(QR_SIZE)),
                );
            }
            None => {
                ui.label(RichText::new(t(keys::SECURITY_MFA_QR_FAILED)).color(p.warning));
            }
        }
        ui.add_space(SPACE_SM);
        widgets::field_label(ui, &p, &t(keys::SECURITY_MFA_SECRET), false);
        ui.horizontal(|ui| {
            let mut shown = secret.as_str();
            ui.add(
                egui::TextEdit::singleline(&mut shown)
                    .desired_width(FIELD_WIDTH)
                    .font(egui::TextStyle::Monospace),
            );
            if ui
                .add(widgets::secondary_button(&p, &t(keys::SECURITY_MFA_COPY)))
                .clicked()
            {
                actions.copy_secret = true;
            }
            if self.security.copied {
                ui.label(RichText::new(t(keys::SECURITY_MFA_COPIED)).color(p.success));
            }
        });
        ui.add_space(SPACE_MD);
        ui.label(RichText::new(t(keys::SECURITY_MFA_ENABLE_HINT)).color(p.text_muted));
        ui.add_space(SPACE_SM);
        widgets::secret_field(
            ui,
            &p,
            &t(keys::SECURITY_MFA_PASSWORD),
            &mut self.security.enable_password,
            true,
            FIELD_WIDTH,
        );
        ui.add_space(SPACE_SM);
        widgets::text_field(
            ui,
            &p,
            &t(keys::SECURITY_MFA_CODE),
            &mut self.security.mfa_code,
            CODE_HINT,
            true,
            FIELD_WIDTH,
        );
        ui.add_space(SPACE_SM);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.security.can_enable(),
                    widgets::primary_button(&p, &t(keys::SECURITY_MFA_ENABLE)),
                )
                .clicked()
            {
                actions.enable = true;
            }
            if ui
                .add(widgets::secondary_button(&p, &t(keys::ACTION_CANCEL)))
                .clicked()
            {
                actions.cancel_setup = true;
            }
        });
    }

    fn disable_block(&mut self, ui: &mut Ui, actions: &mut Actions) {
        let p = self.palette;
        if !self.security.disabling {
            if ui
                .add(widgets::danger_button(&p, &t(keys::SECURITY_MFA_DISABLE)))
                .clicked()
            {
                actions.start_disable = true;
            }
            return;
        }
        ui.label(RichText::new(t(keys::SECURITY_MFA_DISABLE_HINT)).color(p.text_muted));
        ui.add_space(SPACE_SM);
        widgets::secret_field(
            ui,
            &p,
            &t(keys::SECURITY_MFA_PASSWORD),
            &mut self.security.disable_password,
            true,
            FIELD_WIDTH,
        );
        ui.add_space(SPACE_SM);
        if let Some(hint) = self.security.disable_sent_to.clone() {
            ui.label(
                RichText::new(t_with(
                    keys::SECURITY_MFA_DISABLE_SENT,
                    &[(keys::P_EMAIL, &hint)],
                ))
                .color(p.text_muted),
            );
            ui.add_space(SPACE_SM);
            widgets::text_field(
                ui,
                &p,
                &t(keys::SECURITY_MFA_DISABLE_EMAIL_CODE),
                &mut self.security.disable_code,
                CODE_HINT,
                true,
                FIELD_WIDTH,
            );
            ui.add_space(SPACE_SM);
        }
        ui.horizontal(|ui| {
            let send_label = if self.security.disable_sent_to.is_some() {
                keys::SECURITY_MFA_DISABLE_RESEND
            } else {
                keys::SECURITY_MFA_DISABLE_SEND
            };
            if ui
                .add_enabled(
                    self.security.can_send_disable_code(),
                    widgets::secondary_button(&p, &t(send_label)),
                )
                .clicked()
            {
                actions.send_disable_code = true;
            }
            if ui
                .add_enabled(
                    self.security.can_disable(),
                    widgets::danger_button(&p, &t(keys::SECURITY_MFA_DISABLE)),
                )
                .clicked()
            {
                actions.disable = true;
            }
            if ui
                .add(widgets::secondary_button(&p, &t(keys::ACTION_CANCEL)))
                .clicked()
            {
                actions.cancel_disable = true;
            }
        });
    }

    fn apply_security_actions(&mut self, ctx: &egui::Context, a: Actions) {
        if a.edit_email {
            let current = self.session.as_ref().and_then(|s| s.user.email.clone());
            self.security.edit_email(current.as_deref());
        }
        if a.cancel_email {
            self.security.cancel_email();
        }
        if a.save_email {
            let email = self.security.email_input.clone();
            self.send_email_code(&email);
        }
        if a.resend_email
            && let Some(email) = self.session.as_ref().and_then(|s| s.user.email.clone())
        {
            self.send_email_code(&email);
        }
        if a.verify_email {
            let result = self
                .security_service
                .verify_email(&self.security.email_code);
            if let Some(user) = self.security_result(result) {
                self.security.email_verified();
                self.set_user(user);
                self.toast_ok(t(keys::SECURITY_EMAIL_VERIFIED_TOAST));
            }
        }
        if a.start_setup {
            let result = self.security_service.start_setup();
            if let Some(setup) = self.security_result(result) {
                self.show_setup(ctx, setup);
            }
        }
        if a.cancel_setup {
            self.security.cancel_setup();
            self.security_qr = None;
        }
        if a.copy_secret {
            if let Some(setup) = &self.security.setup {
                ctx.copy_text(setup.secret.clone());
            }
            self.security.mark_copied();
        }
        if a.enable {
            let result = self
                .security_service
                .enable(&self.security.enable_password, &self.security.mfa_code);
            if let Some(user) = self.security_result(result) {
                self.security.mfa_enabled();
                self.security_qr = None;
                self.set_user(user);
                self.toast_ok(t(keys::SECURITY_MFA_ENABLED_TOAST));
            }
        }
        if a.start_disable {
            self.security.start_disable();
        }
        if a.cancel_disable {
            self.security.cancel_disable();
        }
        if a.send_disable_code {
            let result = self.security_service.send_disable_code();
            if let Some(sent) = self.security_result(result) {
                self.security.disable_code_sent(sent.email_hint);
            }
        }
        if a.disable {
            let result = self
                .security_service
                .disable(&self.security.disable_password, &self.security.disable_code);
            if let Some(user) = self.security_result(result) {
                self.security.mfa_disabled();
                self.set_user(user);
                self.toast_ok(t(keys::SECURITY_MFA_DISABLED_TOAST));
            }
        }
    }

    fn send_email_code(&mut self, email: &str) {
        let result = self.security_service.set_email(email);
        if let Some(user) = self.security_result(result) {
            let sent_to = user.email.clone().unwrap_or_default();
            self.security.email_saved();
            self.set_user(user);
            self.toast_ok(t_with(
                keys::SECURITY_EMAIL_CODE_SENT,
                &[(keys::P_EMAIL, &sent_to)],
            ));
        }
    }

    fn show_setup(&mut self, ctx: &egui::Context, setup: MfaSetup) {
        self.security_qr = qr::decode_png_base64(&setup.qr_png_base64)
            .ok()
            .map(|image| ctx.load_texture(ids::MFA_QR, image, TextureOptions::NEAREST));
        self.security.setup_started(setup);
    }

    fn set_user(&mut self, user: User) {
        if let Some(session) = self.session.as_mut() {
            session.user = user;
        }
    }

    /// Keeps a failure inside the Security card instead of a toast.
    fn security_result<T>(&mut self, result: crate::application::ports::AppResult<T>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                self.security.error = self.fail(error);
                None
            }
        }
    }

    /// The notice shown after a recovery login turned the second factor off.
    pub(crate) fn security_notice(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let Some(notice) = self.security.notice.clone() else {
            return;
        };
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(crate::ui::icons::with_icon(
                    crate::ui::icons::ERROR,
                    &notice,
                ))
                .color(p.warning),
            );
        });
        ui.add_space(SPACE_LG);
    }
}
