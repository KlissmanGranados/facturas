use std::path::PathBuf;

use egui::{Margin, RichText, Ui};

use crate::domain::bank::{
    BankAccount, BankMovement, ImportPreview, ImportStatus, KNOWN_BANKS, MOVEMENTS_PAGE_SIZE,
    MovementDirection, MovementFilter, MovementStatus, StatementImport, known_bank_name, money,
};
use crate::domain::format;
use crate::i18n::{keys, t, t_with};
use crate::ui::app::{Confirm, ConfirmAction, FacturadorApp};
use crate::ui::date_field::date_field;
use crate::ui::theme::{Palette, SPACE_LG, SPACE_MD, SPACE_SM};
use crate::ui::{icons, ids, widgets};

/// Preview rows drawn in the import dialog (the totals cover all of them).
const PREVIEW_ROWS_SHOWN: usize = 300;
const IMPORT_EXTENSIONS: [&str; 3] = ["txt", "pdf", "csv"];
const FILTER_FIELD_WIDTH: f32 = 170.0;

/// A bank account being created or edited.
pub(crate) struct BankAccountForm {
    pub account: BankAccount,
    pub error: Option<String>,
}

/// A statement file being previewed and imported into a bank account.
pub(crate) struct ImportState {
    pub bank_account_id: i64,
    pub bank_label: String,
    pub path: PathBuf,
    pub preview: Option<ImportPreview>,
    pub error: Option<String>,
}

impl ImportState {
    fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| self.path.display().to_string())
    }
}

/// The Banks view: accounts, the import history of the selected account and
/// the movements list with its filters.
#[derive(Default)]
pub(crate) struct BanksState {
    pub accounts: Vec<BankAccount>,
    pub selected: Option<i64>,
    pub statements: Vec<StatementImport>,
    pub filter: MovementFilter,
    pub movements: Vec<BankMovement>,
    pub page: i64,
    pub account_form: Option<BankAccountForm>,
    pub import: Option<ImportState>,
}

enum AccountAction {
    Select(i64),
    Edit(BankAccount),
    Delete(i64, String),
}

enum StatementAction {
    Delete(i64, String),
}

enum MovementAction {
    SetIgnored(i64, bool),
    OpenInvoice(i64),
}

fn status_label(status: MovementStatus) -> String {
    t(match status {
        MovementStatus::Unmatched => keys::BANKS_STATUS_UNMATCHED,
        MovementStatus::Matched => keys::BANKS_STATUS_MATCHED,
        MovementStatus::Ignored => keys::BANKS_STATUS_IGNORED,
    })
}

fn direction_label(direction: MovementDirection) -> String {
    t(match direction {
        MovementDirection::Credit => keys::BANKS_DIRECTION_CREDIT,
        MovementDirection::Debit => keys::BANKS_DIRECTION_DEBIT,
    })
}

pub(crate) fn period_label(from: &Option<String>, to: &Option<String>) -> String {
    match (from, to) {
        (Some(from), Some(to)) => format!(
            "{} – {}",
            format::display_date(from),
            format::display_date(to)
        ),
        (Some(day), None) | (None, Some(day)) => format::display_date(day),
        (None, None) => icons::EMPTY_CELL.to_string(),
    }
}

/// Colored amount of a movement: credits green, debits red.
pub(crate) fn amount_text(p: &Palette, cents: i64, currency: &str) -> RichText {
    let color = if cents < 0 { p.danger } else { p.success };
    RichText::new(money(cents, currency)).color(color).strong()
}

fn movement_status_badge(ui: &mut Ui, p: &Palette, status: MovementStatus) {
    let (fg, bg) = match status {
        MovementStatus::Unmatched => (p.warning, p.warning_soft),
        MovementStatus::Matched => (p.success, p.success_soft),
        MovementStatus::Ignored => (p.text_muted, p.surface_alt),
    };
    widgets::badge(ui, &status_label(status), fg, bg);
}

impl FacturadorApp {
    pub(crate) fn banks_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let writable = self.can_write();
        let mut new_account = false;
        widgets::page_header(
            ui,
            &p,
            &t(keys::NAV_BANKS),
            &t(keys::BANKS_SUBTITLE),
            |ui| {
                if writable {
                    new_account = ui
                        .add(widgets::primary_button(
                            &p,
                            &icons::with_icon(icons::ADD, &t(keys::BANKS_NEW_ACCOUNT)),
                        ))
                        .clicked();
                }
            },
        );
        if new_account {
            self.open_bank_account_form(None);
        }
        self.bank_accounts_card(ui, writable);
        ui.add_space(SPACE_LG);
        self.bank_history_card(ui, writable);
        ui.add_space(SPACE_LG);
        self.bank_movements_card(ui, writable);
    }

    fn bank_accounts_card(&mut self, ui: &mut Ui, writable: bool) {
        let p = self.palette;
        let mut action = None;
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &p, &t(keys::BANKS_ACCOUNTS));
            if self.banks.accounts.is_empty() {
                widgets::empty_state(
                    ui,
                    &p,
                    icons::MONEY,
                    &t(keys::BANKS_ACCOUNTS_EMPTY_TITLE),
                    &t(if writable {
                        keys::BANKS_ACCOUNTS_EMPTY_MESSAGE
                    } else {
                        keys::BANKS_ACCOUNTS_EMPTY_READ_ONLY
                    }),
                );
                return;
            }
            egui::Grid::new(ids::BANK_ACCOUNTS_TABLE)
                .num_columns(5)
                .striped(true)
                .spacing([18.0, 10.0])
                .show(ui, |ui| {
                    for key in [
                        keys::BANKS_COL_BANK,
                        keys::BANKS_COL_ALIAS,
                        keys::BANKS_COL_MASK,
                        keys::BANKS_COL_CURRENCY,
                        keys::COL_ACTIONS,
                    ] {
                        widgets::th(ui, &p, &t(key));
                    }
                    ui.end_row();
                    for account in &self.banks.accounts {
                        let id = account.id.unwrap_or_default();
                        let selected = self.banks.selected == Some(id);
                        ui.label(format!("{} ({})", account.bank_label(), account.bank_code));
                        if ui.selectable_label(selected, &account.alias).clicked() {
                            action = Some(AccountAction::Select(id));
                        }
                        ui.label(if account.account_mask.is_empty() {
                            icons::EMPTY_CELL
                        } else {
                            &account.account_mask
                        });
                        ui.label(&account.currency_code);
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
                                &t(keys::BANKS_EDIT_ACCOUNT),
                            )
                            .clicked()
                            {
                                action = Some(AccountAction::Edit(account.clone()));
                            }
                            if widgets::danger_icon_button(
                                ui,
                                &p,
                                icons::DELETE,
                                &t(keys::BANKS_DELETE_ACCOUNT),
                            )
                            .clicked()
                            {
                                action = Some(AccountAction::Delete(id, account.alias.clone()));
                            }
                        });
                        ui.end_row();
                    }
                });
        });
        match action {
            Some(AccountAction::Select(id)) => {
                if self.banks.selected != Some(id) {
                    self.banks.selected = Some(id);
                    self.load_statements();
                }
            }
            Some(AccountAction::Edit(account)) => self.open_bank_account_form(Some(account)),
            Some(AccountAction::Delete(id, alias)) => {
                self.confirm = Some(Confirm {
                    title: t(keys::BANKS_DELETE_ACCOUNT),
                    message: t_with(
                        keys::BANKS_CONFIRM_DELETE_ACCOUNT,
                        &[(keys::P_NAME, &alias)],
                    ),
                    confirm_label: t(keys::BANKS_DELETE_ACCOUNT),
                    action: ConfirmAction::DeleteBankAccount(id),
                });
            }
            None => {}
        }
    }

    fn selected_bank_account(&self) -> Option<&BankAccount> {
        let id = self.banks.selected?;
        self.banks.accounts.iter().find(|a| a.id == Some(id))
    }

    fn bank_history_card(&mut self, ui: &mut Ui, writable: bool) {
        let p = self.palette;
        let Some(account) = self.selected_bank_account().cloned() else {
            if !self.banks.accounts.is_empty() {
                widgets::card(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(t(keys::BANKS_SELECT_ACCOUNT_HINT)).color(p.text_muted));
                });
            }
            return;
        };
        let mut import = false;
        let mut action = None;
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Sides::new().show(
                ui,
                |ui| {
                    widgets::section_title(
                        ui,
                        &p,
                        &t_with(keys::BANKS_HISTORY_TITLE, &[(keys::P_NAME, &account.alias)]),
                    )
                },
                |ui| {
                    if writable {
                        import = ui
                            .add(widgets::primary_button(
                                &p,
                                &icons::with_icon(icons::DOWNLOAD, &t(keys::BANKS_IMPORT)),
                            ))
                            .clicked();
                    }
                },
            );
            if self.banks.statements.is_empty() {
                ui.label(RichText::new(t(keys::BANKS_HISTORY_EMPTY)).color(p.text_muted));
                return;
            }
            egui::Grid::new(ids::BANK_STATEMENTS_TABLE)
                .num_columns(8)
                .striped(true)
                .spacing([18.0, 10.0])
                .show(ui, |ui| {
                    for key in [
                        keys::COL_STATUS,
                        keys::BANKS_COL_FORMAT,
                        keys::BANKS_COL_FILE,
                        keys::BANKS_COL_PERIOD,
                        keys::BANKS_COL_INSERTED,
                        keys::BANKS_COL_DUPLICATED,
                        keys::BANKS_COL_UPLOADED,
                        keys::COL_ACTIONS,
                    ] {
                        widgets::th(ui, &p, &t(key));
                    }
                    ui.end_row();
                    for statement in &self.banks.statements {
                        statement_row(ui, &p, statement, writable, &mut action);
                        ui.end_row();
                    }
                });
        });
        if import {
            self.start_import(&account);
        }
        if let Some(StatementAction::Delete(id, file)) = action {
            self.confirm = Some(Confirm {
                title: t(keys::BANKS_DELETE_STATEMENT),
                message: t_with(
                    keys::BANKS_CONFIRM_DELETE_STATEMENT,
                    &[(keys::P_FILE, &file)],
                ),
                confirm_label: t(keys::BANKS_DELETE_STATEMENT),
                action: ConfirmAction::DeleteStatement(id),
            });
        }
    }

    fn bank_movements_card(&mut self, ui: &mut Ui, writable: bool) {
        let p = self.palette;
        let mut search = false;
        let mut clear = false;
        let mut page_move = 0_i64;
        let mut action = None;
        widgets::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_title(ui, &p, &t(keys::BANKS_MOVEMENTS_TITLE));
            search |= self.movement_filters(ui);
            ui.horizontal(|ui| {
                search |= ui
                    .add(widgets::primary_button(
                        &p,
                        &icons::with_icon(icons::SEARCH, &t(keys::ACTION_SEARCH)),
                    ))
                    .clicked();
                clear = ui
                    .add(widgets::secondary_button(&p, &t(keys::ACTION_CLEAR)))
                    .clicked();
            });
            ui.add_space(SPACE_MD);
            if self.banks.movements.is_empty() && self.banks.page == 0 {
                ui.label(RichText::new(t(keys::BANKS_MOVEMENTS_EMPTY)).color(p.text_muted));
                return;
            }
            egui::Grid::new(ids::BANK_MOVEMENTS_TABLE)
                .num_columns(8)
                .striped(true)
                .spacing([18.0, 10.0])
                .show(ui, |ui| {
                    for key in [
                        keys::BANKS_COL_BANK,
                        keys::COL_DATE,
                        keys::BANKS_COL_REFERENCE,
                        keys::COL_DESCRIPTION,
                        keys::COL_AMOUNT,
                        keys::COL_STATUS,
                        keys::BANKS_COL_INVOICE,
                        keys::COL_ACTIONS,
                    ] {
                        widgets::th(ui, &p, &t(key));
                    }
                    ui.end_row();
                    for movement in &self.banks.movements {
                        let account = self
                            .banks
                            .accounts
                            .iter()
                            .find(|a| a.id == Some(movement.bank_account_id));
                        let currency = account.map_or("", |a| a.currency_code.as_str());
                        ui.label(account.map_or_else(String::new, |a| a.alias.clone()));
                        ui.label(format::display_date(&movement.booked_on));
                        ui.label(RichText::new(&movement.reference).strong());
                        ui.add(egui::Label::new(&movement.description).truncate());
                        ui.label(amount_text(&p, movement.amount_cents, currency));
                        movement_status_badge(ui, &p, movement.status);
                        match movement.linked_invoice_id {
                            Some(invoice_id) => {
                                let number = self.invoice_number(invoice_id);
                                if ui
                                    .link(t_with(
                                        keys::BANKS_INVOICE_LINK,
                                        &[(keys::P_NUMBER, &number)],
                                    ))
                                    .clicked()
                                {
                                    action = Some(MovementAction::OpenInvoice(invoice_id));
                                }
                            }
                            None => {
                                ui.label(icons::EMPTY_CELL);
                            }
                        }
                        movement_actions(ui, &p, movement, writable, &mut action);
                        ui.end_row();
                    }
                });
            ui.add_space(SPACE_SM);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.banks.page > 0,
                        widgets::secondary_button(
                            &p,
                            &format!("{} {}", icons::PREVIOUS, t(keys::PAGINATION_PREVIOUS)),
                        ),
                    )
                    .clicked()
                {
                    page_move = -1;
                }
                ui.label(
                    RichText::new(t_with(
                        keys::BANKS_PAGE,
                        &[(keys::P_PAGE, &(self.banks.page + 1).to_string())],
                    ))
                    .color(p.text_muted),
                );
                let more = self.banks.movements.len() as i64 >= MOVEMENTS_PAGE_SIZE;
                if ui
                    .add_enabled(
                        more,
                        widgets::secondary_button(
                            &p,
                            &format!("{} {}", t(keys::PAGINATION_NEXT), icons::NEXT),
                        ),
                    )
                    .clicked()
                {
                    page_move = 1;
                }
            });
        });
        if clear {
            self.banks.filter = MovementFilter::default();
            self.banks.page = 0;
            self.load_movements();
        } else if search {
            self.banks.page = 0;
            self.load_movements();
        } else if page_move != 0 {
            self.banks.page = (self.banks.page + page_move).max(0);
            self.load_movements();
        }
        match action {
            Some(MovementAction::SetIgnored(id, ignored)) => self.set_movement_ignored(id, ignored),
            Some(MovementAction::OpenInvoice(id)) => self.open_detail(id),
            None => {}
        }
    }

    /// Number of an invoice of the account for display; its id when it is
    /// not loaded.
    fn invoice_number(&self, invoice_id: i64) -> String {
        self.invoices
            .iter()
            .chain(&self.received_invoices)
            .find(|i| i.id == Some(invoice_id))
            .map_or_else(|| format!("#{invoice_id}"), |i| i.invoice_number.clone())
    }

    /// Draws the filter fields; true when Enter was pressed in a text field.
    fn movement_filters(&mut self, ui: &mut Ui) -> bool {
        let p = self.palette;
        let mut enter_search = false;
        let accounts: Vec<(i64, String)> = self
            .banks
            .accounts
            .iter()
            .filter_map(|a| a.id.map(|id| (id, a.alias.clone())))
            .collect();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(SPACE_MD, SPACE_MD);
            ui.vertical(|ui| {
                widgets::field_label(ui, &p, &t(keys::BANKS_FILTER_ACCOUNT), false);
                let selected = self
                    .banks
                    .filter
                    .bank_account_id
                    .and_then(|id| accounts.iter().find(|(a, _)| *a == id))
                    .map_or_else(|| t(keys::BANKS_ALL_ACCOUNTS), |(_, alias)| alias.clone());
                egui::ComboBox::from_id_salt(ids::BANK_FILTER_ACCOUNT)
                    .width(FILTER_FIELD_WIDTH)
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.banks.filter.bank_account_id,
                            None,
                            t(keys::BANKS_ALL_ACCOUNTS),
                        );
                        for (id, alias) in &accounts {
                            ui.selectable_value(
                                &mut self.banks.filter.bank_account_id,
                                Some(*id),
                                alias,
                            );
                        }
                    });
            });
            ui.vertical(|ui| {
                widgets::field_label(ui, &p, &t(keys::BANKS_FILTER_STATUS), false);
                let selected = self
                    .banks
                    .filter
                    .status
                    .map_or_else(|| t(keys::BANKS_ALL), status_label);
                egui::ComboBox::from_id_salt(ids::BANK_FILTER_STATUS)
                    .width(FILTER_FIELD_WIDTH)
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.banks.filter.status,
                            None,
                            t(keys::BANKS_ALL),
                        );
                        for status in MovementStatus::ALL {
                            ui.selectable_value(
                                &mut self.banks.filter.status,
                                Some(status),
                                status_label(status),
                            );
                        }
                    });
            });
            ui.vertical(|ui| {
                widgets::field_label(ui, &p, &t(keys::BANKS_FILTER_DIRECTION), false);
                let selected = self
                    .banks
                    .filter
                    .direction
                    .map_or_else(|| t(keys::BANKS_ALL), direction_label);
                egui::ComboBox::from_id_salt(ids::BANK_FILTER_DIRECTION)
                    .width(FILTER_FIELD_WIDTH)
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.banks.filter.direction,
                            None,
                            t(keys::BANKS_ALL),
                        );
                        for direction in MovementDirection::ALL {
                            ui.selectable_value(
                                &mut self.banks.filter.direction,
                                Some(direction),
                                direction_label(direction),
                            );
                        }
                    });
            });
            let search = widgets::text_field(
                ui,
                &p,
                &t(keys::BANKS_FILTER_SEARCH),
                &mut self.banks.filter.query,
                "",
                false,
                FILTER_FIELD_WIDTH,
            );
            let amount = widgets::text_field(
                ui,
                &p,
                &t(keys::BANKS_FILTER_AMOUNT),
                &mut self.banks.filter.amount,
                "",
                false,
                FILTER_FIELD_WIDTH,
            );
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            enter_search = (search.lost_focus() || amount.lost_focus()) && enter;
            ui.vertical(|ui| {
                widgets::field_label(ui, &p, &t(keys::BANKS_FILTER_FROM), false);
                date_field(
                    ui,
                    &p,
                    ids::BANK_FILTER_FROM,
                    &mut self.banks.filter.date_from,
                    true,
                    FILTER_FIELD_WIDTH,
                );
            });
            ui.vertical(|ui| {
                widgets::field_label(ui, &p, &t(keys::BANKS_FILTER_TO), false);
                date_field(
                    ui,
                    &p,
                    ids::BANK_FILTER_TO,
                    &mut self.banks.filter.date_to,
                    true,
                    FILTER_FIELD_WIDTH,
                );
            });
        });
        ui.add_space(SPACE_SM);
        enter_search
    }

    /// Loads the accounts, keeps the selection valid and loads what depends
    /// on it.
    pub(crate) fn load_banks(&mut self) {
        let Some(account) = self.account() else {
            return;
        };
        let result = self.bank_service.accounts(&account);
        let Some(accounts) = self.take(result) else {
            return;
        };
        self.banks.accounts = accounts;
        let valid = self
            .banks
            .selected
            .is_some_and(|id| self.banks.accounts.iter().any(|a| a.id == Some(id)));
        if !valid {
            self.banks.selected = self.banks.accounts.first().and_then(|a| a.id);
        }
        if self
            .banks
            .filter
            .bank_account_id
            .is_some_and(|id| !self.banks.accounts.iter().any(|a| a.id == Some(id)))
        {
            self.banks.filter.bank_account_id = None;
        }
        self.load_statements();
        self.load_movements();
    }

    pub(crate) fn load_statements(&mut self) {
        let (Some(account), Some(id)) = (self.account(), self.banks.selected) else {
            self.banks.statements.clear();
            return;
        };
        let result = self.bank_service.statements(&account, id);
        if let Some(list) = self.take(result) {
            self.banks.statements = list;
        }
    }

    pub(crate) fn load_movements(&mut self) {
        let Some(account) = self.account() else {
            return;
        };
        let filter = MovementFilter {
            limit: Some(MOVEMENTS_PAGE_SIZE),
            offset: Some(self.banks.page * MOVEMENTS_PAGE_SIZE),
            ..self.banks.filter.clone()
        };
        let result = self.bank_service.movements(&account, &filter);
        if let Some(list) = self.take(result) {
            self.banks.movements = list;
        }
    }

    fn set_movement_ignored(&mut self, movement_id: i64, ignored: bool) {
        let Some(account) = self.account() else {
            return;
        };
        let result = self
            .bank_service
            .set_ignored(&account, movement_id, ignored);
        if self.take(result).is_some() {
            self.toast_ok(t(if ignored {
                keys::BANKS_TOAST_MOVEMENT_IGNORED
            } else {
                keys::BANKS_TOAST_MOVEMENT_RESTORED
            }));
        }
        self.load_movements();
    }

    pub(crate) fn delete_bank_account(&mut self, bank_account_id: i64) {
        let Some(account) = self.account() else {
            return;
        };
        let result = self.bank_service.delete_account(&account, bank_account_id);
        if self.take(result).is_some() {
            self.toast_ok(t(keys::BANKS_TOAST_ACCOUNT_DELETED));
        }
        self.load_banks();
    }

    pub(crate) fn delete_statement(&mut self, statement_id: i64) {
        let Some(account) = self.account() else {
            return;
        };
        let result = self.bank_service.delete_statement(&account, statement_id);
        if self.take(result).is_some() {
            self.toast_ok(t(keys::BANKS_TOAST_STATEMENT_DELETED));
        }
        self.load_statements();
        self.load_movements();
    }

    pub(crate) fn open_bank_account_form(&mut self, account: Option<BankAccount>) {
        if !self.can_write() {
            return;
        }
        self.banks.account_form = Some(BankAccountForm {
            account: account.unwrap_or_default(),
            error: None,
        });
    }

    pub(crate) fn bank_account_form_modal(&mut self, ctx: &egui::Context) {
        let Some(form) = self.banks.account_form.as_mut() else {
            return;
        };
        let p = self.palette;
        let editing = form.account.id.is_some();
        let mut save = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::new(ids::BANK_ACCOUNT_FORM))
            .frame(widgets::card(&p).inner_margin(Margin::same(28)))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(
                    RichText::new(t(if editing {
                        keys::BANKS_EDIT_ACCOUNT
                    } else {
                        keys::BANKS_NEW_ACCOUNT
                    }))
                    .size(20.0)
                    .strong(),
                );
                ui.add_space(SPACE_MD);
                let account = &mut form.account;
                widgets::field_label(ui, &p, &t(keys::BANKS_FIELD_BANK), true);
                let bank_text = known_bank_name(&account.bank_code)
                    .map_or_else(|| t(keys::BANKS_FIELD_OTHER_BANK), str::to_string);
                egui::ComboBox::from_id_salt(ids::BANK_FORM_BANK)
                    .width(420.0)
                    .selected_text(bank_text)
                    .show_ui(ui, |ui| {
                        for (code, name) in KNOWN_BANKS {
                            if ui
                                .selectable_label(
                                    account.bank_code == code,
                                    format!("{name} ({code})"),
                                )
                                .clicked()
                            {
                                account.bank_code = code.to_string();
                                account.bank_name = None;
                            }
                        }
                    });
                ui.add_space(SPACE_SM);
                widgets::text_field(
                    ui,
                    &p,
                    &t(keys::BANKS_FIELD_CODE),
                    &mut account.bank_code,
                    "",
                    true,
                    420.0,
                );
                ui.add_space(SPACE_SM);
                widgets::text_field(
                    ui,
                    &p,
                    &t(keys::BANKS_FIELD_ALIAS),
                    &mut account.alias,
                    &t(keys::BANKS_ALIAS_HINT),
                    true,
                    420.0,
                );
                ui.add_space(SPACE_SM);
                widgets::text_field(
                    ui,
                    &p,
                    &t(keys::BANKS_FIELD_MASK),
                    &mut account.account_mask,
                    &t(keys::BANKS_MASK_HINT),
                    false,
                    420.0,
                );
                ui.add_space(SPACE_SM);
                widgets::text_field(
                    ui,
                    &p,
                    &t(keys::BANKS_FIELD_CURRENCY),
                    &mut account.currency_code,
                    "",
                    true,
                    140.0,
                );
                if let Some(error) = &form.error {
                    ui.add_space(SPACE_MD);
                    widgets::inline_alert(ui, &p, error);
                }
                ui.add_space(SPACE_LG);
                ui.horizontal(|ui| {
                    save = ui
                        .add(widgets::primary_button(
                            &p,
                            &icons::with_icon(icons::SAVE, &t(keys::BANKS_SAVE_ACCOUNT)),
                        ))
                        .clicked();
                    cancel = ui
                        .add(widgets::secondary_button(&p, &t(keys::ACTION_CANCEL)))
                        .clicked();
                });
            });
        if cancel || (modal.should_close() && !save) {
            self.banks.account_form = None;
            return;
        }
        if !save {
            return;
        }
        let Some(account) = self.account() else {
            return;
        };
        let Some(form) = self.banks.account_form.as_mut() else {
            return;
        };
        form.account.currency_code = form.account.currency_code.trim().to_ascii_uppercase();
        if let Err(key) = form.account.validate() {
            form.error = Some(t(key));
            return;
        }
        let result = self.bank_service.save_account(&account, &mut form.account);
        match result {
            Ok(()) => {
                let name = form.account.alias.clone();
                let id = form.account.id;
                self.banks.account_form = None;
                self.banks.selected = id;
                self.toast_ok(t_with(
                    keys::BANKS_TOAST_ACCOUNT_SAVED,
                    &[(keys::P_NAME, &name)],
                ));
                self.load_banks();
            }
            Err(error) => {
                if let Some(text) = self.fail(error)
                    && let Some(form) = self.banks.account_form.as_mut()
                {
                    form.error = Some(text);
                }
            }
        }
    }

    /// Asks for a statement file and previews it (dry run).
    pub(crate) fn start_import(&mut self, bank: &BankAccount) {
        let Some(bank_account_id) = bank.id else {
            return;
        };
        if !self.can_write() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_title(t(keys::BANKS_IMPORT_DIALOG_TITLE))
            .add_filter(t(keys::BANKS_IMPORT_FILTER), &IMPORT_EXTENSIONS)
            .pick_file()
        else {
            return;
        };
        self.banks.import = Some(ImportState {
            bank_account_id,
            bank_label: bank.alias.clone(),
            path,
            preview: None,
            error: None,
        });
        self.preview_import();
    }

    fn preview_import(&mut self) {
        let Some(account) = self.account() else {
            return;
        };
        let Some(state) = self.banks.import.as_ref() else {
            return;
        };
        let result = self
            .bank_service
            .preview(&account, state.bank_account_id, &state.path);
        match result {
            Ok(preview) => {
                if let Some(state) = self.banks.import.as_mut() {
                    state.preview = Some(preview);
                    state.error = None;
                }
            }
            Err(error) => {
                let text = self.fail(error);
                if let Some(state) = self.banks.import.as_mut() {
                    state.preview = None;
                    state.error = text;
                }
            }
        }
    }

    fn confirm_import(&mut self) {
        let Some(account) = self.account() else {
            return;
        };
        let Some(state) = self.banks.import.as_ref() else {
            return;
        };
        let file = state.file_name();
        let result = self
            .bank_service
            .import(&account, state.bank_account_id, &state.path);
        match result {
            Ok(done) => {
                self.banks.import = None;
                self.toast_ok(t_with(
                    keys::BANKS_TOAST_IMPORTED,
                    &[
                        (keys::P_FILE, &file),
                        (keys::P_INSERTED, &done.rows_inserted.to_string()),
                        (keys::P_DUPLICATED, &done.rows_duplicated.to_string()),
                    ],
                ));
                self.load_statements();
                self.load_movements();
            }
            Err(error) => {
                let text = self.fail(error);
                if let Some(state) = self.banks.import.as_mut() {
                    state.error = text;
                }
            }
        }
    }

    pub(crate) fn bank_import_modal(&mut self, ctx: &egui::Context) {
        let Some(state) = self.banks.import.as_ref() else {
            return;
        };
        let p = self.palette;
        let title = t_with(
            keys::BANKS_IMPORT_TITLE,
            &[(keys::P_NAME, &state.bank_label)],
        );
        let file = state.file_name();
        let preview = state.preview.clone();
        let error = state.error.clone();
        let currency = self
            .banks
            .accounts
            .iter()
            .find(|a| a.id == Some(state.bank_account_id))
            .map_or_else(String::new, |a| a.currency_code.clone());
        let width = (ctx.screen_rect().width() - 80.0).clamp(560.0, 900.0);
        let list_height = (ctx.screen_rect().height() - 420.0).max(160.0);
        let mut confirm = false;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new(ids::BANK_IMPORT_MODAL))
            .frame(widgets::card(&p).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.label(RichText::new(title).size(20.0).strong());
                ui.label(
                    RichText::new(format!("{}: {file}", t(keys::BANKS_IMPORT_FILE)))
                        .color(p.text_muted),
                );
                ui.add_space(SPACE_MD);
                if let Some(error) = &error {
                    widgets::inline_alert(ui, &p, error);
                    ui.add_space(SPACE_SM);
                }
                if let Some(preview) = &preview {
                    preview_summary(ui, &p, preview, &currency);
                    ui.add_space(SPACE_MD);
                    preview_rows(ui, &p, preview, &currency, list_height);
                }
                ui.add_space(SPACE_LG);
                ui.horizontal(|ui| {
                    if preview.is_some() {
                        confirm = ui
                            .add(widgets::primary_button(
                                &p,
                                &icons::with_icon(icons::OK, &t(keys::BANKS_IMPORT_CONFIRM)),
                            ))
                            .clicked();
                    }
                    close = ui
                        .add(widgets::secondary_button(&p, &t(keys::ACTION_CANCEL)))
                        .clicked();
                });
            });
        if close || (modal.should_close() && !confirm) {
            self.banks.import = None;
        } else if confirm {
            self.confirm_import();
        }
    }
}

fn statement_row(
    ui: &mut Ui,
    p: &Palette,
    statement: &StatementImport,
    writable: bool,
    action: &mut Option<StatementAction>,
) {
    match statement.status {
        ImportStatus::Completed => widgets::badge(
            ui,
            &t(keys::BANKS_STATUS_COMPLETED),
            p.success,
            p.success_soft,
        ),
        ImportStatus::Failed => {
            widgets::badge(ui, &t(keys::BANKS_STATUS_FAILED), p.danger, p.danger_soft)
        }
    }
    ui.label(statement.format.as_deref().unwrap_or(icons::EMPTY_CELL));
    let file = ui.add(egui::Label::new(&statement.file_name).truncate());
    if statement.status == ImportStatus::Failed {
        let mut tip = statement
            .error_code
            .as_deref()
            .and_then(crate::domain::bank::error_key)
            .map(t)
            .unwrap_or_else(|| statement.error_code.clone().unwrap_or_default());
        if let Some(line) = statement.error_line {
            tip = format!(
                "{tip} {}",
                t_with(
                    keys::BANKS_FAILED_LINE,
                    &[(keys::P_LINE, &line.to_string())]
                )
            );
        }
        file.on_hover_text(tip);
    }
    ui.label(period_label(&statement.period_from, &statement.period_to));
    ui.label(statement.rows_inserted.to_string());
    ui.label(statement.rows_duplicated.to_string());
    ui.label(format::display_local_timestamp(&statement.uploaded_at));
    if writable {
        if widgets::danger_icon_button(ui, p, icons::DELETE, &t(keys::BANKS_DELETE_STATEMENT))
            .clicked()
        {
            *action = Some(StatementAction::Delete(
                statement.id,
                statement.file_name.clone(),
            ));
        }
    } else {
        ui.label(icons::EMPTY_CELL);
    }
}

fn movement_actions(
    ui: &mut Ui,
    p: &Palette,
    movement: &BankMovement,
    writable: bool,
    action: &mut Option<MovementAction>,
) {
    if !writable || movement.status == MovementStatus::Matched {
        ui.label(icons::EMPTY_CELL);
        return;
    }
    let (icon, tip, ignored) = if movement.status == MovementStatus::Ignored {
        (icons::RESET, t(keys::BANKS_RESTORE), false)
    } else {
        (icons::PAUSE, t(keys::BANKS_IGNORE), true)
    };
    if widgets::icon_button(ui, p, icon, &tip).clicked() {
        *action = Some(MovementAction::SetIgnored(movement.id, ignored));
    }
}

fn preview_summary(ui: &mut Ui, p: &Palette, preview: &ImportPreview, currency: &str) {
    let line = |ui: &mut Ui, label: String, value: String| {
        ui.label(RichText::new(label).color(p.text_muted));
        ui.label(RichText::new(value).strong());
        ui.end_row();
    };
    egui::Grid::new(ids::BANK_IMPORT_ROWS)
        .num_columns(2)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            line(ui, t(keys::BANKS_IMPORT_FORMAT), preview.format.clone());
            line(
                ui,
                t(keys::BANKS_IMPORT_PERIOD),
                period_label(&preview.period_from, &preview.period_to),
            );
            line(
                ui,
                t(keys::BANKS_COL_INSERTED),
                t_with(
                    keys::BANKS_IMPORT_ROWS,
                    &[
                        (keys::P_TOTAL, &preview.rows_total.to_string()),
                        (keys::P_NEW, &preview.rows_new.to_string()),
                        (keys::P_DUPLICATED, &preview.rows_duplicated.to_string()),
                    ],
                ),
            );
            line(
                ui,
                t(keys::BANKS_IMPORT_CREDITS),
                money(preview.total_credits_cents, currency),
            );
            line(
                ui,
                t(keys::BANKS_IMPORT_DEBITS),
                money(preview.total_debits_cents, currency),
            );
            if let Some(opening) = preview.opening_balance_cents {
                line(ui, t(keys::BANKS_IMPORT_OPENING), money(opening, currency));
            }
            if let Some(closing) = preview.closing_balance_cents {
                line(ui, t(keys::BANKS_IMPORT_CLOSING), money(closing, currency));
            }
        });
}

fn preview_rows(ui: &mut Ui, p: &Palette, preview: &ImportPreview, currency: &str, height: f32) {
    egui::ScrollArea::vertical()
        .id_salt(ids::BANK_IMPORT_SCROLL)
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            egui::Grid::new(ids::BANK_PREVIEW_TABLE)
                .num_columns(5)
                .striped(true)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    for key in [
                        keys::COL_DATE,
                        keys::BANKS_COL_REFERENCE,
                        keys::COL_DESCRIPTION,
                        keys::COL_AMOUNT,
                        keys::COL_STATUS,
                    ] {
                        widgets::th(ui, p, &t(key));
                    }
                    ui.end_row();
                    for row in preview.rows.iter().take(PREVIEW_ROWS_SHOWN) {
                        let muted = |text: &str| {
                            let text = RichText::new(text);
                            if row.is_duplicate {
                                text.color(p.text_faint)
                            } else {
                                text
                            }
                        };
                        ui.label(muted(&format::display_date(&row.booked_on)));
                        ui.label(muted(&row.reference));
                        ui.add(egui::Label::new(muted(&row.description)).truncate());
                        ui.label(amount_text(p, row.amount_cents, currency));
                        if row.is_duplicate {
                            widgets::badge(
                                ui,
                                &t(keys::BANKS_IMPORT_DUPLICATE),
                                p.warning,
                                p.warning_soft,
                            );
                        } else {
                            ui.label(icons::EMPTY_CELL);
                        }
                        ui.end_row();
                    }
                });
        });
    if preview.rows.len() > PREVIEW_ROWS_SHOWN {
        ui.label(
            RichText::new(t_with(
                keys::BANKS_IMPORT_ROWS_SHOWN,
                &[(keys::P_COUNT, &PREVIEW_ROWS_SHOWN.to_string())],
            ))
            .color(p.text_muted),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::AppError;
    use crate::domain::Locale;
    use crate::i18n;
    use crate::ui::app::error_text;

    fn server(code: &str, message: &str) -> AppError {
        AppError::Server {
            status: 409,
            code: code.into(),
            message: message.into(),
        }
    }

    #[test]
    fn known_bank_codes_are_translated_in_the_active_locale() {
        i18n::set_locale(Locale::En);
        let en = error_text(&server("statement.already_imported", "Ya importado"));
        i18n::set_locale(Locale::Es);
        let es = error_text(&server("statement.already_imported", "Ya importado"));
        assert_eq!(en, i18n::text(Locale::En, keys::BANKS_ERR_ALREADY_IMPORTED));
        assert_eq!(es, i18n::text(Locale::Es, keys::BANKS_ERR_ALREADY_IMPORTED));
        assert_ne!(en, es);
    }

    #[test]
    fn codes_with_parameters_keep_the_server_message() {
        for code in [
            "statement.parse_failed",
            "statement.validation_failed",
            "statement.totals_mismatch",
            "reconciliation.amount_mismatch",
        ] {
            assert_eq!(
                error_text(&server(code, "La línea 12 no cuadra")),
                "La línea 12 no cuadra"
            );
        }
    }

    #[test]
    fn periods_are_shown_as_dates_without_zone_conversion() {
        i18n::set_locale(Locale::Es);
        assert_eq!(
            period_label(&Some("2026-11-01".into()), &Some("2026-11-30".into())),
            "01/11/2026 – 30/11/2026"
        );
        assert_eq!(period_label(&None, &None), icons::EMPTY_CELL);
    }
}
