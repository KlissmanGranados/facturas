use std::time::Instant;

use egui::{RichText, Ui};

use crate::domain::export::{ERROR_EXPIRED, next_reload_in};
use crate::domain::format;
use crate::domain::{Export, ExportStatus};
use crate::i18n::{self, keys, t, t_with};
use crate::ui::app::{Confirm, ConfirmAction, FacturadorApp};
use crate::ui::theme::{Palette, SPACE_SM};
use crate::ui::{icons, ids, labels, widgets};

enum ExportAction {
    Refresh,
    Download(i64),
    Delete(i64, String),
}

fn export_status_badge(ui: &mut Ui, p: &Palette, status: ExportStatus) {
    let (fg, bg) = match status {
        ExportStatus::Processing => (p.warning, p.warning_soft),
        ExportStatus::Finished => (p.success, p.success_soft),
        ExportStatus::Failed => (p.danger, p.danger_soft),
        ExportStatus::Expired => (p.text_muted, p.surface_alt),
    };
    widgets::badge(ui, &labels::export_status(status), fg, bg);
}

fn size_text(export: &Export) -> String {
    export
        .size_bytes
        .map(|bytes| format::file_size(bytes, i18n::locale()))
        .unwrap_or_else(|| icons::EMPTY_CELL.to_string())
}

/// The "available until" cell: `expires_at` in the given zone with the same
/// format as the request date, or the empty-cell dash when there is none.
fn available_until_in<Tz: chrono::TimeZone>(export: &Export, zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    export
        .expires_at
        .as_deref()
        .map(|at| format::display_timestamp_in(at, zone))
        .unwrap_or_else(|| icons::EMPTY_CELL.to_string())
}

fn available_until(export: &Export) -> String {
    available_until_in(export, &chrono::Local)
}

impl FacturadorApp {
    pub(crate) fn exports_view(&mut self, ui: &mut Ui) {
        self.poll_exports(ui.ctx());
        let p = self.palette;
        let mut action = None;
        widgets::page_header(
            ui,
            &p,
            &t(keys::NAV_EXPORTS),
            &t(keys::EXPORTS_SUBTITLE),
            |ui| {
                if ui
                    .add(widgets::secondary_button(
                        &p,
                        &icons::with_icon(icons::RESET, &t(keys::EXPORTS_REFRESH)),
                    ))
                    .clicked()
                {
                    action = Some(ExportAction::Refresh);
                }
            },
        );

        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                widgets::section_title(ui, &p, &t(keys::EXPORTS_LIST));
                widgets::badge(
                    ui,
                    &self.exports.list.len().to_string(),
                    p.accent_hover,
                    p.accent_soft,
                );
            });
            if crate::domain::export::should_poll(&self.exports.list) {
                ui.label(RichText::new(t(keys::EXPORTS_PROCESSING_HINT)).color(p.text_muted));
            }
            ui.add_space(SPACE_SM);
            if self.exports.list.is_empty() {
                widgets::empty_state(
                    ui,
                    &p,
                    icons::DOWNLOAD,
                    &t(keys::EXPORTS_EMPTY_TITLE),
                    &t(keys::EXPORTS_EMPTY_MESSAGE),
                );
                return;
            }
            egui::Grid::new(ids::EXPORTS_TABLE)
                .num_columns(8)
                .striped(true)
                .spacing([18.0, 10.0])
                .min_col_width(60.0)
                .show(ui, |ui| {
                    for key in [
                        keys::EXPORTS_COL_FILE,
                        keys::EXPORTS_COL_DIRECTION,
                        keys::EXPORTS_COL_REQUESTED,
                        keys::EXPORTS_COL_INVOICES,
                        keys::EXPORTS_COL_SIZE,
                        keys::EXPORTS_COL_AVAILABLE_UNTIL,
                        keys::COL_STATUS,
                        keys::COL_ACTIONS,
                    ] {
                        widgets::th(ui, &p, &t(key));
                    }
                    ui.end_row();
                    for export in &self.exports.list {
                        ui.label(RichText::new(&export.file_name).strong());
                        ui.label(
                            RichText::new(labels::direction(export.direction)).color(p.text_muted),
                        );
                        ui.label(
                            RichText::new(format::display_local_timestamp(&export.created_at))
                                .color(p.text_muted),
                        );
                        ui.label(export.invoice_count.to_string());
                        ui.label(RichText::new(size_text(export)).color(p.text_muted));
                        ui.label(RichText::new(available_until(export)).color(p.text_muted));
                        let status = ui
                            .horizontal(|ui| export_status_badge(ui, &p, export.status))
                            .response;
                        match export.status {
                            ExportStatus::Failed => {
                                status.on_hover_text(t(keys::EXPORTS_FAILED_TIP));
                            }
                            ExportStatus::Expired => {
                                status.on_hover_text(t(keys::EXPORTS_EXPIRED_TIP));
                            }
                            ExportStatus::Processing | ExportStatus::Finished => {}
                        }
                        ui.horizontal(|ui| {
                            if export.is_downloadable()
                                && ui
                                    .add(widgets::secondary_button(
                                        &p,
                                        &icons::with_icon(
                                            icons::DOWNLOAD,
                                            &t(keys::EXPORTS_DOWNLOAD),
                                        ),
                                    ))
                                    .clicked()
                            {
                                action = Some(ExportAction::Download(export.id));
                            }
                            if ui
                                .add(widgets::danger_button(&p, &t(keys::EXPORTS_DELETE)))
                                .clicked()
                            {
                                action =
                                    Some(ExportAction::Delete(export.id, export.file_name.clone()));
                            }
                        });
                        ui.end_row();
                    }
                });
        });

        match action {
            Some(ExportAction::Refresh) => self.load_exports(),
            Some(ExportAction::Download(id)) => self.download_export(id),
            Some(ExportAction::Delete(id, name)) => {
                self.confirm = Some(Confirm {
                    title: t(keys::CONFIRM_DELETE_EXPORT_TITLE),
                    message: t_with(
                        keys::CONFIRM_DELETE_EXPORT_MESSAGE,
                        &[(keys::P_NAME, &name)],
                    ),
                    confirm_label: t(keys::EXPORTS_DELETE),
                    action: ConfirmAction::DeleteExport(id),
                });
            }
            None => {}
        }
    }

    /// Loads the list the first time the view is drawn (or after it was
    /// invalidated) and reloads it every few seconds while an export is
    /// processing, asking egui to repaint when the next reload is due.
    fn poll_exports(&mut self, ctx: &egui::Context) {
        let due = match self.exports.loaded_at {
            None => true,
            Some(at) => match next_reload_in(&self.exports.list, at.elapsed()) {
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
        // The first load of the view counts as asked for by the user; the
        // timed reloads afterwards are automatic.
        self.reload_exports(self.exports.loaded_at.is_none());
        if let Some(wait) = next_reload_in(&self.exports.list, std::time::Duration::ZERO) {
            ctx.request_repaint_after(wait);
        }
    }

    /// Reloads the user's exports for the active account because the user
    /// asked for it (opening the view, refresh, after a delete or download):
    /// a failure is always reported.
    pub(crate) fn load_exports(&mut self) {
        self.reload_exports(true);
    }

    /// Reloads the user's exports for the active account. The load time is
    /// kept even when it fails so a broken server is not retried every frame,
    /// and a failing automatic reload is reported once per outage instead of
    /// on every poll.
    fn reload_exports(&mut self, user_initiated: bool) {
        let Some(account) = self.account() else {
            return;
        };
        let result = self.export_service.all(&account);
        self.exports.loaded_at = Some(Instant::now());
        match result {
            Ok(list) => {
                self.exports.outage.succeeded();
                self.exports.list = list;
            }
            Err(error) => {
                if self.exports.outage.failed(user_initiated) {
                    self.report(error);
                } else {
                    // Still lets an expired session sign the user out.
                    let _ = self.fail(error);
                }
            }
        }
    }

    /// Checks that the export is still finished, asks where to save it
    /// (suggesting its file name) and downloads it from the server.
    fn download_export(&mut self, export_id: i64) {
        let Some(account) = self.account() else {
            return;
        };
        let current = self.export_service.get(&account, export_id);
        let Some(export) = self.take(current) else {
            self.load_exports();
            return;
        };
        if !export.is_downloadable() {
            self.load_exports();
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_title(t(keys::EXPORTS_DIALOG_TITLE))
            .set_file_name(&export.file_name)
            .add_filter(
                t(keys::EXPORT_FILTER_ZIP),
                &[crate::infrastructure::files::ZIP_EXTENSION],
            )
            .save_file()
        else {
            return;
        };
        match self.export_service.save(&account, export_id, &path) {
            Ok(()) => self.toast_ok(t_with(
                keys::TOAST_EXPORT_SAVED,
                &[(keys::P_PATH, &path.display().to_string())],
            )),
            Err(error) => {
                // The 48 h sweep can delete the file between the check above
                // and the download (`410 export.expired`): show the server's
                // message and reload so the row shows it as expired.
                let expired = error.has_code(ERROR_EXPIRED);
                self.report(error);
                if expired {
                    self.load_exports();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_expiry(expires_at: Option<&str>) -> Export {
        Export {
            id: 1,
            status: ExportStatus::Finished,
            expires_at: expires_at.map(str::to_string),
            ..Export::default()
        }
    }

    #[test]
    fn available_until_uses_the_request_date_format_or_a_dash() {
        assert_eq!(available_until_in(&with_expiry(None), &chrono::Utc), "—");
        assert_eq!(
            available_until_in(&with_expiry(Some("2026-11-23T19:30:04Z")), &chrono::Utc),
            "23/11/2026 19:30"
        );
        let caracas = chrono::FixedOffset::west_opt(4 * 3600).unwrap();
        assert_eq!(
            available_until_in(&with_expiry(Some("2026-11-23T19:30:04Z")), &caracas),
            format::display_timestamp_in("2026-11-23T19:30:04Z", &caracas)
        );
        assert_eq!(
            available_until(&with_expiry(Some("2026-11-23T19:30:04Z"))),
            format::display_local_timestamp("2026-11-23T19:30:04Z")
        );
    }
}
