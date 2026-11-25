use std::time::Instant;

use egui::{RichText, Ui};

use crate::domain::backup::{
    Backup, BackupStatus, DEFAULT_TIMEZONE, ERROR_ALREADY_RUNNING, Frequency, MAX_DAY_OF_MONTH,
    MAX_RETENTION, MIN_DAY_OF_MONTH, MIN_RETENTION, Weekday, has_active_backup, next_reload_in,
};
use crate::domain::format;
use crate::i18n::{self, keys, t, t_with};
use crate::ui::app::{Confirm, ConfirmAction, FacturadorApp};
use crate::ui::theme::{Palette, SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::{icons, ids, labels, widgets};

const FIELD_WIDTH: f32 = 220.0;
const ARCHIVE_EXTENSION: &str = "gz";
const ERROR_MAX_CHARS: usize = 80;

enum BackupAction {
    Refresh,
    SaveSettings,
    BackUpNow,
    Download(i64),
    Delete(i64, String),
}

fn status_badge(ui: &mut Ui, p: &Palette, status: BackupStatus) {
    let (fg, bg) = match status {
        BackupStatus::Pending | BackupStatus::Running => (p.warning, p.warning_soft),
        BackupStatus::Succeeded => (p.success, p.success_soft),
        BackupStatus::Failed => (p.danger, p.danger_soft),
    };
    widgets::badge(ui, &labels::backup_status(status), fg, bg);
}

fn size_text(backup: &Backup) -> String {
    backup
        .size_bytes
        .map(|bytes| format::file_size(bytes, i18n::locale()))
        .unwrap_or_else(|| icons::EMPTY_CELL.to_string())
}

fn local_time(value: Option<&str>) -> String {
    value
        .map(format::display_local_timestamp)
        .unwrap_or_else(|| icons::EMPTY_CELL.to_string())
}

fn shorten(text: &str) -> String {
    if text.chars().count() <= ERROR_MAX_CHARS {
        return text.to_string();
    }
    let head: String = text.chars().take(ERROR_MAX_CHARS).collect();
    format!("{head}…")
}

fn backup_name(backup: &Backup) -> String {
    backup
        .file_name
        .clone()
        .unwrap_or_else(|| format!("#{}", backup.id))
}

impl FacturadorApp {
    pub(crate) fn backups_view(&mut self, ui: &mut Ui) {
        if !self.is_admin() {
            return;
        }
        self.load_backups_settings_once();
        self.poll_backups(ui.ctx());
        let p = self.palette;
        let mut action = None;
        widgets::page_header(
            ui,
            &p,
            &t(keys::NAV_BACKUPS),
            &t(keys::BACKUPS_SUBTITLE),
            |ui| {
                if ui
                    .add(widgets::secondary_button(
                        &p,
                        &icons::with_icon(icons::RESET, &t(keys::BACKUPS_REFRESH)),
                    ))
                    .clicked()
                {
                    action = Some(BackupAction::Refresh);
                }
            },
        );

        self.settings_card(ui, &mut action);
        ui.add_space(SPACE_LG);
        self.history_card(ui, &mut action);

        match action {
            Some(BackupAction::Refresh) => {
                self.backups.settings_loaded = false;
                self.load_backups();
            }
            Some(BackupAction::SaveSettings) => self.save_backup_settings(),
            Some(BackupAction::BackUpNow) => self.back_up_now(),
            Some(BackupAction::Download(id)) => self.download_backup(id),
            Some(BackupAction::Delete(id, name)) => {
                self.confirm = Some(Confirm {
                    title: t(keys::CONFIRM_DELETE_BACKUP_TITLE),
                    message: t_with(
                        keys::CONFIRM_DELETE_BACKUP_MESSAGE,
                        &[(keys::P_NAME, &name)],
                    ),
                    confirm_label: t(keys::BACKUPS_DELETE),
                    action: ConfirmAction::DeleteBackup(id),
                });
            }
            None => {}
        }
    }

    fn settings_card(&mut self, ui: &mut Ui, action: &mut Option<BackupAction>) {
        let p = self.palette;
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &p, &t(keys::BACKUPS_SCHEDULE));
            let form = &mut self.backups.settings;
            ui.checkbox(&mut form.enabled, t(keys::BACKUPS_ENABLED));
            ui.label(
                RichText::new(t(keys::BACKUPS_ENABLED_HINT))
                    .size(12.5)
                    .color(p.text_muted),
            );
            ui.add_space(SPACE_MD);
            let enabled = form.enabled;
            ui.add_enabled_ui(enabled, |ui| {
                ui.with_layout(
                    egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
                    |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(SPACE_MD, SPACE_SM);
                        ui.vertical(|ui| {
                            widgets::field_label(ui, &p, &t(keys::BACKUPS_FREQUENCY), true);
                            egui::ComboBox::from_id_salt(ids::BACKUP_FREQUENCY)
                                .width(FIELD_WIDTH - 20.0)
                                .selected_text(labels::backup_frequency(form.frequency))
                                .show_ui(ui, |ui| {
                                    for frequency in Frequency::ALL {
                                        ui.selectable_value(
                                            &mut form.frequency,
                                            frequency,
                                            labels::backup_frequency(frequency),
                                        );
                                    }
                                });
                        });
                        match form.frequency {
                            Frequency::Weekly => {
                                let mut day = form.weekday.unwrap_or_default();
                                ui.vertical(|ui| {
                                    widgets::field_label(ui, &p, &t(keys::BACKUPS_WEEKDAY), true);
                                    egui::ComboBox::from_id_salt(ids::BACKUP_WEEKDAY)
                                        .width(FIELD_WIDTH - 20.0)
                                        .selected_text(labels::backup_weekday(day))
                                        .show_ui(ui, |ui| {
                                            for weekday in Weekday::ALL {
                                                ui.selectable_value(
                                                    &mut day,
                                                    weekday,
                                                    labels::backup_weekday(weekday),
                                                );
                                            }
                                        });
                                });
                                form.weekday = Some(day);
                            }
                            Frequency::Monthly => {
                                let mut day = form.day_of_month.unwrap_or(MIN_DAY_OF_MONTH);
                                ui.vertical(|ui| {
                                    widgets::field_label(
                                        ui,
                                        &p,
                                        &t(keys::BACKUPS_DAY_OF_MONTH),
                                        true,
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut day)
                                            .range(MIN_DAY_OF_MONTH..=MAX_DAY_OF_MONTH),
                                    );
                                });
                                form.day_of_month = Some(day);
                            }
                            Frequency::Daily => {}
                        }
                        widgets::text_field(
                            ui,
                            &p,
                            &t(keys::BACKUPS_TIME),
                            &mut form.time,
                            "HH:MM",
                            true,
                            FIELD_WIDTH / 2.0,
                        );
                        widgets::text_field(
                            ui,
                            &p,
                            &t(keys::BACKUPS_TIMEZONE),
                            &mut form.timezone,
                            DEFAULT_TIMEZONE,
                            true,
                            FIELD_WIDTH,
                        );
                        ui.vertical(|ui| {
                            widgets::field_label(ui, &p, &t(keys::BACKUPS_RETENTION), true);
                            ui.add(
                                egui::DragValue::new(&mut form.retention)
                                    .range(MIN_RETENTION..=MAX_RETENTION),
                            );
                        });
                    },
                );
            });
            ui.add_space(SPACE_SM);
            let next = local_time(form.next_run_at.as_deref().filter(|_| form.enabled));
            ui.label(
                RichText::new(format!("{}: {next}", t(keys::BACKUPS_NEXT_RUN))).color(p.text_muted),
            );
            if let Some(error) = &self.backups.settings_error {
                ui.add_space(SPACE_SM);
                widgets::inline_alert(ui, &p, error);
            }
            ui.add_space(SPACE_MD);
            if ui
                .add(widgets::primary_button(&p, &t(keys::BACKUPS_SAVE)))
                .clicked()
            {
                *action = Some(BackupAction::SaveSettings);
            }
        });
    }

    fn history_card(&mut self, ui: &mut Ui, action: &mut Option<BackupAction>) {
        let p = self.palette;
        let busy = has_active_backup(&self.backups.list);
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::section_title(ui, &p, &t(keys::BACKUPS_LIST));
                widgets::badge(
                    ui,
                    &self.backups.list.len().to_string(),
                    p.accent_hover,
                    p.accent_soft,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(!busy, widgets::primary_button(&p, &t(keys::BACKUPS_NOW)))
                        .clicked()
                    {
                        *action = Some(BackupAction::BackUpNow);
                    }
                });
            });
            if busy {
                ui.label(RichText::new(t(keys::BACKUPS_RUNNING_HINT)).color(p.text_muted));
            }
            ui.add_space(SPACE_SM);
            if self.backups.list.is_empty() {
                widgets::empty_state(
                    ui,
                    &p,
                    icons::DOWNLOAD,
                    &t(keys::BACKUPS_EMPTY_TITLE),
                    &t(keys::BACKUPS_EMPTY_MESSAGE),
                );
                return;
            }
            egui::Grid::new(ids::BACKUPS_TABLE)
                .num_columns(7)
                .striped(true)
                .spacing([18.0, 10.0])
                .min_col_width(60.0)
                .show(ui, |ui| {
                    for key in [
                        keys::BACKUPS_COL_KIND,
                        keys::COL_STATUS,
                        keys::BACKUPS_COL_CREATED,
                        keys::BACKUPS_COL_FINISHED,
                        keys::BACKUPS_COL_SIZE,
                        keys::BACKUPS_COL_ERROR,
                        keys::COL_ACTIONS,
                    ] {
                        widgets::th(ui, &p, &t(key));
                    }
                    ui.end_row();
                    for backup in &self.backups.list {
                        ui.label(RichText::new(labels::backup_kind(backup.kind)).strong());
                        ui.horizontal(|ui| status_badge(ui, &p, backup.status));
                        ui.label(
                            RichText::new(format::display_local_timestamp(&backup.created_at))
                                .color(p.text_muted),
                        );
                        ui.label(
                            RichText::new(local_time(backup.finished_at.as_deref()))
                                .color(p.text_muted),
                        );
                        ui.label(RichText::new(size_text(backup)).color(p.text_muted));
                        match backup
                            .error
                            .as_deref()
                            .filter(|_| backup.status == BackupStatus::Failed)
                        {
                            Some(error) => {
                                ui.label(RichText::new(shorten(error)).color(p.danger))
                                    .on_hover_text(error);
                            }
                            None => {
                                ui.label(icons::EMPTY_CELL);
                            }
                        }
                        ui.horizontal(|ui| {
                            if backup.is_downloadable()
                                && ui
                                    .add(widgets::secondary_button(
                                        &p,
                                        &icons::with_icon(
                                            icons::DOWNLOAD,
                                            &t(keys::BACKUPS_DOWNLOAD),
                                        ),
                                    ))
                                    .clicked()
                            {
                                *action = Some(BackupAction::Download(backup.id));
                            }
                            if ui
                                .add_enabled(
                                    backup.is_deletable(),
                                    widgets::danger_button(&p, &t(keys::BACKUPS_DELETE)),
                                )
                                .clicked()
                            {
                                *action =
                                    Some(BackupAction::Delete(backup.id, backup_name(backup)));
                            }
                        });
                        ui.end_row();
                    }
                });
        });
    }

    /// Loads the schedule the first time the view is drawn (or after it was
    /// invalidated). The flag is set even on failure so a broken server is
    /// not retried every frame.
    fn load_backups_settings_once(&mut self) {
        if self.backups.settings_loaded {
            return;
        }
        self.backups.settings_loaded = true;
        let result = self.backup_service.settings();
        if let Some(settings) = self.take(result) {
            self.backups.settings = settings;
        }
    }

    /// Loads the list the first time the view is drawn and reloads it every
    /// few seconds while a backup is pending or running, asking egui to
    /// repaint when the next reload is due.
    fn poll_backups(&mut self, ctx: &egui::Context) {
        let due = match self.backups.loaded_at {
            None => true,
            Some(at) => match next_reload_in(&self.backups.list, at.elapsed()) {
                Some(wait) if wait.is_zero() => true,
                Some(wait) => {
                    ctx.request_repaint_after(wait);
                    false
                }
                None => false,
            },
        };
        if !due {
            return;
        }
        self.reload_backups(self.backups.loaded_at.is_none());
        if let Some(wait) = next_reload_in(&self.backups.list, std::time::Duration::ZERO) {
            ctx.request_repaint_after(wait);
        }
    }

    /// Reloads the list because the user asked for it (refresh, after an
    /// action): a failure is always reported.
    pub(crate) fn load_backups(&mut self) {
        self.reload_backups(true);
    }

    fn reload_backups(&mut self, user_initiated: bool) {
        let result = self.backup_service.all();
        self.backups.loaded_at = Some(Instant::now());
        match result {
            Ok(list) => {
                self.backups.outage.succeeded();
                self.backups.list = list;
            }
            Err(error) => {
                if self.backups.outage.failed(user_initiated) {
                    self.report(error);
                } else {
                    // Still lets an expired session sign the user out.
                    let _ = self.fail(error);
                }
            }
        }
    }

    fn save_backup_settings(&mut self) {
        let form = self.backups.settings.clone();
        if let Err(issue) = form.validate() {
            self.backups.settings_error = Some(labels::backup_settings_issue(issue));
            return;
        }
        match self.backup_service.save_settings(&form) {
            Ok(saved) => {
                self.backups.settings = saved;
                self.backups.settings_error = None;
                self.toast_ok(t(keys::TOAST_BACKUP_SETTINGS_SAVED));
            }
            Err(error) => {
                // 422s are shown next to the form; other failures too, so
                // the user keeps what was typed.
                if let Some(text) = self.fail(error) {
                    self.backups.settings_error = Some(text);
                }
            }
        }
    }

    fn back_up_now(&mut self) {
        match self.backup_service.back_up_now() {
            Ok(_) => {
                self.toast_ok(t(keys::TOAST_BACKUP_QUEUED));
                self.load_backups();
            }
            Err(error) => {
                // The server's message is shown; when another backup is
                // already in progress the reload shows it in the list.
                let in_progress = error.has_code(ERROR_ALREADY_RUNNING);
                self.report(error);
                if in_progress {
                    self.load_backups();
                }
            }
        }
    }

    /// Asks where to save the archive (suggesting its file name) and
    /// downloads it from the server.
    fn download_backup(&mut self, backup_id: i64) {
        let Some(backup) = self
            .backups
            .list
            .iter()
            .find(|b| b.id == backup_id && b.is_downloadable())
        else {
            self.load_backups();
            return;
        };
        let name = backup_name(backup);
        let Some(path) = rfd::FileDialog::new()
            .set_title(t(keys::BACKUPS_DIALOG_TITLE))
            .set_file_name(&name)
            .add_filter(t(keys::BACKUPS_FILTER_ARCHIVE), &[ARCHIVE_EXTENSION])
            .save_file()
        else {
            return;
        };
        match self.backup_service.save(backup_id, &path) {
            Ok(()) => self.toast_ok(t_with(
                keys::TOAST_BACKUP_SAVED,
                &[(keys::P_PATH, &path.display().to_string())],
            )),
            Err(error) => {
                self.report(error);
                self.load_backups();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_errors_are_shortened_and_short_ones_kept() {
        assert_eq!(shorten("pg_dump failed"), "pg_dump failed");
        let long = "x".repeat(ERROR_MAX_CHARS + 20);
        let short = shorten(&long);
        assert_eq!(short.chars().count(), ERROR_MAX_CHARS + 1);
        assert!(short.ends_with('…'));
    }

    #[test]
    fn rows_without_a_file_are_named_by_id_and_sizes_default_to_a_dash() {
        let pending = Backup {
            id: 9,
            ..Backup::default()
        };
        assert_eq!(backup_name(&pending), "#9");
        assert_eq!(size_text(&pending), "—");
        assert_eq!(local_time(None), "—");
        let done = Backup {
            file_name: Some("b.tar.gz".into()),
            size_bytes: Some(2048),
            ..pending
        };
        assert_eq!(backup_name(&done), "b.tar.gz");
        assert_eq!(size_text(&done), "2 KB");
    }
}
