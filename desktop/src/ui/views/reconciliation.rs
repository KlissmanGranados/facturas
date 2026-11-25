use egui::{Margin, RichText, Ui};

use super::banks::amount_text;
use crate::application::banks::LinkOutcome;
use crate::domain::Invoice;
use crate::domain::InvoiceDirection;
use crate::domain::InvoiceStatus;
use crate::domain::bank::{BankMovement, CandidateQuery, InvoiceLinks, money};
use crate::domain::format;
use crate::i18n::{keys, t, t_with};
use crate::ui::app::{Confirm, ConfirmAction, FacturadorApp};
use crate::ui::date_field::date_field;
use crate::ui::theme::{Palette, SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::{icons, ids, widgets};

const PICKER_FIELD_WIDTH: f32 = 170.0;

/// The movement picker of an invoice.
pub(crate) struct PickerState {
    /// The saved invoice the movement is linked to.
    pub invoice: Invoice,
    pub query: CandidateQuery,
    pub candidates: Vec<BankMovement>,
    pub mark_paid: bool,
    pub error: Option<String>,
}

/// A link waiting for the user to accept an amount that does not match.
pub(crate) struct MismatchState {
    pub invoice_id: i64,
    pub movement: BankMovement,
    pub mark_paid: bool,
    pub expected_cents: Option<i64>,
    pub actual_cents: Option<i64>,
    pub message: String,
}

/// The bank links of the invoice open in the editor or the detail, loaded
/// the first time they are drawn (`invoice_id` records for which invoice).
#[derive(Default)]
pub(crate) struct ReconState {
    pub invoice_id: Option<i64>,
    pub links: InvoiceLinks,
    pub error: Option<String>,
    pub picker: Option<PickerState>,
    pub mismatch: Option<MismatchState>,
}

enum LinkAction {
    Pick,
    Unlink(i64, String),
}

impl FacturadorApp {
    /// Loads the links of the invoice when they are not the ones in memory.
    pub(crate) fn load_recon_if_needed(&mut self, invoice_id: i64) {
        if self.recon.invoice_id == Some(invoice_id) {
            return;
        }
        self.reload_recon(invoice_id);
    }

    pub(crate) fn reload_recon(&mut self, invoice_id: i64) {
        let Some(account) = self.account() else {
            return;
        };
        self.recon.invoice_id = Some(invoice_id);
        if self.banks.accounts.is_empty() {
            let accounts = self.bank_service.accounts(&account);
            if let Ok(accounts) = accounts {
                self.banks.accounts = accounts;
            }
        }
        match self.bank_service.links(&account, invoice_id) {
            Ok(links) => {
                self.recon.links = links;
                self.recon.error = None;
            }
            Err(error) => {
                self.recon.links = InvoiceLinks::default();
                self.recon.error = self.fail(error);
            }
        }
    }

    fn bank_alias(&self, bank_account_id: i64) -> String {
        self.banks
            .accounts
            .iter()
            .find(|a| a.id == Some(bank_account_id))
            .map_or_else(String::new, |a| a.alias.clone())
    }

    /// The reconciliation card of a saved invoice in the editor.
    pub(crate) fn editor_recon_card(&mut self, ui: &mut Ui) {
        let Some(invoice_id) = self.editor.invoice.id else {
            return;
        };
        self.load_recon_if_needed(invoice_id);
        let p = self.palette;
        let writable = self.can_write();
        let can_link = writable && self.editor.invoice.status != InvoiceStatus::Void;
        let mut action = None;
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Sides::new().show(
                ui,
                |ui| widgets::section_title(ui, &p, &t(keys::RECON_TITLE)),
                |ui| {
                    if can_link
                        && ui
                            .add(widgets::secondary_button(
                                &p,
                                &icons::with_icon(icons::ADD, &t(keys::RECON_LINK)),
                            ))
                            .clicked()
                    {
                        action = Some(LinkAction::Pick);
                    }
                },
            );
            if let Some(row) = self.recon_body(ui, writable) {
                action = Some(row);
            }
        });
        match action {
            Some(LinkAction::Pick) => self.open_picker(),
            Some(LinkAction::Unlink(movement_id, reference)) => {
                self.ask_unlink(invoice_id, movement_id, &reference)
            }
            None => {}
        }
    }

    /// The read-only list of links under the invoice detail.
    pub(crate) fn detail_recon_section(&mut self, ui: &mut Ui, invoice_id: i64) {
        self.load_recon_if_needed(invoice_id);
        if self.recon.error.is_none() && self.recon.links.links.is_empty() {
            return;
        }
        let p = self.palette;
        ui.add_space(SPACE_MD);
        widgets::section_title(ui, &p, &t(keys::RECON_TITLE));
        self.recon_body(ui, false);
    }

    fn recon_body(&self, ui: &mut Ui, actions: bool) -> Option<LinkAction> {
        let p = self.palette;
        if let Some(error) = &self.recon.error {
            widgets::inline_alert(ui, &p, error);
            return None;
        }
        recon_summary(ui, &p, &self.recon.links);
        ui.add_space(SPACE_SM);
        if self.recon.links.links.is_empty() {
            ui.label(RichText::new(t(keys::RECON_EMPTY)).color(p.text_muted));
            return None;
        }
        let mut action = None;
        let currency = self.recon.links.currency_code.clone();
        egui::Grid::new(ids::RECON_LINKS_TABLE)
            .num_columns(5)
            .striped(true)
            .spacing([18.0, 8.0])
            .show(ui, |ui| {
                for key in [
                    keys::COL_DATE,
                    keys::BANKS_COL_REFERENCE,
                    keys::RECON_COL_BANK,
                    keys::COL_AMOUNT,
                    keys::COL_ACTIONS,
                ] {
                    widgets::th(ui, &p, &t(key));
                }
                ui.end_row();
                for link in &self.recon.links.links {
                    let movement = &link.movement;
                    ui.label(format::display_date(&movement.booked_on));
                    ui.label(RichText::new(&movement.reference).strong());
                    ui.label(self.bank_alias(movement.bank_account_id));
                    ui.label(amount_text(&p, movement.amount_cents, &currency));
                    if actions {
                        if widgets::danger_icon_button(
                            ui,
                            &p,
                            icons::DELETE,
                            &t(keys::RECON_UNLINK),
                        )
                        .clicked()
                        {
                            action =
                                Some(LinkAction::Unlink(movement.id, movement.reference.clone()));
                        }
                    } else {
                        ui.label(icons::EMPTY_CELL);
                    }
                    ui.end_row();
                }
            });
        action
    }

    fn ask_unlink(&mut self, invoice_id: i64, movement_id: i64, reference: &str) {
        self.confirm = Some(Confirm {
            title: t(keys::RECON_CONFIRM_UNLINK_TITLE),
            message: t_with(
                keys::RECON_CONFIRM_UNLINK,
                &[(keys::P_REFERENCE, reference)],
            ),
            confirm_label: t(keys::RECON_UNLINK),
            action: ConfirmAction::UnlinkMovement(invoice_id, movement_id),
        });
    }

    pub(crate) fn unlink_movement(&mut self, invoice_id: i64, movement_id: i64) {
        let Some(account) = self.account() else {
            return;
        };
        let result = self.bank_service.unlink(&account, invoice_id, movement_id);
        if self.take(result).is_some() {
            self.toast_ok(t(keys::RECON_TOAST_UNLINKED));
        }
        self.reload_recon(invoice_id);
    }

    fn open_picker(&mut self) {
        if !self.can_write() || self.editor.invoice.id.is_none() {
            return;
        }
        self.recon.picker = Some(PickerState {
            invoice: self.editor.invoice.clone(),
            query: CandidateQuery::default(),
            candidates: Vec::new(),
            mark_paid: false,
            error: None,
        });
        self.search_candidates();
    }

    fn search_candidates(&mut self) {
        let Some(account) = self.account() else {
            return;
        };
        let Some(picker) = self.recon.picker.as_ref() else {
            return;
        };
        let result = self.bank_service.candidates(
            &account,
            &picker.invoice,
            &self.recon.links,
            &picker.query,
        );
        match result {
            Ok(list) => {
                if let Some(picker) = self.recon.picker.as_mut() {
                    picker.candidates = list;
                    picker.error = None;
                }
            }
            Err(error) => {
                let text = self.fail(error);
                if let Some(picker) = self.recon.picker.as_mut() {
                    picker.error = text;
                }
            }
        }
    }

    /// Links a movement; an amount mismatch opens the confirmation instead.
    fn link_movement(&mut self, movement: BankMovement) {
        let Some(account) = self.account() else {
            return;
        };
        let Some(picker) = self.recon.picker.as_ref() else {
            return;
        };
        let Some(invoice_id) = picker.invoice.id else {
            return;
        };
        let mark_paid = picker.mark_paid && picker.invoice.status == InvoiceStatus::Pending;
        let result = self.bank_service.link(
            &account,
            invoice_id,
            &movement,
            &self.recon.links,
            mark_paid,
        );
        match result {
            Ok(LinkOutcome::Linked(links)) => {
                self.finish_link(invoice_id, &movement, links, mark_paid)
            }
            Ok(LinkOutcome::NeedsConfirmation {
                expected_cents,
                actual_cents,
                message,
            }) => {
                self.recon.mismatch = Some(MismatchState {
                    invoice_id,
                    movement,
                    mark_paid,
                    expected_cents,
                    actual_cents,
                    message,
                });
            }
            Err(error) => {
                let text = self.fail(error);
                if let Some(picker) = self.recon.picker.as_mut() {
                    picker.error = text;
                }
            }
        }
    }

    fn confirm_mismatch(&mut self) {
        let Some(account) = self.account() else {
            return;
        };
        let Some(state) = self.recon.mismatch.take() else {
            return;
        };
        let result = self.bank_service.link_confirmed(
            &account,
            state.invoice_id,
            state.movement.id,
            state.mark_paid,
        );
        match result {
            Ok(links) => {
                self.finish_link(state.invoice_id, &state.movement, links, state.mark_paid)
            }
            Err(error) => {
                let text = self.fail(error);
                if let Some(picker) = self.recon.picker.as_mut() {
                    picker.error = text;
                }
            }
        }
    }

    fn finish_link(
        &mut self,
        invoice_id: i64,
        movement: &BankMovement,
        links: InvoiceLinks,
        mark_paid: bool,
    ) {
        self.recon.links = links;
        self.recon.invoice_id = Some(invoice_id);
        self.recon.error = None;
        self.recon.picker = None;
        self.recon.mismatch = None;
        self.toast_ok(t_with(
            keys::RECON_TOAST_LINKED,
            &[(keys::P_REFERENCE, &movement.reference)],
        ));
        if mark_paid && let Some(account) = self.account() {
            let invoice = self.invoice_service.get(&account, invoice_id);
            if let Some(invoice) = self.take(invoice) {
                self.sync_invoice_status(invoice_id, invoice.status);
            }
        }
    }

    pub(crate) fn recon_modals(&mut self, ctx: &egui::Context) {
        if self.recon.mismatch.is_some() {
            self.mismatch_modal(ctx);
        } else {
            self.picker_modal(ctx);
        }
    }

    fn picker_modal(&mut self, ctx: &egui::Context) {
        let Some(picker) = self.recon.picker.as_mut() else {
            return;
        };
        let p = self.palette;
        let received = picker.invoice.direction == InvoiceDirection::Received;
        let can_mark_paid = picker.invoice.status == InvoiceStatus::Pending;
        let currency = self.recon.links.currency_code.clone();
        let remaining = self.recon.links.remaining_cents;
        let width = (ctx.screen_rect().width() - 80.0).clamp(560.0, 880.0);
        let list_height = (ctx.screen_rect().height() - 440.0).max(140.0);
        let mut search = false;
        let mut chosen = None;
        let mut close = false;
        let aliases: Vec<(i64, String)> = self
            .banks
            .accounts
            .iter()
            .filter_map(|a| a.id.map(|id| (id, a.alias.clone())))
            .collect();
        let modal = egui::Modal::new(egui::Id::new(ids::RECON_PICKER))
            .frame(widgets::card(&p).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.label(RichText::new(t(keys::RECON_PICK_TITLE)).size(20.0).strong());
                ui.label(
                    RichText::new(t(if received {
                        keys::RECON_PICK_HINT_RECEIVED
                    } else {
                        keys::RECON_PICK_HINT_ISSUED
                    }))
                    .color(p.text_muted),
                );
                ui.add_space(SPACE_SM);
                if let Some(remaining) = remaining {
                    ui.label(
                        RichText::new(format!(
                            "{}: {}",
                            t(keys::RECON_REMAINING),
                            money(remaining, &currency)
                        ))
                        .strong(),
                    );
                }
                ui.add_space(SPACE_MD);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(SPACE_MD, SPACE_MD);
                    let reference = widgets::text_field(
                        ui,
                        &p,
                        &t(keys::RECON_PICK_SEARCH),
                        &mut picker.query.query,
                        "",
                        false,
                        PICKER_FIELD_WIDTH,
                    );
                    let amount = widgets::text_field(
                        ui,
                        &p,
                        &t(keys::BANKS_FILTER_AMOUNT),
                        &mut picker.query.amount,
                        "",
                        false,
                        PICKER_FIELD_WIDTH,
                    );
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    search |= (reference.lost_focus() || amount.lost_focus()) && enter;
                    ui.vertical(|ui| {
                        widgets::field_label(ui, &p, &t(keys::BANKS_FILTER_FROM), false);
                        date_field(
                            ui,
                            &p,
                            ids::RECON_PICKER_FROM,
                            &mut picker.query.date_from,
                            true,
                            PICKER_FIELD_WIDTH,
                        );
                    });
                    ui.vertical(|ui| {
                        widgets::field_label(ui, &p, &t(keys::BANKS_FILTER_TO), false);
                        date_field(
                            ui,
                            &p,
                            ids::RECON_PICKER_TO,
                            &mut picker.query.date_to,
                            true,
                            PICKER_FIELD_WIDTH,
                        );
                    });
                    ui.vertical(|ui| {
                        ui.add_space(20.0);
                        search |= ui
                            .add(widgets::primary_button(
                                &p,
                                &icons::with_icon(icons::SEARCH, &t(keys::ACTION_SEARCH)),
                            ))
                            .clicked();
                    });
                });
                if let Some(error) = &picker.error {
                    ui.add_space(SPACE_SM);
                    widgets::inline_alert(ui, &p, error);
                }
                ui.add_space(SPACE_MD);
                if picker.candidates.is_empty() {
                    ui.label(RichText::new(t(keys::RECON_PICK_EMPTY)).color(p.text_muted));
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt(ids::RECON_PICKER_SCROLL)
                        .max_height(list_height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            egui::Grid::new(ids::RECON_PICKER_TABLE)
                                .num_columns(6)
                                .striped(true)
                                .spacing([14.0, 8.0])
                                .show(ui, |ui| {
                                    for key in [
                                        keys::COL_DATE,
                                        keys::BANKS_COL_REFERENCE,
                                        keys::RECON_COL_BANK,
                                        keys::COL_DESCRIPTION,
                                        keys::COL_AMOUNT,
                                        keys::COL_ACTIONS,
                                    ] {
                                        widgets::th(ui, &p, &t(key));
                                    }
                                    ui.end_row();
                                    for movement in &picker.candidates {
                                        ui.label(format::display_date(&movement.booked_on));
                                        ui.label(RichText::new(&movement.reference).strong());
                                        let alias = aliases
                                            .iter()
                                            .find(|(id, _)| *id == movement.bank_account_id)
                                            .map_or("", |(_, alias)| alias.as_str());
                                        ui.label(alias);
                                        ui.add(egui::Label::new(&movement.description).truncate());
                                        ui.label(amount_text(&p, movement.amount_cents, &currency));
                                        if ui
                                            .add(widgets::primary_button(
                                                &p,
                                                &t(keys::RECON_PICK_SELECT),
                                            ))
                                            .clicked()
                                        {
                                            chosen = Some(movement.clone());
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                }
                if can_mark_paid {
                    ui.add_space(SPACE_MD);
                    ui.checkbox(&mut picker.mark_paid, t(keys::RECON_MARK_PAID));
                }
                ui.add_space(SPACE_LG);
                close = ui
                    .add(widgets::secondary_button(&p, &t(keys::ACTION_CLOSE)))
                    .clicked();
            });
        if close || modal.should_close() {
            self.recon.picker = None;
        } else if let Some(movement) = chosen {
            self.link_movement(movement);
        } else if search {
            self.search_candidates();
        }
    }

    fn mismatch_modal(&mut self, ctx: &egui::Context) {
        let Some(state) = self.recon.mismatch.as_ref() else {
            return;
        };
        let p = self.palette;
        let currency = self.recon.links.currency_code.clone();
        let message = match (state.expected_cents, state.actual_cents) {
            (Some(expected), Some(actual)) => t_with(
                keys::RECON_MISMATCH_MESSAGE,
                &[
                    (keys::P_EXPECTED, &money(expected, &currency)),
                    (keys::P_ACTUAL, &money(actual, &currency)),
                ],
            ),
            _ => t(keys::RECON_MISMATCH_UNKNOWN),
        };
        let detail = state.message.clone();
        let mut confirm = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::new(ids::RECON_MISMATCH))
            .frame(widgets::card(&p).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(
                    RichText::new(t(keys::RECON_MISMATCH_TITLE))
                        .size(20.0)
                        .strong(),
                );
                ui.add_space(SPACE_MD);
                ui.label(message);
                if !detail.is_empty() {
                    ui.add_space(SPACE_SM);
                    ui.label(RichText::new(detail).color(p.text_muted));
                }
                ui.add_space(SPACE_LG);
                ui.horizontal(|ui| {
                    confirm = ui
                        .add(widgets::primary_button(
                            &p,
                            &t(keys::RECON_MISMATCH_CONFIRM),
                        ))
                        .clicked();
                    cancel = ui
                        .add(widgets::secondary_button(&p, &t(keys::ACTION_CANCEL)))
                        .clicked();
                });
            });
        if confirm {
            self.confirm_mismatch();
        } else if cancel || modal.should_close() {
            self.recon.mismatch = None;
        }
    }
}

/// Amount due, applied and remaining of an invoice's links.
fn recon_summary(ui: &mut Ui, p: &Palette, links: &InvoiceLinks) {
    let currency = &links.currency_code;
    let unavailable = || t_with(keys::RECON_UNAVAILABLE, &[(keys::P_CURRENCY, currency)]);
    let show = |ui: &mut Ui, label: String, value: String, color: egui::Color32| {
        ui.vertical(|ui| {
            ui.label(RichText::new(label).size(12.0).color(p.text_faint));
            ui.label(RichText::new(value).strong().color(color));
        });
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = SPACE_LG;
        show(
            ui,
            t(keys::RECON_DUE),
            links
                .amount_due_cents
                .map_or_else(unavailable, |c| money(c, currency)),
            p.text,
        );
        show(
            ui,
            t(keys::RECON_APPLIED),
            money(links.applied_cents, currency),
            p.text,
        );
        let (value, color) = match links.remaining_cents {
            Some(cents) if cents < 0 => (
                format!("{} ({})", money(cents, currency), t(keys::RECON_OVERPAID)),
                p.warning,
            ),
            Some(cents) => (
                money(cents, currency),
                if cents == 0 { p.success } else { p.text },
            ),
            None => (unavailable(), p.text_muted),
        };
        show(ui, t(keys::RECON_REMAINING), value, color);
    });
}
