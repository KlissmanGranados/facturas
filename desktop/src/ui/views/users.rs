use egui::{RichText, Ui};

use crate::domain::format;
use crate::domain::{NewUser, Role};
use crate::i18n::{keys, t, t_with};
use crate::ui::app::FacturadorApp;
use crate::ui::theme::{SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::{icons, ids, labels, widgets};

const DATE_PREFIX_LEN: usize = 10;
const FIELD_WIDTH: f32 = 260.0;

impl FacturadorApp {
    pub(crate) fn users_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        if !self.is_admin() {
            return;
        }
        widgets::page_header(
            ui,
            &p,
            &t(keys::NAV_USERS),
            &t(keys::USERS_SUBTITLE),
            |_| {},
        );

        let mut create = false;
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &p, &t(keys::USERS_NEW));
            ui.label(RichText::new(t(keys::USERS_NEW_HINT)).color(p.text_muted));
            ui.add_space(SPACE_MD);
            let form = &mut self.users.form;
            ui.with_layout(
                egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
                |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(SPACE_MD, SPACE_SM);
                    widgets::text_field(
                        ui,
                        &p,
                        &t(keys::LOGIN_USERNAME),
                        &mut form.username,
                        &t(keys::USERS_USERNAME_HINT),
                        true,
                        FIELD_WIDTH,
                    );
                    widgets::text_field(
                        ui,
                        &p,
                        &t(keys::USERS_COL_NAME),
                        &mut form.display_name,
                        &t(keys::USERS_DISPLAY_NAME_HINT),
                        true,
                        FIELD_WIDTH,
                    );
                    widgets::secret_field(
                        ui,
                        &p,
                        &t(keys::LOGIN_PASSWORD),
                        &mut form.password,
                        true,
                        FIELD_WIDTH,
                    );
                    ui.vertical(|ui| {
                        widgets::field_label(ui, &p, &t(keys::USERS_COL_ROLE), true);
                        egui::ComboBox::from_id_salt(ids::USER_ROLE)
                            .width(FIELD_WIDTH - 20.0)
                            .selected_text(labels::role(form.role))
                            .show_ui(ui, |ui| {
                                for role in Role::ALL {
                                    ui.selectable_value(&mut form.role, role, labels::role(role));
                                }
                            });
                    });
                },
            );
            ui.label(
                RichText::new(t(keys::USERS_PASSWORD_HINT))
                    .size(12.5)
                    .color(p.text_muted),
            );
            if let Some(error) = &self.users.error {
                ui.add_space(SPACE_SM);
                widgets::inline_alert(ui, &p, error);
            }
            ui.add_space(SPACE_MD);
            create = ui
                .add(widgets::primary_button(
                    &p,
                    &icons::with_icon(icons::ADD, &t(keys::USERS_CREATE)),
                ))
                .clicked();
        });
        ui.add_space(SPACE_LG);

        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::section_title(ui, &p, &t(keys::USERS_LIST));
                widgets::badge(
                    ui,
                    &self.users.list.len().to_string(),
                    p.accent_hover,
                    p.accent_soft,
                );
            });
            ui.add_space(SPACE_SM);
            egui::Grid::new(ids::USERS_TABLE)
                .num_columns(4)
                .striped(true)
                .spacing([18.0, 10.0])
                .min_col_width(60.0)
                .show(ui, |ui| {
                    for key in [
                        keys::LOGIN_USERNAME,
                        keys::USERS_COL_NAME,
                        keys::USERS_COL_ROLE,
                        keys::USERS_COL_CREATED,
                    ] {
                        widgets::th(ui, &p, &t(key));
                    }
                    ui.end_row();
                    for user in &self.users.list {
                        ui.label(RichText::new(&user.username).strong());
                        ui.label(&user.display_name);
                        let (fg, bg) = if user.is_admin() {
                            (p.accent_hover, p.accent_soft)
                        } else {
                            (p.text_muted, p.surface_alt)
                        };
                        widgets::badge(ui, &labels::role(user.role), fg, bg);
                        let created: String =
                            user.created_at.chars().take(DATE_PREFIX_LEN).collect();
                        ui.label(RichText::new(format::display_date(&created)).color(p.text_muted));
                        ui.end_row();
                    }
                });
        });

        if create {
            self.create_user();
        }
    }

    fn create_user(&mut self) {
        let result = self.user_service.create(&self.users.form);
        match result {
            Ok(user) => {
                self.users.form = NewUser::default();
                self.users.error = None;
                self.toast_ok(t_with(
                    keys::TOAST_USER_CREATED,
                    &[(keys::P_NAME, &user.username)],
                ));
                self.load_users();
            }
            Err(error) => {
                if let Some(text) = self.fail(error) {
                    self.users.error = Some(text);
                }
            }
        }
    }
}
