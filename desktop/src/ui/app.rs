use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use chrono::Utc;
use egui::{Align2, CornerRadius, Frame, Margin, RichText, Stroke};

use super::icons;
use super::ids;
use super::labels;
use super::selection::Selection;
use super::theme::{self, ACCOUNT_BAR_HEIGHT, NAV_HEIGHT, Palette, SPACE_MD, SPACE_SM};
use super::views::{BanksState, ReconState};
use super::widgets;
use crate::application::expiry::{ExpiryState, countdown, expiry_state};
use crate::application::login_flow::LoginFlow;
use crate::application::ports::{AppResult, DocumentPort};
use crate::application::security::SecurityState;
use crate::application::{
    AccountService, AppError, AuthService, BackupService, BankService, ClientService,
    ExportService, InvoiceService, SecurityService, Session, SettingsService, SignIn, TaxService,
    UserService, WithholdingService,
};
use crate::domain::export::ReloadOutage;
use crate::domain::{
    AccountAccess, AppSettings, Attachment, Client, DisplayTotals, Export, Grant, Invoice,
    InvoiceDirection, InvoiceFilter, InvoiceItem, InvoiceStatus, Locale, NewUser, RateFill,
    RateSuggestion, SubtrahendKind, Tax, TaxUnitFill, ThemeMode, User, Withholding,
    rate_source_code,
};
use crate::domain::{Backup, BackupSettings};
use crate::i18n::{self, keys, t, t_with};

const MAX_TOASTS: usize = 4;
const TOAST_OK_SECONDS: f64 = 4.0;
const TOAST_ERROR_SECONDS: f64 = 7.0;
const CONTENT_MAX_WIDTH: f32 = 1180.0;
pub(crate) const INLINE_SEPARATOR: &str = "  ";
pub(crate) const LINE_SEPARATOR: &str = "\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Dashboard,
    Invoices,
    Editor,
    Exports,
    Clients,
    Taxes,
    Withholdings,
    Banks,
    Sharing,
    Users,
    Backups,
    Settings,
}

/// One entry of the top navigation: a plain view or a Cobrar / Pagar group
/// whose menu holds the invoice list and the create action of a direction.
enum NavEntry {
    Tab(View),
    Group(InvoiceDirection),
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum AfterDiscard {
    Go(View),
    NewInvoice(InvoiceDirection),
    OpenInvoices(InvoiceDirection),
    EditInvoice(i64),
    SwitchAccount(i64),
    Logout,
    CloseApp,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum ConfirmAction {
    DeleteClient(i64),
    DeleteInvoice(i64),
    DeleteTax(i64),
    DeleteWithholding(i64),
    DeleteExport(i64),
    DeleteBackup(i64),
    DeleteBankAccount(i64),
    /// An invoice and the movement to unlink from it.
    UnlinkMovement(i64, i64),
    RevokeReader(i64),
    DiscardDraft(AfterDiscard),
}

pub(crate) struct Confirm {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub action: ConfirmAction,
}

struct Toast {
    text: String,
    error: bool,
    expires_at: f64,
}

pub(crate) struct EditorState {
    pub invoice: Invoice,
    pub items: Vec<InvoiceItem>,
    pub attachments: Vec<Attachment>,
    pub pending_files: Vec<PathBuf>,
    pub removed_attachments: Vec<Attachment>,
    pub client_query: String,
    pub error: Option<String>,
    /// Automatic suggestion that filled the rate, kept for its source line.
    pub rate_suggestion: Option<RateSuggestion>,
    /// When the suggestion was received; the age label counts from here.
    pub rate_received_at: Option<Instant>,
    /// The last automatic lookup failed: the rate is entered by hand.
    pub rate_unavailable: bool,
    /// Issue date the U.T. of the tax unit withholdings was resolved for.
    tax_unit_date: Option<String>,
    /// U.T. found for `tax_unit_date`, reused by later tax unit withholdings.
    tax_unit_known: Option<f64>,
    /// No U.T. for the issue date: warn, the server rejects the save.
    pub tax_unit_unavailable: bool,
    snapshot: (Invoice, Vec<InvoiceItem>),
}

impl EditorState {
    fn new(invoice: Invoice) -> Self {
        let items = vec![InvoiceItem::new()];
        Self {
            snapshot: (invoice.clone(), items.clone()),
            invoice,
            items,
            attachments: Vec::new(),
            pending_files: Vec::new(),
            removed_attachments: Vec::new(),
            client_query: String::new(),
            error: None,
            rate_suggestion: None,
            rate_received_at: None,
            rate_unavailable: false,
            tax_unit_date: None,
            tax_unit_known: None,
            tax_unit_unavailable: false,
        }
    }

    fn editing(invoice: Invoice, attachments: Vec<Attachment>) -> Self {
        let mut items = invoice.items.clone();
        if items.is_empty() {
            items.push(InvoiceItem::new());
        }
        let tax_unit_date = Some(invoice.date.clone());
        Self {
            snapshot: (invoice.clone(), items.clone()),
            invoice,
            items,
            attachments,
            pending_files: Vec::new(),
            removed_attachments: Vec::new(),
            client_query: String::new(),
            error: None,
            rate_suggestion: None,
            rate_received_at: None,
            rate_unavailable: false,
            // Stored values stand until the issue date changes.
            tax_unit_date,
            tax_unit_known: None,
            tax_unit_unavailable: false,
        }
    }

    pub fn is_editing(&self) -> bool {
        self.invoice.id.is_some()
    }

    /// Sets the rate after a currency change. The suggestion is only kept
    /// while the field still holds its value (see `shown_suggestion`).
    pub fn apply_rate_fill(&mut self, fill: RateFill) {
        self.rate_suggestion = None;
        self.rate_received_at = None;
        self.rate_unavailable = false;
        match fill {
            RateFill::Same => {
                self.invoice.exchange_rate = 1.0;
                self.invoice.exchange_rate_source = None;
            }
            RateFill::Suggested(suggestion) => {
                self.invoice.exchange_rate = suggestion.rate;
                self.invoice.exchange_rate_source =
                    rate_source_code(&suggestion.source).map(str::to_string);
                self.rate_suggestion = Some(suggestion);
                self.rate_received_at = Some(Instant::now());
            }
            RateFill::Manual => {
                self.invoice.exchange_rate = 0.0;
                self.invoice.exchange_rate_source = None;
                self.rate_unavailable = true;
            }
        }
    }

    fn has_tax_unit_withholding(&self) -> bool {
        self.invoice
            .withholdings
            .iter()
            .any(|w| w.subtrahend_kind == SubtrahendKind::TaxUnitFactor)
    }

    /// Issue date whose U.T. must be requested: there is a tax unit
    /// withholding, the date is valid and differs from the one already
    /// resolved (a loaded document starts with its own date resolved).
    pub fn tax_unit_lookup_due(&self) -> Option<String> {
        if !self.has_tax_unit_withholding() {
            return None;
        }
        let date = self.invoice.date.trim();
        crate::domain::format::parse_date(date)?;
        (self.tax_unit_date.as_deref() != Some(date)).then(|| date.to_string())
    }

    /// Stores the answer for `date` in every tax unit withholding. No U.T.
    /// leaves them without value and raises the warning.
    pub fn apply_tax_unit_fill(&mut self, date: String, fill: TaxUnitFill) {
        self.tax_unit_known = match fill {
            TaxUnitFill::Value(unit) => Some(unit.value),
            TaxUnitFill::Unavailable => None,
        };
        self.tax_unit_date = Some(date);
        for w in self
            .invoice
            .withholdings
            .iter_mut()
            .filter(|w| w.subtrahend_kind == SubtrahendKind::TaxUnitFactor)
        {
            w.tax_unit_value = self.tax_unit_known;
        }
        self.tax_unit_unavailable =
            self.tax_unit_known.is_none() && self.has_tax_unit_withholding();
    }

    /// Gives a newly applied tax unit withholding the U.T. already fetched
    /// for the issue date; drops the warning when none remains.
    pub fn fill_known_tax_unit(&mut self) {
        if let Some(value) = self.tax_unit_known {
            for w in self.invoice.withholdings.iter_mut().filter(|w| {
                w.subtrahend_kind == SubtrahendKind::TaxUnitFactor && w.tax_unit_value.is_none()
            }) {
                w.tax_unit_value = Some(value);
            }
        }
        if !self.has_tax_unit_withholding() {
            self.tax_unit_unavailable = false;
        }
    }

    /// Age in seconds of the shown suggestion: the server age plus the time
    /// elapsed since it was received (monotonic clock, never `fetched_at`).
    pub fn shown_rate_age_seconds(&self) -> Option<u64> {
        let elapsed = self.rate_received_at?.elapsed().as_secs();
        self.shown_suggestion()?.age_seconds_at(elapsed)
    }

    /// The suggestion, only while the rate field still equals it: editing
    /// the value by hand makes it no longer the suggested one.
    pub fn shown_suggestion(&self) -> Option<&RateSuggestion> {
        self.rate_suggestion
            .as_ref()
            .filter(|s| s.rate == self.invoice.exchange_rate)
    }

    /// The source to send with the rate: the shown suggestion's, the stored
    /// one while the rate and currencies are untouched, none for a manual
    /// rate. Called before saving, since the rate field is edited directly.
    pub fn sync_rate_source(&mut self) {
        let stored = &self.snapshot.0;
        let untouched = self.rate_suggestion.is_none()
            && self.invoice.exchange_rate == stored.exchange_rate
            && self.invoice.currency_code == stored.currency_code
            && self.invoice.rate_currency_code == stored.rate_currency_code;
        self.invoice.exchange_rate_source = match self.shown_suggestion() {
            Some(suggestion) => rate_source_code(&suggestion.source).map(str::to_string),
            None if untouched => stored.exchange_rate_source.clone(),
            None => None,
        };
    }

    /// Keeps an open invoice in step with a status changed elsewhere,
    /// without marking it as edited (saving never sends the status).
    fn sync_status(&mut self, invoice_id: i64, status: InvoiceStatus) {
        if self.invoice.id == Some(invoice_id) {
            self.invoice.status = status;
            self.snapshot.0.status = status;
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.invoice != self.snapshot.0
            || self.items != self.snapshot.1
            || !self.pending_files.is_empty()
            || !self.removed_attachments.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditorPane {
    Edit,
    Preview,
}

pub(crate) struct ClientFormState {
    pub client: Client,
    pub error: Option<String>,
    pub from_editor: bool,
}

pub(crate) struct WithholdingFormState {
    pub withholding: Withholding,
    pub error: Option<String>,
}

pub(crate) struct TaxFormState {
    pub tax: Tax,
    pub error: Option<String>,
}

pub(crate) struct DetailState {
    pub invoice: Invoice,
    pub attachments: Vec<Attachment>,
}

pub(crate) struct LoginState {
    pub server_url: String,
    pub username: String,
    pub password: String,
    pub locale: Locale,
    pub error: Option<String>,
    /// Which step the login is on (password, authenticator code, recovery).
    pub flow: LoginFlow,
    /// The code typed in the second step.
    pub code: String,
}

#[derive(Default)]
pub(crate) struct SharingState {
    pub grants: Vec<Grant>,
    pub username: String,
    pub error: Option<String>,
}

#[derive(Default)]
pub(crate) struct UsersState {
    pub list: Vec<User>,
    pub form: NewUser,
    pub error: Option<String>,
}

/// The Exports view list and when it was last loaded (`None` forces a load
/// the next time the view is drawn), plus whether the current failure of the
/// automatic reloads was already reported.
#[derive(Default)]
pub(crate) struct ExportsState {
    pub list: Vec<Export>,
    pub loaded_at: Option<Instant>,
    pub outage: ReloadOutage,
}

/// The Backups view (admin only): the schedule form, the history list and
/// when it was last loaded (`None` forces a load the next time the view is
/// drawn), plus the 422 / validation error shown next to the form.
#[derive(Default)]
pub(crate) struct BackupsState {
    pub settings: BackupSettings,
    pub settings_loaded: bool,
    pub settings_error: Option<String>,
    pub list: Vec<Backup>,
    pub loaded_at: Option<Instant>,
    pub outage: ReloadOutage,
}

pub struct Services {
    pub auth: AuthService,
    pub clients: ClientService,
    pub invoices: InvoiceService,
    pub exports: ExportService,
    pub backups: BackupService,
    pub banks: BankService,
    pub settings: SettingsService,
    pub taxes: TaxService,
    pub withholdings: WithholdingService,
    pub accounts: AccountService,
    pub users: UserService,
    pub security: SecurityService,
    pub documents: Rc<dyn DocumentPort>,
}

pub struct FacturadorApp {
    pub(crate) auth: AuthService,
    pub(crate) client_service: ClientService,
    pub(crate) invoice_service: InvoiceService,
    pub(crate) export_service: ExportService,
    pub(crate) backup_service: BackupService,
    pub(crate) bank_service: BankService,
    pub(crate) settings_service: SettingsService,
    pub(crate) tax_service: TaxService,
    pub(crate) withholding_service: WithholdingService,
    pub(crate) account_service: AccountService,
    pub(crate) user_service: UserService,
    pub(crate) security_service: SecurityService,
    pub(crate) documents: Rc<dyn DocumentPort>,

    pub(crate) session: Option<Session>,
    pub(crate) login: LoginState,

    pub(crate) own_settings: AppSettings,
    pub(crate) settings: AppSettings,
    pub(crate) settings_draft: AppSettings,
    pub(crate) palette: Palette,
    pub(crate) view: View,

    pub(crate) clients: Vec<Client>,
    client_index: HashMap<i64, usize>,
    pub(crate) invoice_counts: HashMap<i64, usize>,
    /// Every issued invoice (Cobrar).
    pub(crate) invoices: Vec<Invoice>,
    /// Every received invoice (Pagar).
    pub(crate) received_invoices: Vec<Invoice>,
    pub(crate) taxes: Vec<Tax>,
    pub(crate) tax_usage: HashMap<i64, i64>,
    pub(crate) withholdings: Vec<Withholding>,
    pub(crate) withholding_usage: HashMap<i64, i64>,
    next_number: String,
    next_payment_number: String,

    pub(crate) invoice_filter: InvoiceFilter,
    pub(crate) invoice_results: Vec<Invoice>,
    pub(crate) invoice_page: usize,
    pub(crate) invoice_filter_error: Option<String>,
    pub(crate) invoice_selection: Selection,

    pub(crate) client_query: String,
    pub(crate) client_doc_filter: String,
    pub(crate) client_page: usize,

    pub(crate) editor: EditorState,
    pub(crate) editor_pane: EditorPane,
    pub(crate) focus_item: Option<usize>,
    pub(crate) client_form: Option<ClientFormState>,
    pub(crate) tax_form: Option<TaxFormState>,
    pub(crate) withholding_form: Option<WithholdingFormState>,
    pub(crate) detail: Option<DetailState>,
    pub(crate) confirm: Option<Confirm>,
    pub(crate) sharing: SharingState,
    pub(crate) users: UsersState,
    pub(crate) exports: ExportsState,
    pub(crate) backups: BackupsState,
    pub(crate) banks: BanksState,
    pub(crate) recon: ReconState,
    pub(crate) security: SecurityState,
    pub(crate) security_qr: Option<egui::TextureHandle>,
    toasts: Vec<Toast>,
    allow_close: bool,
}

pub(crate) fn error_text(error: &AppError) -> String {
    if let AppError::Server { code, .. } = error
        && let Some(key) = crate::domain::bank::error_key(code)
    {
        return t(key);
    }
    match error.server_message() {
        Some(message) if !message.trim().is_empty() => message.to_string(),
        _ => {
            let (key, param) = error.message_key();
            match param {
                Some((name, value)) => t_with(key, &[(name, &value)]),
                None => t(key),
            }
        }
    }
}

impl FacturadorApp {
    pub const PAGE_SIZE: usize = 25;

    pub fn new(
        cc: &eframe::CreationContext<'_>,
        services: Services,
        server_url: String,
        locale: Locale,
    ) -> Self {
        i18n::set_locale(locale);
        services.auth.set_locale(locale);
        let settings = AppSettings {
            locale,
            ..AppSettings::default()
        };
        let palette = theme::apply(&cc.egui_ctx, settings.theme);
        let mut app = Self {
            auth: services.auth,
            client_service: services.clients,
            invoice_service: services.invoices,
            export_service: services.exports,
            backup_service: services.backups,
            bank_service: services.banks,
            settings_service: services.settings,
            tax_service: services.taxes,
            withholding_service: services.withholdings,
            account_service: services.accounts,
            user_service: services.users,
            security_service: services.security,
            documents: services.documents,
            session: None,
            login: LoginState {
                server_url,
                username: String::new(),
                password: String::new(),
                locale,
                error: None,
                flow: LoginFlow::default(),
                code: String::new(),
            },
            own_settings: settings.clone(),
            settings_draft: settings.clone(),
            settings,
            palette,
            view: View::Dashboard,
            clients: Vec::new(),
            client_index: HashMap::new(),
            invoice_counts: HashMap::new(),
            invoices: Vec::new(),
            received_invoices: Vec::new(),
            taxes: Vec::new(),
            tax_usage: HashMap::new(),
            withholdings: Vec::new(),
            withholding_usage: HashMap::new(),
            next_number: String::new(),
            next_payment_number: String::new(),
            invoice_filter: InvoiceFilter::default(),
            invoice_results: Vec::new(),
            invoice_page: 0,
            invoice_filter_error: None,
            invoice_selection: Selection::default(),
            client_query: String::new(),
            client_doc_filter: String::new(),
            client_page: 0,
            editor: EditorState::new(Invoice::new()),
            editor_pane: EditorPane::Edit,
            focus_item: None,
            client_form: None,
            tax_form: None,
            withholding_form: None,
            detail: None,
            confirm: None,
            sharing: SharingState::default(),
            users: UsersState::default(),
            exports: ExportsState::default(),
            backups: BackupsState::default(),
            banks: BanksState::default(),
            recon: ReconState::default(),
            security: SecurityState::default(),
            security_qr: None,
            toasts: Vec::new(),
            allow_close: false,
        };
        app.resume(&cc.egui_ctx);
        app
    }

    pub(crate) fn account(&self) -> Option<AccountAccess> {
        self.session.as_ref().map(|s| s.active().clone())
    }

    pub(crate) fn can_write(&self) -> bool {
        self.session.as_ref().is_some_and(Session::can_write)
    }

    pub(crate) fn is_admin(&self) -> bool {
        self.session.as_ref().is_some_and(Session::is_admin)
    }

    pub(crate) fn fail(&mut self, error: AppError) -> Option<String> {
        if self.auth.expire_on_unauthorized(&error) {
            self.expire_session();
            None
        } else {
            Some(error_text(&error))
        }
    }

    pub(crate) fn report(&mut self, error: AppError) {
        if let Some(text) = self.fail(error) {
            self.toast_error(text);
        }
    }

    pub(crate) fn take<T>(&mut self, result: AppResult<T>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                self.report(error);
                None
            }
        }
    }

    pub(crate) fn apply_locale(&mut self, locale: Locale) {
        i18n::set_locale(locale);
        self.auth.set_locale(locale);
        self.login.locale = locale;
    }

    pub(crate) fn sign_in(&mut self, ctx: &egui::Context) {
        let locale = self.login.locale;
        self.apply_locale(locale);
        let result = self.auth.login(
            &self.login.server_url,
            &self.login.username,
            &self.login.password,
            locale,
        );
        self.login.password.clear();
        match result {
            Ok(SignIn::Done(session, own)) => self.enter_session(ctx, session, *own),
            Ok(SignIn::Mfa(challenge)) => {
                self.login.flow = LoginFlow::challenged(challenge);
                self.login.code.clear();
                self.login.error = None;
            }
            Err(error) => self.login.error = Some(error_text(&error)),
        }
        self.notify_persistence();
    }

    /// Second step of the login: the authenticator code, or (after the user
    /// lost it) the code sent by email.
    pub(crate) fn submit_second_factor(&mut self, ctx: &egui::Context) {
        let Some(token) = self.login.flow.token().map(str::to_string) else {
            return;
        };
        let (url, code, locale) = (
            self.login.server_url.clone(),
            self.login.code.clone(),
            self.login.locale,
        );
        if matches!(self.login.flow, LoginFlow::Recovery { .. }) {
            match self.auth.recover(&url, &token, &code, locale) {
                Ok(recovered) => {
                    self.enter_session(ctx, recovered.session, recovered.settings);
                    if recovered.mfa_reset {
                        self.security.notice = Some(t(keys::SECURITY_MFA_RESET_NOTICE));
                        self.view = View::Settings;
                    }
                }
                Err(error) => self.second_factor_failed(&error),
            }
        } else {
            match self.auth.login_mfa(&url, &token, &code, locale) {
                Ok((session, own)) => self.enter_session(ctx, session, own),
                Err(error) => self.second_factor_failed(&error),
            }
        }
        self.notify_persistence();
    }

    /// Asks the server to email the recovery code.
    pub(crate) fn send_recovery_email(&mut self) {
        let Some(token) = self.login.flow.token().map(str::to_string) else {
            return;
        };
        self.login.flow = std::mem::take(&mut self.login.flow).lost_factor();
        self.login.code.clear();
        match self.auth.send_recovery_email(&token) {
            Ok(sent) => {
                self.login.flow = std::mem::take(&mut self.login.flow).email_sent(sent.email_hint);
                self.login.error = None;
            }
            Err(error) => self.second_factor_failed(&error),
        }
    }

    pub(crate) fn back_in_login(&mut self) {
        self.login.flow = std::mem::take(&mut self.login.flow).back();
        self.login.code.clear();
        self.login.error = None;
    }

    fn second_factor_failed(&mut self, error: &AppError) {
        if error.is_unauthorized() {
            self.login.flow = std::mem::take(&mut self.login.flow).token_invalid();
            self.login.code.clear();
            self.login.error = Some(t(keys::LOGIN_MFA_TOKEN_INVALID));
        } else {
            self.login.error = Some(error_text(error));
        }
    }

    /// Picks up the session kept from the last run, when it is still valid.
    fn resume(&mut self, ctx: &egui::Context) {
        let resumed = self.auth.resume(self.login.locale, Utc::now());
        if let Some(url) = resumed.server_url {
            self.login.server_url = url;
        }
        if let Some(error) = resumed.error {
            self.login.error = Some(error_text(&error));
        }
        if let Some((session, own)) = resumed.restored {
            self.enter_session(ctx, session, own);
        }
        self.notify_persistence();
    }

    fn enter_session(&mut self, ctx: &egui::Context, session: Session, own: AppSettings) {
        self.login.error = None;
        self.login.flow = LoginFlow::default();
        self.login.code.clear();
        self.security = SecurityState::default();
        self.security_qr = None;
        self.apply_locale(own.locale);
        self.palette = theme::apply(ctx, own.theme);
        self.own_settings = own.clone();
        self.settings = own.clone();
        self.settings_draft = own;
        self.session = Some(session);
        self.view = View::Dashboard;
        self.clear_account_state();
        self.reload();
        self.reset_editor();
    }

    fn notify_persistence(&mut self) {
        if self.auth.take_persistence_notice() {
            self.toast_error(t(keys::SESSION_STORE_UNAVAILABLE));
        }
    }

    pub(crate) fn logout(&mut self) {
        if self.editor.is_dirty() {
            self.ask_discard(AfterDiscard::Logout);
            return;
        }
        self.auth.logout();
        self.end_session();
    }

    fn expire_session(&mut self) {
        self.end_session();
        self.login.error = Some(t(keys::ERR_SESSION_EXPIRED));
    }

    /// Ends the session when its token ran out, and returns the seconds left
    /// when the expiry warning is due.
    fn watch_expiry(&mut self, ctx: &egui::Context) -> Option<i64> {
        let session = self.session.as_ref()?;
        match expiry_state(&session.expires_at, Utc::now()) {
            ExpiryState::Expired => {
                self.auth.logout();
                self.expire_session();
                None
            }
            ExpiryState::Warning { remaining } => {
                ctx.request_repaint_after(Duration::from_millis(500));
                Some(remaining)
            }
            ExpiryState::Active { warn_in } => {
                ctx.request_repaint_after(Duration::from_secs(warn_in.clamp(1, 3600) as u64));
                None
            }
        }
    }

    fn keep_session(&mut self) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if let Err(error) = self.auth.refresh(session) {
            self.auth.logout();
            self.expire_session();
            if !error.is_unauthorized() {
                self.login.error = Some(error_text(&error));
            }
        }
        self.notify_persistence();
    }

    fn expiry_modal(&mut self, ctx: &egui::Context, remaining: i64) {
        let p = self.palette;
        let message = t_with(
            keys::SESSION_EXPIRING_MESSAGE,
            &[(keys::P_TIME, &countdown(remaining))],
        );
        let mut stay = false;
        let mut sign_out = false;
        egui::Modal::new(egui::Id::new(ids::EXPIRY_MODAL))
            .frame(widgets::card(&p).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.set_width(400.0);
                ui.horizontal(|ui| {
                    Frame::new()
                        .fill(p.warning_soft)
                        .corner_radius(CornerRadius::same(20))
                        .inner_margin(Margin::same(9))
                        .show(ui, |ui| {
                            ui.label(RichText::new(icons::ERROR).size(18.0).color(p.warning));
                        });
                    ui.label(
                        RichText::new(t(keys::SESSION_EXPIRING_TITLE))
                            .size(18.0)
                            .strong()
                            .color(p.text),
                    );
                });
                ui.add_space(SPACE_SM);
                ui.add(egui::Label::new(RichText::new(&message).color(p.text_muted)).wrap());
                ui.add_space(SPACE_MD);
                egui::Sides::new().show(
                    ui,
                    |_| {},
                    |ui| {
                        if ui
                            .add(widgets::primary_button(&p, &t(keys::SESSION_STAY)))
                            .clicked()
                        {
                            stay = true;
                        }
                        if ui
                            .add(widgets::secondary_button(&p, &t(keys::ACTION_LOGOUT)))
                            .clicked()
                        {
                            sign_out = true;
                        }
                    },
                );
            });
        if stay {
            self.keep_session();
        } else if sign_out {
            self.logout();
        }
    }

    fn end_session(&mut self) {
        self.session = None;
        self.clear_account_state();
        self.sharing = SharingState::default();
        self.users = UsersState::default();
        self.backups = BackupsState::default();
        self.banks = BanksState::default();
        self.recon = ReconState::default();
        self.confirm = None;
        self.editor = EditorState::new(Invoice::new());
        self.view = View::Dashboard;
        self.security = SecurityState::default();
        self.security_qr = None;
        self.login.flow = LoginFlow::default();
        self.login.code.clear();
    }

    fn clear_account_state(&mut self) {
        self.clients.clear();
        self.client_index.clear();
        self.invoice_counts.clear();
        self.invoices.clear();
        self.received_invoices.clear();
        self.taxes.clear();
        self.tax_usage.clear();
        self.withholdings.clear();
        self.withholding_usage.clear();
        self.next_number.clear();
        self.next_payment_number.clear();
        self.invoice_filter = InvoiceFilter::default();
        self.invoice_results.clear();
        self.invoice_page = 0;
        self.invoice_filter_error = None;
        self.invoice_selection = Selection::default();
        self.client_query.clear();
        self.client_doc_filter.clear();
        self.client_page = 0;
        self.client_form = None;
        self.tax_form = None;
        self.withholding_form = None;
        self.detail = None;
        self.exports = ExportsState::default();
        self.banks = BanksState::default();
        self.recon = ReconState::default();
    }

    pub(crate) fn switch_account(&mut self, account_id: i64) {
        if self.account().is_some_and(|a| a.id() == account_id) {
            return;
        }
        if self.editor.is_dirty() {
            self.ask_discard(AfterDiscard::SwitchAccount(account_id));
            return;
        }
        self.activate_account(account_id);
    }

    fn activate_account(&mut self, account_id: i64) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if !session.select(account_id) {
            return;
        }
        let own_active = session.is_own_active();
        let account = session.active().clone();
        self.clear_account_state();
        if own_active {
            self.settings = self.own_settings.clone();
        } else {
            let loaded = self.settings_service.load(&account);
            let Some(settings) = self.take(loaded) else {
                return;
            };
            self.settings = settings;
        }
        self.settings_draft = self.settings.clone();
        if self.view == View::Editor {
            self.view = View::Dashboard;
        }
        self.reload();
        self.reset_editor();
    }

    pub(crate) fn reload(&mut self) {
        let Some(account) = self.account() else {
            return;
        };
        let clients = self.client_service.all(&account);
        let Some(clients) = self.take(clients) else {
            return;
        };
        self.clients = clients;
        self.client_index = self
            .clients
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.id.map(|id| (id, i)))
            .collect();
        let invoices = self.invoice_service.all(&account, InvoiceDirection::Issued);
        let Some(invoices) = self.take(invoices) else {
            return;
        };
        self.invoices = invoices;
        let received = self
            .invoice_service
            .all(&account, InvoiceDirection::Received);
        let Some(received) = self.take(received) else {
            return;
        };
        self.received_invoices = received;
        self.invoice_counts.clear();
        self.tax_usage.clear();
        self.withholding_usage.clear();
        for invoice in self.invoices.iter().chain(&self.received_invoices) {
            *self.invoice_counts.entry(invoice.client_id).or_default() += 1;
            for tax in invoice.taxes.iter().filter_map(|t| t.tax_id) {
                *self.tax_usage.entry(tax).or_default() += 1;
            }
            for w in invoice.withholdings.iter().filter_map(|w| w.withholding_id) {
                *self.withholding_usage.entry(w).or_default() += 1;
            }
        }
        let taxes = self.tax_service.all(&account);
        let Some(taxes) = self.take(taxes) else {
            return;
        };
        self.taxes = taxes;
        let withholdings = self.withholding_service.all(&account);
        let Some(withholdings) = self.take(withholdings) else {
            return;
        };
        self.withholdings = withholdings;
        if account.is_writable() {
            let next =
                self.invoice_service
                    .next_invoice_number(&account, InvoiceDirection::Issued, true);
            let Some(next) = self.take(next) else {
                return;
            };
            self.next_number = next;
            let next = self.invoice_service.next_invoice_number(
                &account,
                InvoiceDirection::Received,
                true,
            );
            let Some(next) = self.take(next) else {
                return;
            };
            self.next_payment_number = next;
        }
        self.run_invoice_search();
        if self.session.is_some() && !self.editor.is_editing() && !self.editor.is_dirty() {
            self.editor = EditorState::new(self.blank_invoice(self.editor.invoice.direction));
        }
    }

    /// The loaded invoices of one direction.
    pub(crate) fn invoices_of(&self, direction: InvoiceDirection) -> &[Invoice] {
        match direction {
            InvoiceDirection::Issued => &self.invoices,
            InvoiceDirection::Received => &self.received_invoices,
        }
    }

    /// The direction (Cobrar or Pagar) the list and export views work on.
    pub(crate) fn list_direction(&self) -> InvoiceDirection {
        self.invoice_filter.direction
    }

    /// Points the invoice list at another direction, with fresh filters and
    /// selection (their fields mean different things per direction).
    pub(crate) fn set_list_direction(&mut self, direction: InvoiceDirection) {
        if self.invoice_filter.direction == direction {
            return;
        }
        self.invoice_filter = InvoiceFilter {
            direction,
            ..InvoiceFilter::default()
        };
        self.invoice_filter_error = None;
        self.search_invoices_anew();
    }

    /// Opens the invoice list of a direction, asking before dropping a draft.
    pub(crate) fn open_invoices(&mut self, direction: InvoiceDirection) {
        if self.view == View::Invoices && self.list_direction() == direction {
            return;
        }
        if self.session.is_none() {
            return;
        }
        if self.view == View::Editor && self.editor.is_dirty() {
            self.ask_discard(AfterDiscard::OpenInvoices(direction));
            return;
        }
        self.show_invoices(direction);
    }

    fn show_invoices(&mut self, direction: InvoiceDirection) {
        self.set_list_direction(direction);
        self.enter_view(View::Invoices);
    }

    /// Switches the fiscal choice of a new collection note and previews the
    /// next number of that sequence. The server assigns the real one on save.
    pub(crate) fn set_editor_fiscal(&mut self, fiscal: bool) {
        if self.editor.invoice.fiscal == fiscal {
            return;
        }
        self.editor.invoice.fiscal = fiscal;
        self.editor.invoice.invoice_number.clear();
        let Some(account) = self.account() else {
            return;
        };
        let preview = self.invoice_service.next_invoice_number(
            &account,
            self.editor.invoice.direction,
            fiscal,
        );
        if let Some(number) = self.take(preview) {
            self.editor.invoice.invoice_number = number;
        }
    }

    pub(crate) fn blank_invoice(&self, direction: InvoiceDirection) -> Invoice {
        let mut taxes = Vec::new();
        for tax in self.taxes.iter().filter(|t| t.active && t.is_default) {
            crate::domain::push_tax(&mut taxes, tax.to_invoice_tax());
        }
        let withholdings = self
            .withholdings
            .iter()
            .filter(|w| w.active && w.is_default)
            .filter_map(|w| w.to_invoice_withholding(&taxes).ok())
            .collect();
        Invoice {
            direction,
            invoice_number: if direction.is_received() {
                self.next_payment_number.clone()
            } else {
                self.next_number.clone()
            },
            currency_code: self.settings.currency_code.clone(),
            currency_symbol: self.settings.currency_symbol.clone(),
            exchange_rate: 1.0,
            rate_currency_code: self.settings.currency_code.clone(),
            rate_currency_symbol: self.settings.currency_symbol.clone(),
            taxes,
            withholdings,
            ..Invoice::new()
        }
    }

    pub(crate) fn run_invoice_search(&mut self) {
        let Some(account) = self.account() else {
            return;
        };
        match self.invoice_service.search(&account, &self.invoice_filter) {
            Ok(results) => {
                self.invoice_results = results;
                self.invoice_filter_error = None;
            }
            Err(error) => {
                if let Some(text) = self.fail(error) {
                    self.invoice_filter_error = Some(text);
                }
            }
        }
        self.invoice_selection
            .sync(self.invoice_results.iter().filter_map(|i| i.id));
        let pages = self.invoice_results.len().div_ceil(Self::PAGE_SIZE).max(1);
        self.invoice_page = self.invoice_page.min(pages - 1);
    }

    /// Runs the search after the filters changed: the selection starts over.
    pub(crate) fn search_invoices_anew(&mut self) {
        self.invoice_selection.reset([]);
        self.invoice_page = 0;
        self.run_invoice_search();
    }

    pub(crate) fn client(&self, id: i64) -> Option<&Client> {
        self.client_index
            .get(&id)
            .and_then(|&i| self.clients.get(i))
    }

    pub(crate) fn client_label(&self, id: i64) -> String {
        self.client(id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| t_with(keys::CLIENT_FALLBACK, &[(keys::P_ID, &id.to_string())]))
    }

    /// Name of an invoice counterparty, with the right fallback when the
    /// client row is gone (client for issued, supplier for received).
    pub(crate) fn counterparty_label(&self, direction: InvoiceDirection, id: i64) -> String {
        match (self.client(id), direction) {
            (Some(c), _) => c.name.clone(),
            (None, InvoiceDirection::Issued) => self.client_label(id),
            (None, InvoiceDirection::Received) => {
                t_with(keys::SUPPLIER_FALLBACK, &[(keys::P_ID, &id.to_string())])
            }
        }
    }

    pub(crate) fn money(&self, value: f64) -> String {
        crate::domain::format::money(value, &self.settings.currency_symbol)
    }

    pub(crate) fn display_totals<'a>(
        &self,
        invoices: impl IntoIterator<Item = &'a Invoice>,
    ) -> DisplayTotals {
        DisplayTotals::of(invoices, &self.settings.currency_code)
    }

    pub(crate) fn others_text(totals: &DisplayTotals, separator: &str) -> Option<String> {
        if totals.others.is_empty() {
            return None;
        }
        let parts: Vec<String> = totals
            .others
            .iter()
            .map(|o| format!("+ {} {}", o.code, crate::domain::format::amount(o.amount)))
            .collect();
        Some(parts.join(separator))
    }

    pub(crate) fn invoice_money(invoice: &Invoice, value: f64) -> String {
        crate::domain::format::money(value, &invoice.currency_symbol)
    }

    pub(crate) fn toast_ok(&mut self, text: impl Into<String>) {
        self.push_toast(text.into(), false);
    }

    pub(crate) fn toast_error(&mut self, text: impl Into<String>) {
        self.push_toast(text.into(), true);
    }

    fn push_toast(&mut self, text: String, error: bool) {
        self.toasts.push(Toast {
            text,
            error,
            expires_at: f64::NAN,
        });
        if self.toasts.len() > MAX_TOASTS {
            self.toasts.remove(0);
        }
    }

    fn enter_view(&mut self, view: View) {
        self.view = view;
        self.recon.picker = None;
        self.recon.mismatch = None;
        match view {
            View::Sharing => self.load_sharing(),
            View::Users => self.load_users(),
            View::Exports => self.load_exports(),
            View::Backups => self.backups = BackupsState::default(),
            View::Banks => self.load_banks(),
            _ => {}
        }
    }

    pub(crate) fn navigate(&mut self, view: View) {
        if self.view == view {
            return;
        }
        if view == View::Editor && !self.can_write() {
            return;
        }
        if matches!(view, View::Users | View::Backups) && !self.is_admin() {
            return;
        }
        if self.view == View::Editor && self.editor.is_dirty() {
            self.ask_discard(AfterDiscard::Go(view));
            return;
        }
        self.enter_view(view);
    }

    pub(crate) fn new_invoice(&mut self, direction: InvoiceDirection) {
        if !self.can_write() {
            return;
        }
        if self.editor.is_dirty() {
            self.ask_discard(AfterDiscard::NewInvoice(direction));
            return;
        }
        self.reset_editor_for(direction);
        self.view = View::Editor;
    }

    pub(crate) fn edit_invoice(&mut self, id: i64) {
        if !self.can_write() {
            return;
        }
        if self.editor.is_dirty() && self.editor.invoice.id != Some(id) {
            self.ask_discard(AfterDiscard::EditInvoice(id));
            return;
        }
        if self.editor.invoice.id == Some(id) {
            self.detail = None;
            self.view = View::Editor;
            return;
        }
        self.open_editor_for(id);
    }

    fn open_editor_for(&mut self, id: i64) {
        let Some(account) = self.account() else {
            return;
        };
        let loaded = self.invoice_service.get(&account, id);
        let Some(invoice) = self.take(loaded) else {
            return;
        };
        let attachments = self.invoice_service.attachments(&account, id);
        let attachments = self.take(attachments).unwrap_or_default();
        if self.session.is_none() {
            return;
        }
        self.recon = ReconState::default();
        self.editor = EditorState::editing(invoice, attachments);
        self.detail = None;
        self.view = View::Editor;
    }

    pub(crate) fn reset_editor(&mut self) {
        self.reset_editor_for(InvoiceDirection::Issued);
    }

    pub(crate) fn reset_editor_for(&mut self, direction: InvoiceDirection) {
        self.editor = EditorState::new(self.blank_invoice(direction));
        self.editor_pane = EditorPane::Edit;
        self.focus_item = None;
    }

    pub(crate) fn ask_discard(&mut self, after: AfterDiscard) {
        let key = if self.editor.is_editing() {
            keys::CONFIRM_DISCARD_EDIT
        } else {
            keys::CONFIRM_DISCARD_NEW
        };
        self.confirm = Some(Confirm {
            title: t(keys::CONFIRM_DISCARD_TITLE),
            message: t(key),
            confirm_label: t(keys::CONFIRM_DISCARD_ACTION),
            action: ConfirmAction::DiscardDraft(after),
        });
    }

    pub(crate) fn ask_delete_invoice(&mut self, id: i64, number: &str) {
        self.confirm = Some(Confirm {
            title: t(keys::CONFIRM_DELETE_INVOICE_TITLE),
            message: t_with(
                keys::CONFIRM_DELETE_INVOICE_MESSAGE,
                &[(keys::P_NUMBER, number)],
            ),
            confirm_label: t(keys::CONFIRM_DELETE_INVOICE_TITLE),
            action: ConfirmAction::DeleteInvoice(id),
        });
    }

    pub(crate) fn ask_delete_client(&mut self, id: i64, name: &str) {
        self.confirm = Some(Confirm {
            title: t(keys::CONFIRM_DELETE_CLIENT_TITLE),
            message: t_with(keys::CONFIRM_DELETE_CLIENT_MESSAGE, &[(keys::P_NAME, name)]),
            confirm_label: t(keys::CONFIRM_DELETE_CLIENT_TITLE),
            action: ConfirmAction::DeleteClient(id),
        });
    }

    fn run_confirmed(&mut self, ctx: &egui::Context, action: ConfirmAction) {
        let account = self.account();
        match action {
            ConfirmAction::DeleteClient(id) => {
                let Some(account) = account else { return };
                let result = self.client_service.delete(&account, id);
                if self.take(result).is_some() {
                    self.toast_ok(t(keys::TOAST_CLIENT_DELETED));
                    self.reload();
                }
            }
            ConfirmAction::DeleteInvoice(id) => {
                let Some(account) = account else { return };
                let result = self.invoice_service.delete(&account, id);
                if self.take(result).is_some() {
                    self.toast_ok(t(keys::TOAST_INVOICE_DELETED));
                    if self
                        .detail
                        .as_ref()
                        .is_some_and(|d| d.invoice.id == Some(id))
                    {
                        self.detail = None;
                    }
                    let was_editing_it = self.editor.invoice.id == Some(id);
                    let direction = self.editor.invoice.direction;
                    self.reload();
                    if was_editing_it {
                        self.reset_editor();
                        if self.view == View::Editor {
                            self.set_list_direction(direction);
                            self.view = View::Invoices;
                        }
                    }
                }
            }
            ConfirmAction::DeleteTax(id) => {
                let Some(account) = account else { return };
                let result = self.tax_service.delete(&account, id);
                if self.take(result).is_some() {
                    self.toast_ok(t(keys::TOAST_TAX_DELETED));
                    self.reload();
                }
            }
            ConfirmAction::DeleteWithholding(id) => {
                let Some(account) = account else { return };
                let result = self.withholding_service.delete(&account, id);
                if self.take(result).is_some() {
                    self.toast_ok(t(keys::TOAST_WITHHOLDING_DELETED));
                    self.reload();
                }
            }
            ConfirmAction::DeleteExport(id) => {
                let Some(account) = account else { return };
                let result = self.export_service.delete(&account, id);
                if self.take(result).is_some() {
                    self.toast_ok(t(keys::TOAST_EXPORT_DELETED));
                }
                self.load_exports();
            }
            ConfirmAction::DeleteBackup(id) => {
                let result = self.backup_service.delete(id);
                if self.take(result).is_some() {
                    self.toast_ok(t(keys::TOAST_BACKUP_DELETED));
                }
                self.load_backups();
            }
            ConfirmAction::DeleteBankAccount(id) => self.delete_bank_account(id),
            ConfirmAction::UnlinkMovement(invoice_id, movement_id) => {
                self.unlink_movement(invoice_id, movement_id)
            }
            ConfirmAction::RevokeReader(reader_id) => {
                let result = self.account_service.revoke(reader_id);
                if self.take(result).is_some() {
                    self.toast_ok(t(keys::TOAST_ACCESS_REVOKED));
                    self.load_sharing();
                }
            }
            ConfirmAction::DiscardDraft(after) => {
                let direction = match after {
                    AfterDiscard::NewInvoice(direction) => direction,
                    _ => InvoiceDirection::Issued,
                };
                self.reset_editor_for(direction);
                match after {
                    AfterDiscard::Go(view) => self.enter_view(view),
                    AfterDiscard::OpenInvoices(direction) => self.show_invoices(direction),
                    AfterDiscard::NewInvoice(_) => self.view = View::Editor,
                    AfterDiscard::EditInvoice(id) => self.open_editor_for(id),
                    AfterDiscard::SwitchAccount(id) => self.activate_account(id),
                    AfterDiscard::Logout => {
                        self.auth.logout();
                        self.end_session();
                    }
                    AfterDiscard::CloseApp => {
                        self.allow_close = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        }
    }

    pub(crate) fn open_detail(&mut self, id: i64) {
        let Some(account) = self.account() else {
            return;
        };
        let loaded = self.invoice_service.get(&account, id);
        let Some(invoice) = self.take(loaded) else {
            return;
        };
        let attachments = self.invoice_service.attachments(&account, id);
        let attachments = self.take(attachments).unwrap_or_default();
        if self.session.is_some() {
            self.recon = ReconState::default();
            self.detail = Some(DetailState {
                invoice,
                attachments,
            });
        }
    }

    pub(crate) fn open_attachment(&mut self, attachment: &Attachment) {
        let Some(account) = self.account() else {
            return;
        };
        let result = self.invoice_service.open_attachment(&account, attachment);
        self.take(result);
    }

    pub(crate) fn open_local_file(&mut self, path: &std::path::Path) {
        let result = self.documents.open_path(path);
        self.take(result);
    }

    /// Asks where to save the invoice and downloads its PDF from the server.
    pub(crate) fn download_invoice_pdf(&mut self, invoice: &Invoice) {
        let (Some(invoice_id), Some(account)) = (invoice.id, self.account()) else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .set_title(t(keys::EXPORT_PDF_DIALOG_TITLE))
            .set_file_name(crate::infrastructure::files::pdf_file_name(
                invoice.direction,
                &invoice.invoice_number,
            ))
            .add_filter(
                t(keys::EXPORT_FILTER_PDF),
                &[crate::infrastructure::files::PDF_EXTENSION],
            )
            .save_file()
        else {
            return;
        };
        let result = self.invoice_service.save_pdf(&account, invoice_id, &path);
        if self.take(result).is_some() {
            self.toast_ok(t_with(
                keys::TOAST_PDF_SAVED,
                &[
                    (keys::P_NUMBER, &invoice.invoice_number),
                    (keys::P_PATH, &path.display().to_string()),
                ],
            ));
        }
    }

    /// Updates every loaded copy of the invoice with a status changed on the
    /// server.
    pub(crate) fn sync_invoice_status(&mut self, invoice_id: i64, status: InvoiceStatus) {
        for invoice in self
            .invoices
            .iter_mut()
            .chain(self.received_invoices.iter_mut())
            .chain(self.invoice_results.iter_mut())
            .chain(self.detail.as_mut().map(|d| &mut d.invoice))
            .filter(|i| i.id == Some(invoice_id))
        {
            invoice.status = status;
        }
        self.editor.sync_status(invoice_id, status);
    }

    /// Changes the payment status and updates every loaded copy of the invoice.
    pub(crate) fn set_invoice_status(&mut self, invoice_id: i64, status: InvoiceStatus) {
        let Some(account) = self.account() else {
            return;
        };
        let result = self
            .invoice_service
            .set_status(&account, invoice_id, status);
        let Some(updated) = self.take(result) else {
            return;
        };
        self.sync_invoice_status(invoice_id, updated.status);
        self.toast_ok(t_with(
            keys::TOAST_STATUS_UPDATED,
            &[
                (keys::P_NUMBER, &updated.invoice_number),
                (
                    keys::P_STATUS,
                    &labels::invoice_status_in(updated.direction, updated.status),
                ),
            ],
        ));
    }

    /// Queues a ZIP export of the selected invoices on the server and tells
    /// the user it is being processed. With nothing selected it only shows a
    /// message and sends nothing.
    pub(crate) fn export_selected_invoices(&mut self) {
        let Some(account) = self.account() else {
            return;
        };
        let ids = self.invoice_selection.ids();
        let result = self.export_service.request(
            &account,
            self.list_direction(),
            &ids,
            chrono::Local::now().naive_local(),
        );
        if self.take(result).is_some() {
            self.toast_ok(t(keys::TOAST_EXPORT_REQUESTED));
            self.exports.loaded_at = None;
        }
    }

    pub(crate) fn open_client_form(&mut self, client: Option<Client>, from_editor: bool) {
        if !self.can_write() {
            return;
        }
        self.client_form = Some(ClientFormState {
            client: client.unwrap_or_else(Client::new),
            error: None,
            from_editor,
        });
    }

    pub(crate) fn set_theme(&mut self, ctx: &egui::Context, mode: ThemeMode) {
        if self.own_settings.theme == mode {
            return;
        }
        let Some(own) = self.session.as_ref().map(|s| s.own().clone()) else {
            return;
        };
        let updated = AppSettings {
            theme: mode,
            ..self.own_settings.clone()
        };
        let result = self.settings_service.save(&own, &updated);
        if let Some(saved) = self.take(result) {
            self.own_settings = saved.clone();
            if self.session.as_ref().is_some_and(Session::is_own_active) {
                self.settings.theme = saved.theme;
                self.settings_draft.theme = saved.theme;
            }
            self.palette = theme::apply(ctx, saved.theme);
        }
    }

    pub(crate) fn load_sharing(&mut self) {
        let grants = self.account_service.grants();
        if let Some(grants) = self.take(grants) {
            self.sharing.grants = grants;
        }
        if let Some(mut session) = self.session.take() {
            let refreshed = self.auth.refresh_accounts(&mut session);
            self.session = Some(session);
            self.take(refreshed);
        }
    }

    pub(crate) fn load_users(&mut self) {
        let users = self.user_service.all();
        if let Some(users) = self.take(users) {
            self.users.list = users;
        }
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        egui::TopBottomPanel::top(ids::TOP_NAV)
            .exact_height(NAV_HEIGHT)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(p.nav)
                    .inner_margin(Margin::symmetric(20, 0)),
            )
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                ui.painter().hline(
                    (rect.left() - 20.0)..=(rect.right() + 20.0),
                    rect.bottom() - 0.5,
                    Stroke::new(1.0_f32, p.border),
                );
                let writable = self.can_write();
                let mut entries: Vec<(NavEntry, String)> = vec![
                    (NavEntry::Tab(View::Dashboard), t(keys::NAV_HOME)),
                    (
                        NavEntry::Group(InvoiceDirection::Issued),
                        t(keys::NAV_RECEIVABLES),
                    ),
                    (
                        NavEntry::Group(InvoiceDirection::Received),
                        t(keys::NAV_PAYABLES),
                    ),
                    (NavEntry::Tab(View::Exports), t(keys::NAV_EXPORTS)),
                    (NavEntry::Tab(View::Clients), t(keys::NAV_CLIENTS)),
                    (NavEntry::Tab(View::Taxes), t(keys::NAV_TAXES)),
                    (NavEntry::Tab(View::Withholdings), t(keys::NAV_WITHHOLDINGS)),
                    (NavEntry::Tab(View::Banks), t(keys::NAV_BANKS)),
                    (NavEntry::Tab(View::Sharing), t(keys::NAV_SHARING)),
                ];
                if self.is_admin() {
                    entries.push((NavEntry::Tab(View::Users), t(keys::NAV_USERS)));
                    entries.push((NavEntry::Tab(View::Backups), t(keys::NAV_BACKUPS)));
                }
                entries.push((NavEntry::Tab(View::Settings), t(keys::NAV_SETTINGS)));
                let create_direction = match self.view {
                    View::Editor => self.editor.invoice.direction,
                    View::Invoices => self.list_direction(),
                    _ => InvoiceDirection::Issued,
                };
                if writable
                    && (self.view == View::Editor
                        || self.editor.is_dirty()
                        || self.editor.is_editing())
                {
                    let label = if self.editor.is_editing() {
                        labels::invoice_edit_title(
                            self.editor.invoice.direction,
                            &self.editor.invoice.invoice_number,
                        )
                    } else {
                        t(keys::NAV_DRAFT)
                    };
                    let label = if self.editor.is_dirty() {
                        format!("{label} {}", icons::DIRTY_MARK)
                    } else {
                        label
                    };
                    entries.insert(3, (NavEntry::Tab(View::Editor), label));
                }

                let mut go_to = None;
                let mut open_list = None;
                let mut create = None;
                let mut create_from_menu = None;
                let mut toggle_theme = None;
                let theme = self.own_settings.theme;
                let app_name = t(keys::APP_NAME);
                let brand_tip = if self.settings.issuer_name.trim().is_empty() {
                    app_name.clone()
                } else {
                    format!("{app_name} · {}", self.settings.issuer_name)
                };
                let current = self.view;
                let list_direction = self.list_direction();
                egui::Sides::new().height(NAV_HEIGHT).show(
                    ui,
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        widgets::brand_mark(ui, &p, icons::BRAND).on_hover_text(brand_tip);
                        ui.add_space(6.0);
                        ui.label(RichText::new(&app_name).size(16.0).strong().color(p.text));
                        ui.add_space(18.0);
                        for (entry, label) in entries {
                            match entry {
                                NavEntry::Tab(view) => {
                                    if widgets::nav_tab(ui, &p, &label, current == view).clicked() {
                                        go_to = Some(view);
                                    }
                                }
                                NavEntry::Group(direction) => {
                                    let active =
                                        current == View::Invoices && list_direction == direction;
                                    let tab = widgets::nav_tab(ui, &p, &label, active);
                                    egui::Popup::menu(&tab).show(|ui| {
                                        ui.set_min_width(180.0);
                                        let (list_key, create_key) = match direction {
                                            InvoiceDirection::Issued => {
                                                (keys::NAV_INVOICES, keys::ACTION_CREATE_INVOICE)
                                            }
                                            InvoiceDirection::Received => (
                                                keys::NAV_RECEIVED_INVOICES,
                                                keys::NAV_RECORD_INVOICE,
                                            ),
                                        };
                                        if ui.button(t(list_key)).clicked() {
                                            open_list = Some(direction);
                                            ui.close();
                                        }
                                        if writable && ui.button(t(create_key)).clicked() {
                                            create_from_menu = Some(direction);
                                            ui.close();
                                        }
                                    });
                                }
                            }
                        }
                    },
                    |ui| {
                        let (create_key, create_tip) = match create_direction {
                            InvoiceDirection::Issued => {
                                (keys::ACTION_CREATE_INVOICE, keys::ACTION_CREATE_INVOICE_TIP)
                            }
                            InvoiceDirection::Received => {
                                (keys::NAV_RECORD_INVOICE, keys::EDITOR_NEW_SUPPLIER_TIP)
                            }
                        };
                        if writable
                            && ui
                                .add(widgets::primary_button(&p, &t(create_key)))
                                .on_hover_text(t(create_tip))
                                .clicked()
                        {
                            create = Some(create_direction);
                        }
                        let (next, icon, tip) = match theme {
                            ThemeMode::Dark => {
                                (ThemeMode::Light, icons::SUN, keys::THEME_USE_LIGHT)
                            }
                            ThemeMode::Light => {
                                (ThemeMode::Dark, icons::MOON, keys::THEME_USE_DARK)
                            }
                        };
                        if widgets::icon_button(ui, &p, icon, &t(tip)).clicked() {
                            toggle_theme = Some(next);
                        }
                    },
                );
                if let Some(view) = go_to {
                    self.navigate(view);
                }
                if let Some(direction) = open_list {
                    self.open_invoices(direction);
                }
                if let Some(direction) = create.or(create_from_menu) {
                    self.new_invoice(direction);
                }
                if let Some(mode) = toggle_theme {
                    self.set_theme(ctx, mode);
                }
            });
    }

    fn account_bar(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let accounts: Vec<AccountAccess> = session.accounts.clone();
        let active = session.active().clone();
        let me = session.user.clone();
        let mut picked = None;
        let mut logout = false;
        let fill = if active.is_writable() {
            p.surface_alt
        } else {
            p.warning_soft
        };
        egui::TopBottomPanel::top(ids::ACCOUNT_BAR)
            .exact_height(ACCOUNT_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(fill)
                    .inner_margin(Margin::symmetric(20, 0)),
            )
            .show(ctx, |ui| {
                egui::Sides::new().height(ACCOUNT_BAR_HEIGHT).show(
                    ui,
                    |ui| {
                        ui.label(RichText::new(t(keys::ACCOUNT_LABEL)).color(p.text_muted));
                        egui::ComboBox::from_id_salt(ids::ACCOUNT_SWITCHER)
                            .width(240.0)
                            .selected_text(account_label(&active, me.id))
                            .show_ui(ui, |ui| {
                                for account in &accounts {
                                    if ui
                                        .selectable_label(
                                            account.id() == active.id(),
                                            account_label(account, me.id),
                                        )
                                        .clicked()
                                    {
                                        picked = Some(account.id());
                                    }
                                }
                            });
                        if !active.is_writable() {
                            ui.add_space(SPACE_SM);
                            widgets::badge(
                                ui,
                                &icons::with_icon(
                                    icons::READ_ONLY,
                                    &t_with(
                                        keys::ACCOUNT_READ_ONLY_BY,
                                        &[(keys::P_NAME, &active.owner.display_name)],
                                    ),
                                ),
                                p.warning,
                                p.surface,
                            );
                        }
                    },
                    |ui| {
                        if ui
                            .add(widgets::secondary_button(
                                &p,
                                &icons::with_icon(icons::LOGOUT, &t(keys::ACTION_LOGOUT)),
                            ))
                            .clicked()
                        {
                            logout = true;
                        }
                        let role = if me.is_admin() {
                            t(keys::ROLE_ADMIN)
                        } else {
                            t(keys::ROLE_USER)
                        };
                        widgets::badge(ui, &role, p.accent_hover, p.accent_soft);
                        ui.label(
                            RichText::new(icons::with_icon(icons::USER, &me.display_name))
                                .color(p.text),
                        );
                    },
                );
            });
        if let Some(id) = picked {
            self.switch_account(id);
        }
        if logout {
            self.logout();
        }
    }

    fn show_toasts(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        for toast in &mut self.toasts {
            if toast.expires_at.is_nan() {
                toast.expires_at = now
                    + if toast.error {
                        TOAST_ERROR_SECONDS
                    } else {
                        TOAST_OK_SECONDS
                    };
            }
        }
        self.toasts.retain(|t| t.expires_at > now);
        if self.toasts.is_empty() {
            return;
        }
        let p = self.palette;
        let mut dismissed = None;
        let close_tip = t(keys::TOAST_CLOSE_TIP);
        egui::Area::new(egui::Id::new(ids::TOASTS))
            .anchor(Align2::RIGHT_BOTTOM, [-20.0, -20.0])
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                for (i, toast) in self.toasts.iter().enumerate() {
                    let (accent, icon) = if toast.error {
                        (p.danger, icons::ERROR)
                    } else {
                        (p.success, icons::OK)
                    };
                    let response = Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0_f32, accent.gamma_multiply(0.7)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 10))
                        .shadow(egui::Shadow {
                            offset: [0, 4],
                            blur: 16,
                            spread: 0,
                            color: egui::Color32::from_black_alpha(60),
                        })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(icon).size(16.0).color(accent));
                                ui.add(
                                    egui::Label::new(RichText::new(&toast.text).color(p.text))
                                        .wrap(),
                                );
                            });
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_text(&close_tip);
                    if response.clicked() {
                        dismissed = Some(i);
                    }
                    ui.add_space(6.0);
                }
            });
        if let Some(i) = dismissed {
            self.toasts.remove(i);
        }
        let next = self
            .toasts
            .iter()
            .map(|t| t.expires_at)
            .fold(f64::INFINITY, f64::min);
        if next.is_finite() {
            ctx.request_repaint_after(Duration::from_secs_f64((next - now).max(0.05)));
        }
    }

    fn show_confirm(&mut self, ctx: &egui::Context) {
        let Some(confirm) = &self.confirm else { return };
        let p = self.palette;
        let (title, message, label, action) = (
            confirm.title.clone(),
            confirm.message.clone(),
            confirm.confirm_label.clone(),
            confirm.action,
        );
        let mut decision: Option<bool> = None;

        let modal = egui::Modal::new(egui::Id::new(ids::CONFIRM_MODAL))
            .frame(widgets::card(&p).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.set_width(400.0);
                ui.horizontal(|ui| {
                    Frame::new()
                        .fill(p.danger_soft)
                        .corner_radius(CornerRadius::same(20))
                        .inner_margin(Margin::same(9))
                        .show(ui, |ui| {
                            ui.label(RichText::new(icons::ERROR).size(18.0).color(p.danger));
                        });
                    ui.label(RichText::new(&title).size(18.0).strong().color(p.text));
                });
                ui.add_space(SPACE_SM);
                ui.add(egui::Label::new(RichText::new(&message).color(p.text_muted)).wrap());
                ui.add_space(SPACE_MD);
                egui::Sides::new().show(
                    ui,
                    |_| {},
                    |ui| {
                        if ui.add(widgets::danger_button(&p, &label)).clicked() {
                            decision = Some(true);
                        }
                        if ui
                            .add(widgets::secondary_button(&p, &t(keys::ACTION_CANCEL)))
                            .clicked()
                        {
                            decision = Some(false);
                        }
                    },
                );
            });
        if modal.should_close() && decision.is_none() {
            decision = Some(false);
        }
        match decision {
            Some(true) => {
                self.confirm = None;
                self.run_confirmed(ctx, action);
            }
            Some(false) => self.confirm = None,
            None => {}
        }
    }

    fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.editor.is_dirty()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.ask_discard(AfterDiscard::CloseApp);
        }
    }

    fn main_shell(&mut self, ctx: &egui::Context) {
        self.top_bar(ctx);
        self.account_bar(ctx);
        if self.session.is_none() {
            return;
        }
        let p = self.palette;
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(24, 20)),
            )
            .show(ctx, |ui| {
                if self.view == View::Editor {
                    self.editor_view(ui);
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt((ids::MAIN_SCROLL, self.view as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = ui.available_width().min(CONTENT_MAX_WIDTH);
                        let pad = ((ui.available_width() - width) / 2.0).max(0.0);
                        ui.horizontal_top(|ui| {
                            ui.add_space(pad);
                            ui.vertical(|ui| {
                                ui.set_width(width);
                                match self.view {
                                    View::Dashboard => self.dashboard_view(ui),
                                    View::Invoices => self.invoices_view(ui),
                                    View::Exports => self.exports_view(ui),
                                    View::Editor => {}
                                    View::Clients => self.clients_view(ui),
                                    View::Taxes => self.taxes_view(ui),
                                    View::Withholdings => self.withholdings_view(ui),
                                    View::Sharing => self.sharing_view(ui),
                                    View::Users => self.users_view(ui),
                                    View::Backups => self.backups_view(ui),
                                    View::Banks => self.banks_view(ui),
                                    View::Settings => self.settings_view(ui),
                                }
                                ui.add_space(SPACE_MD);
                            });
                        });
                    });
            });

        if self.confirm.is_none() && self.session.is_some() {
            self.client_form_modal(ctx);
            self.tax_form_modal(ctx);
            self.withholding_form_modal(ctx);
            self.bank_account_form_modal(ctx);
            self.bank_import_modal(ctx);
            self.recon_modals(ctx);
            if self.client_form.is_none()
                && self.tax_form.is_none()
                && self.withholding_form.is_none()
                && self.banks.account_form.is_none()
                && self.banks.import.is_none()
            {
                self.detail_modal(ctx);
            }
        }
    }
}

fn account_label(account: &AccountAccess, my_id: i64) -> String {
    if account.id() == my_id {
        t(keys::ACCOUNT_MINE)
    } else {
        t_with(
            keys::ACCOUNT_SHARED_ITEM,
            &[
                (keys::P_NAME, &account.owner.display_name),
                (keys::P_USERNAME, &account.owner.username),
            ],
        )
    }
}

impl eframe::App for FacturadorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_close_request(ctx);
        let warning = self.watch_expiry(ctx);
        if self.session.is_some() {
            self.main_shell(ctx);
        }
        if self.session.is_none() {
            self.login_view(ctx);
        }
        if let Some(remaining) = warning.filter(|_| self.confirm.is_none()) {
            self.expiry_modal(ctx, remaining);
        }
        self.show_confirm(ctx);
        self.show_toasts(ctx);
    }
}

pub struct StartupError(pub String);

impl eframe::App for StartupError {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                ui.heading(t(keys::STARTUP_ERROR_TITLE));
                ui.add_space(12.0);
                ui.label(&self.0);
            });
        });
    }
}

#[cfg(test)]
mod editor_rate_tests {
    use super::*;

    fn quote(rate: f64) -> RateSuggestion {
        RateSuggestion {
            rate,
            source: "BCV".into(),
            source_url: "https://www.bcv.org.ve/".into(),
            fetched_at: "2026-11-25T12:00:00Z".into(),
            age_seconds: None,
            stale: false,
        }
    }

    #[test]
    fn shown_age_counts_from_receipt_and_needs_the_server_age() {
        let mut editor = EditorState::new(Invoice::new());
        let mut aged = quote(36.5);
        aged.age_seconds = Some(240);
        editor.apply_rate_fill(RateFill::Suggested(aged));
        let age = editor.shown_rate_age_seconds().unwrap();
        assert!((240..245).contains(&age));
        editor.rate_received_at = Some(Instant::now() - Duration::from_secs(60));
        assert!(editor.shown_rate_age_seconds().unwrap() >= 300);
        editor.invoice.exchange_rate = 40.0;
        assert_eq!(editor.shown_rate_age_seconds(), None);
        editor.apply_rate_fill(RateFill::Suggested(quote(36.5)));
        assert_eq!(editor.shown_rate_age_seconds(), None);
    }

    #[test]
    fn suggestion_fills_the_rate_and_is_shown() {
        let mut editor = EditorState::new(Invoice::new());
        editor.apply_rate_fill(RateFill::Suggested(quote(36.5)));
        assert_eq!(editor.invoice.exchange_rate, 36.5);
        assert_eq!(editor.shown_suggestion().map(|s| s.rate), Some(36.5));
        assert!(!editor.rate_unavailable);
    }

    fn quote_from(source: &str, rate: f64) -> RateSuggestion {
        RateSuggestion {
            source: source.into(),
            ..quote(rate)
        }
    }

    #[test]
    fn applying_a_suggestion_records_its_source_code() {
        let mut editor = EditorState::new(Invoice::new());
        editor.apply_rate_fill(RateFill::Suggested(quote_from("Binance P2P", 40.0)));
        editor.sync_rate_source();
        assert_eq!(
            editor.invoice.exchange_rate_source.as_deref(),
            Some("binance_p2p")
        );
        editor.apply_rate_fill(RateFill::Suggested(quote_from("Unknown", 40.0)));
        editor.sync_rate_source();
        assert_eq!(editor.invoice.exchange_rate_source, None);
    }

    #[test]
    fn a_manual_rate_sends_no_source() {
        let mut editor = EditorState::new(Invoice::new());
        editor.apply_rate_fill(RateFill::Suggested(quote_from("Binance P2P", 40.0)));
        editor.invoice.exchange_rate = 41.0;
        editor.sync_rate_source();
        assert_eq!(editor.invoice.exchange_rate_source, None);
        editor.apply_rate_fill(RateFill::Manual);
        editor.sync_rate_source();
        assert_eq!(editor.invoice.exchange_rate_source, None);
        editor.apply_rate_fill(RateFill::Same);
        editor.sync_rate_source();
        assert_eq!(editor.invoice.exchange_rate_source, None);
    }

    #[test]
    fn a_loaded_source_stays_until_the_rate_changes() {
        let loaded = Invoice {
            id: Some(3),
            exchange_rate: 40.0,
            exchange_rate_source: Some("binance_p2p".into()),
            currency_code: "VES".into(),
            rate_currency_code: "USDT".into(),
            ..Invoice::new()
        };
        let mut editor = EditorState::editing(loaded, Vec::new());
        editor.sync_rate_source();
        assert_eq!(
            editor.invoice.exchange_rate_source.as_deref(),
            Some("binance_p2p")
        );
        editor.invoice.exchange_rate = 41.0;
        editor.sync_rate_source();
        assert_eq!(editor.invoice.exchange_rate_source, None);
    }

    #[test]
    fn editing_the_rate_hides_the_suggestion() {
        let mut editor = EditorState::new(Invoice::new());
        editor.apply_rate_fill(RateFill::Suggested(quote(36.5)));
        editor.invoice.exchange_rate = 37.0;
        assert!(editor.shown_suggestion().is_none());
    }

    #[test]
    fn failed_suggestion_leaves_the_rate_empty_with_the_manual_message() {
        let mut editor = EditorState::new(Invoice::new());
        editor.apply_rate_fill(RateFill::Suggested(quote(36.5)));
        editor.apply_rate_fill(RateFill::Manual);
        assert_eq!(editor.invoice.exchange_rate, 0.0);
        assert!(editor.rate_unavailable);
        assert!(editor.shown_suggestion().is_none());
    }

    #[test]
    fn reference_currency_resets_to_rate_one_and_drops_the_previous_suggestion() {
        let mut editor = EditorState::new(Invoice::new());
        editor.apply_rate_fill(RateFill::Suggested(quote(36.5)));
        editor.apply_rate_fill(RateFill::Same);
        assert_eq!(editor.invoice.exchange_rate, 1.0);
        assert!(editor.shown_suggestion().is_none());
        assert!(!editor.rate_unavailable);
    }
}

#[cfg(test)]
mod editor_tax_unit_tests {
    use super::*;
    use crate::domain::{InvoiceWithholding, SubtrahendKind, TaxUnit, TaxUnitFill, Withholding};

    fn unit(value: f64) -> TaxUnitFill {
        TaxUnitFill::Value(TaxUnit {
            valid_from: "2025-06-02".into(),
            value,
            gazette_ref: None,
        })
    }

    fn applied(kind: SubtrahendKind) -> InvoiceWithholding {
        let catalog = Withholding {
            rate: 3.0,
            subtrahend_kind: kind,
            subtrahend_factor: Some(83.3334),
            ..Withholding::new()
        };
        catalog.to_invoice_withholding(&[]).unwrap()
    }

    fn editor_with(kind: SubtrahendKind, date: &str) -> EditorState {
        let mut editor = EditorState::new(Invoice::new());
        editor.invoice.date = date.into();
        editor.invoice.withholdings = vec![applied(kind)];
        editor
    }

    #[test]
    fn applying_a_tax_unit_withholding_asks_for_the_u_t_of_the_issue_date() {
        let editor = editor_with(SubtrahendKind::TaxUnitFactor, "2026-11-20");
        assert_eq!(editor.tax_unit_lookup_due().as_deref(), Some("2026-11-20"));
    }

    #[test]
    fn no_lookup_without_a_tax_unit_withholding_or_with_an_invalid_date() {
        assert_eq!(
            editor_with(SubtrahendKind::Fixed, "2026-11-20").tax_unit_lookup_due(),
            None
        );
        assert_eq!(
            editor_with(SubtrahendKind::None, "2026-11-20").tax_unit_lookup_due(),
            None
        );
        assert_eq!(
            editor_with(SubtrahendKind::TaxUnitFactor, "2026-1").tax_unit_lookup_due(),
            None
        );
    }

    #[test]
    fn the_fetched_value_fills_the_preview_and_is_not_asked_twice() {
        let mut editor = editor_with(SubtrahendKind::TaxUnitFactor, "2026-11-20");
        editor.apply_tax_unit_fill("2026-11-20".into(), unit(43.0));
        let w = &editor.invoice.withholdings[0];
        assert_eq!(w.tax_unit_value, Some(43.0));
        assert_eq!(w.effective_subtrahend(), Some(107.5));
        assert!(!editor.tax_unit_unavailable);
        assert_eq!(editor.tax_unit_lookup_due(), None);
        // A second tax unit withholding reuses the value already fetched.
        editor
            .invoice
            .withholdings
            .push(applied(SubtrahendKind::TaxUnitFactor));
        assert_eq!(editor.tax_unit_lookup_due(), None);
        editor.fill_known_tax_unit();
        assert_eq!(editor.invoice.withholdings[1].tax_unit_value, Some(43.0));
    }

    #[test]
    fn an_unavailable_u_t_shows_the_warning_and_subtracts_nothing() {
        let mut editor = editor_with(SubtrahendKind::TaxUnitFactor, "1999-01-01");
        editor.apply_tax_unit_fill("1999-01-01".into(), TaxUnitFill::Unavailable);
        assert!(editor.tax_unit_unavailable);
        let w = &editor.invoice.withholdings[0];
        assert_eq!(w.tax_unit_value, None);
        assert_eq!(w.effective_subtrahend(), None);
        assert_eq!(editor.tax_unit_lookup_due(), None);
        // Removing the withholding clears the warning.
        editor.invoice.withholdings.clear();
        editor.fill_known_tax_unit();
        assert!(!editor.tax_unit_unavailable);
    }

    #[test]
    fn changing_the_issue_date_asks_again_and_replaces_the_value() {
        let mut editor = editor_with(SubtrahendKind::TaxUnitFactor, "2026-11-20");
        editor.apply_tax_unit_fill("2026-11-20".into(), unit(43.0));
        editor.invoice.date = "2024-01-10".into();
        assert_eq!(editor.tax_unit_lookup_due().as_deref(), Some("2024-01-10"));
        editor.apply_tax_unit_fill("2024-01-10".into(), unit(9.0));
        assert_eq!(editor.invoice.withholdings[0].tax_unit_value, Some(9.0));
    }

    #[test]
    fn a_loaded_document_keeps_its_stored_u_t_until_the_date_changes() {
        let mut stored = applied(SubtrahendKind::TaxUnitFactor);
        stored.tax_unit_value = Some(43.0);
        let invoice = Invoice {
            id: Some(7),
            date: "2026-03-01".into(),
            withholdings: vec![stored],
            ..Invoice::new()
        };
        let mut editor = EditorState::editing(invoice, Vec::new());
        assert_eq!(editor.tax_unit_lookup_due(), None);
        assert_eq!(editor.invoice.withholdings[0].tax_unit_value, Some(43.0));
        editor.invoice.date = "2026-04-01".into();
        assert_eq!(editor.tax_unit_lookup_due().as_deref(), Some("2026-04-01"));
    }
}
