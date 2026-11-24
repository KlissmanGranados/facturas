use egui::{RichText, Ui};

use crate::domain::format;
use crate::i18n::{keys, t, t_with};
use crate::ui::app::{Confirm, ConfirmAction, FacturadorApp};
use crate::ui::theme::{SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::{icons, ids, widgets};

const DATE_PREFIX_LEN: usize = 10;

enum SharingAction {
    Grant,
    Revoke(i64, String),
    Open(i64),
}

fn short_date(timestamp: &str) -> String {
    format::display_date(&timestamp.chars().take(DATE_PREFIX_LEN).collect::<String>())
}

impl FacturadorApp {
    pub(crate) fn sharing_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut action = None;
        widgets::page_header(
            ui,
            &p,
            &t(keys::NAV_SHARING),
            &t(keys::SHARING_SUBTITLE),
            |_| {},
        );

        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &p, &t(keys::SHARING_GRANT_TITLE));
            ui.label(RichText::new(t(keys::SHARING_GRANT_HINT)).color(p.text_muted));
            ui.add_space(SPACE_MD);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = SPACE_MD;
                let field = widgets::text_field(
                    ui,
                    &p,
                    &t(keys::LOGIN_USERNAME),
                    &mut self.sharing.username,
                    &t(keys::SHARING_USERNAME_HINT),
                    true,
                    320.0,
                );
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter)) && field.lost_focus();
                ui.vertical(|ui| {
                    let spacer =
                        ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y;
                    ui.add_space(spacer);
                    let ready = !self.sharing.username.trim().is_empty();
                    let clicked = ui
                        .add_enabled(
                            ready,
                            widgets::primary_button(
                                &p,
                                &icons::with_icon(icons::SHARE, &t(keys::SHARING_GRANT_ACTION)),
                            ),
                        )
                        .clicked();
                    if clicked || (enter && ready) {
                        action = Some(SharingAction::Grant);
                    }
                });
            });
            if let Some(error) = &self.sharing.error {
                ui.add_space(SPACE_SM);
                widgets::inline_alert(ui, &p, error);
            }
        });
        ui.add_space(SPACE_LG);

        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::section_title(ui, &p, &t(keys::SHARING_READERS_TITLE));
                widgets::badge(
                    ui,
                    &self.sharing.grants.len().to_string(),
                    p.accent_hover,
                    p.accent_soft,
                );
            });
            ui.add_space(SPACE_SM);
            if self.sharing.grants.is_empty() {
                widgets::empty_state(
                    ui,
                    &p,
                    icons::READ_ONLY,
                    &t(keys::SHARING_READERS_EMPTY_TITLE),
                    &t(keys::SHARING_READERS_EMPTY_MESSAGE),
                );
                return;
            }
            egui::Grid::new(ids::GRANTS_TABLE)
                .num_columns(4)
                .striped(true)
                .spacing([18.0, 10.0])
                .min_col_width(60.0)
                .show(ui, |ui| {
                    for key in [
                        keys::USERS_COL_NAME,
                        keys::LOGIN_USERNAME,
                        keys::SHARING_COL_SINCE,
                        keys::COL_ACTIONS,
                    ] {
                        widgets::th(ui, &p, &t(key));
                    }
                    ui.end_row();
                    for grant in &self.sharing.grants {
                        ui.label(RichText::new(&grant.reader.display_name).strong());
                        ui.label(RichText::new(&grant.reader.username).color(p.text_muted));
                        ui.label(RichText::new(short_date(&grant.created_at)).color(p.text_muted));
                        if ui
                            .add(widgets::danger_button(&p, &t(keys::SHARING_REVOKE)))
                            .clicked()
                        {
                            action = Some(SharingAction::Revoke(
                                grant.reader.id,
                                grant.reader.display_name.clone(),
                            ));
                        }
                        ui.end_row();
                    }
                });
        });
        ui.add_space(SPACE_LG);

        let shared: Vec<_> = self
            .session
            .as_ref()
            .map(|s| s.shared_with_me().cloned().collect())
            .unwrap_or_default();
        let active = self.account().map(|a| a.id());
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::section_title(ui, &p, &t(keys::SHARING_SHARED_TITLE));
                widgets::badge(ui, &shared.len().to_string(), p.accent_hover, p.accent_soft);
            });
            ui.label(RichText::new(t(keys::SHARING_SHARED_HINT)).color(p.text_muted));
            ui.add_space(SPACE_SM);
            if shared.is_empty() {
                widgets::empty_state(
                    ui,
                    &p,
                    icons::PEOPLE,
                    &t(keys::SHARING_SHARED_EMPTY_TITLE),
                    &t(keys::SHARING_SHARED_EMPTY_MESSAGE),
                );
                return;
            }
            egui::Grid::new(ids::SHARED_TABLE)
                .num_columns(3)
                .striped(true)
                .spacing([18.0, 10.0])
                .min_col_width(60.0)
                .show(ui, |ui| {
                    for key in [
                        keys::USERS_COL_NAME,
                        keys::LOGIN_USERNAME,
                        keys::COL_ACTIONS,
                    ] {
                        widgets::th(ui, &p, &t(key));
                    }
                    ui.end_row();
                    for account in &shared {
                        ui.label(RichText::new(&account.owner.display_name).strong());
                        ui.label(RichText::new(&account.owner.username).color(p.text_muted));
                        if active == Some(account.id()) {
                            widgets::badge(ui, &t(keys::SHARING_OPENED), p.success, p.success_soft);
                        } else if ui
                            .add(widgets::secondary_button(&p, &t(keys::SHARING_OPEN)))
                            .clicked()
                        {
                            action = Some(SharingAction::Open(account.id()));
                        }
                        ui.end_row();
                    }
                });
        });

        match action {
            Some(SharingAction::Grant) => self.grant_access(),
            Some(SharingAction::Revoke(reader_id, name)) => {
                self.confirm = Some(Confirm {
                    title: t(keys::SHARING_REVOKE_TITLE),
                    message: t_with(keys::SHARING_REVOKE_MESSAGE, &[(keys::P_NAME, &name)]),
                    confirm_label: t(keys::SHARING_REVOKE),
                    action: ConfirmAction::RevokeReader(reader_id),
                });
            }
            Some(SharingAction::Open(id)) => self.switch_account(id),
            None => {}
        }
    }

    fn grant_access(&mut self) {
        let username = self.sharing.username.trim().to_string();
        match self.account_service.grant(&username) {
            Ok(grant) => {
                self.sharing.username.clear();
                self.sharing.error = None;
                self.toast_ok(t_with(
                    keys::TOAST_ACCESS_GRANTED,
                    &[(keys::P_NAME, &grant.reader.display_name)],
                ));
                self.load_sharing();
            }
            Err(error) => {
                if let Some(text) = self.fail(error) {
                    self.sharing.error = Some(text);
                }
            }
        }
    }
}
