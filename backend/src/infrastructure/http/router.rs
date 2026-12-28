use std::time::Duration;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::header::{
    ACCEPT, ACCEPT_LANGUAGE, AUTHORIZATION, CONTENT_DISPOSITION, CONTENT_TYPE,
};
use axum::http::{HeaderValue, Method};
use axum::middleware::from_fn_with_state;
use axum::routing::{delete, get, post, put};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::trace::TraceLayer;

use super::error::{localize_errors, route_not_found};
use super::handlers::{
    accounts, attachments, auth, backups, bank_sync, banks, clients, exchange_rates, exports,
    health, invoices, mail_senders, mail_templates, passkeys, pockets, recurring, security,
    settings, setup, system_mail, tax_units, taxes, users, withholdings,
};
use super::routes::{
    ACCOUNT_GRANT, ACCOUNT_GRANTS, ACCOUNTS, ADMIN_MAIL_SETTINGS, ADMIN_MAIL_TEST, API_PREFIX,
    ATTACHMENT, ATTACHMENT_SEND_BY_EMAIL, ATTACHMENTS, BACKUP, BACKUP_DOWNLOAD, BACKUPS,
    BACKUPS_SETTINGS, BANK_ACCOUNT, BANK_ACCOUNT_STATEMENTS, BANK_ACCOUNT_SYNC,
    BANK_ACCOUNT_SYNC_DISABLE, BANK_ACCOUNT_SYNC_ENABLE, BANK_ACCOUNT_SYNC_PROVIDERS,
    BANK_ACCOUNT_SYNC_RUNS, BANK_ACCOUNTS, BANK_MOVEMENTS, BANK_SYNC_CONFIGS, BANK_SYNC_CYCLE,
    BANK_SYNC_CYCLE_ACTIVE, BANK_SYNC_CYCLES, BANK_SYNC_SETTINGS, CLIENT, CLIENTS,
    EXCHANGE_RATE_SUGGESTION, EXPORT, EXPORT_DOWNLOAD, EXPORTS, HEALTH, INVOICE, INVOICE_BANK_LINK,
    INVOICE_BANK_LINKS, INVOICE_EMAIL, INVOICE_LAST_RATE, INVOICE_NEXT_NUMBER, INVOICE_PDF,
    INVOICE_STATUS, INVOICES, INVOICES_EXPORT, INVOICES_PAGE, INVOICES_SUMMARY, LOGIN, LOGIN_MFA,
    LOGIN_MFA_EMAIL, LOGIN_MFA_RECOVER, LOGIN_PASSKEY_FINISH, LOGIN_PASSKEY_START, LOGOUT,
    MAIL_SENDER, MAIL_SENDER_DEFAULT, MAIL_SENDER_MICROSOFT, MAIL_SENDER_MICROSOFT_CONNECT,
    MAIL_SENDER_MICROSOFT_POLL, MAIL_SENDER_TEST, MAIL_SENDERS, MAIL_TEMPLATE,
    MAIL_TEMPLATE_DEFAULT, MAIL_TEMPLATE_PREVIEW, MAIL_TEMPLATE_VARIABLES, MAIL_TEMPLATES, ME,
    MOVEMENTS_EXPORT, MY_EMAIL, MY_EMAIL_VERIFY, MY_GRANT, MY_GRANTS, MY_MFA_DISABLE,
    MY_MFA_DISABLE_EMAIL, MY_MFA_ENABLE, MY_MFA_SETUP, MY_PASSKEY, MY_PASSKEY_REGISTER_FINISH,
    MY_PASSKEY_REGISTER_START, MY_PASSKEYS, MY_PASSWORD, POCKET, POCKET_ATTACHMENT,
    POCKET_ATTACHMENTS, POCKET_MOVEMENT, POCKET_MOVEMENTS, POCKETS, RECURRING_INVOICE,
    RECURRING_INVOICE_ACTIVE, RECURRING_INVOICE_AUTO_SEND, RECURRING_INVOICE_GENERATE,
    RECURRING_INVOICE_RUNS, RECURRING_INVOICES, REFRESH, SETTINGS, SETUP_ADMIN, SETUP_STATUS,
    STATEMENT, TAX, TAX_UNIT, TAX_UNITS, TAX_UNITS_ON, TAXES, USER_ADMIN, USER_PASSWORD,
    USER_STATUS, USERS, WITHHOLDING, WITHHOLDINGS,
};
use super::state::AppState;
use super::timeout::{DEFAULT_REQUEST_TIMEOUT, RequestBounds, bounded};
use crate::infrastructure::exchange_rates::DEFAULT_TIMEOUT_SECONDS as DEFAULT_RATE_TIMEOUT_SECONDS;

pub const JSON_BODY_LIMIT_BYTES: usize = 1_048_576;
pub const MAX_FILES_PER_UPLOAD: usize = 20;
pub const MULTIPART_OVERHEAD_BYTES: usize = 65_536;
pub const WILDCARD_ORIGIN: &str = "*";
const DEFAULT_RATE_TIMEOUT: Duration = Duration::from_secs(DEFAULT_RATE_TIMEOUT_SECONDS);
const CORS_MAX_AGE: Duration = Duration::from_secs(3600);

fn cors(origins: &[String]) -> CorsLayer {
    let allow_origin = if origins.iter().any(|origin| origin == WILDCARD_ORIGIN) {
        AllowOrigin::any()
    } else {
        AllowOrigin::list(
            origins
                .iter()
                .filter_map(|origin| HeaderValue::from_str(origin).ok()),
        )
    };
    CorsLayer::new()
        .allow_origin(allow_origin)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([AUTHORIZATION, CONTENT_TYPE, ACCEPT, ACCEPT_LANGUAGE])
        .expose_headers([CONTENT_DISPOSITION, CONTENT_TYPE])
        .max_age(CORS_MAX_AGE)
}

pub fn router(state: AppState, cors_origins: &[String]) -> Router {
    router_with_bounds(
        state,
        cors_origins,
        RequestBounds::production(DEFAULT_REQUEST_TIMEOUT, DEFAULT_RATE_TIMEOUT),
    )
}

/// The router with the request bounds the operator chose.
pub fn router_with_bounds(
    state: AppState,
    cors_origins: &[String],
    bounds: RequestBounds,
) -> Router {
    let upload_limit = state
        .max_upload_bytes
        .saturating_mul(MAX_FILES_PER_UPLOAD)
        .saturating_add(MULTIPART_OVERHEAD_BYTES);
    let api = Router::new()
        .route(HEALTH, get(health::health))
        .route(SETUP_STATUS, get(setup::status))
        .route(SETUP_ADMIN, post(setup::create_admin))
        .route(LOGIN, post(auth::login))
        .route(REFRESH, post(auth::refresh))
        .route(LOGOUT, post(auth::logout))
        .route(LOGIN_MFA, post(auth::login_mfa))
        .route(LOGIN_MFA_EMAIL, post(auth::login_mfa_email))
        .route(LOGIN_MFA_RECOVER, post(auth::login_mfa_recover))
        .route(LOGIN_PASSKEY_START, post(passkeys::start_login))
        .route(LOGIN_PASSKEY_FINISH, post(passkeys::finish_login))
        .route(MY_EMAIL, put(security::set_email))
        .route(MY_EMAIL_VERIFY, post(security::verify_email))
        .route(MY_MFA_SETUP, post(security::setup))
        .route(MY_MFA_ENABLE, post(security::enable))
        .route(MY_MFA_DISABLE, post(security::disable))
        .route(MY_MFA_DISABLE_EMAIL, post(security::disable_email))
        .route(MY_PASSKEYS, get(passkeys::list))
        .route(
            MY_PASSKEY_REGISTER_START,
            post(passkeys::start_registration),
        )
        .route(
            MY_PASSKEY_REGISTER_FINISH,
            post(passkeys::finish_registration),
        )
        .route(MY_PASSKEY, delete(passkeys::delete))
        .route(ME, get(auth::me))
        .route(MY_GRANTS, get(accounts::grants).post(accounts::grant))
        .route(
            MY_GRANT,
            put(accounts::set_my_level).delete(accounts::revoke_mine),
        )
        .route(
            ACCOUNT_GRANTS,
            get(accounts::account_grants).post(accounts::account_grant),
        )
        .route(
            ACCOUNT_GRANT,
            put(accounts::set_level).delete(accounts::revoke),
        )
        .route(MY_PASSWORD, put(users::change_own_password))
        .route(USERS, get(users::list).post(users::create))
        .route(USER_STATUS, put(users::set_status))
        .route(USER_PASSWORD, put(users::reset_password))
        .route(USER_ADMIN, put(users::set_admin))
        .route(
            BACKUPS_SETTINGS,
            get(backups::get_settings).put(backups::save_settings),
        )
        .route(BACKUPS, get(backups::list).post(backups::trigger))
        .route(BACKUP, delete(backups::delete))
        .route(BACKUP_DOWNLOAD, get(backups::download))
        .route(
            BANK_SYNC_SETTINGS,
            get(bank_sync::get_settings).put(bank_sync::save_settings),
        )
        .route(
            BANK_SYNC_CYCLES,
            get(bank_sync::list_cycles).post(bank_sync::trigger),
        )
        .route(
            ADMIN_MAIL_SETTINGS,
            get(system_mail::get_settings).put(system_mail::save_settings),
        )
        .route(ADMIN_MAIL_TEST, post(system_mail::test))
        .route(BANK_SYNC_CYCLE_ACTIVE, get(bank_sync::active_cycle))
        .route(BANK_SYNC_CYCLE, get(bank_sync::get_cycle))
        .route(EXCHANGE_RATE_SUGGESTION, get(exchange_rates::suggestion))
        .route(TAX_UNITS, get(tax_units::list).post(tax_units::create))
        .route(TAX_UNITS_ON, get(tax_units::on))
        .route(TAX_UNIT, delete(tax_units::delete))
        .route(ACCOUNTS, get(accounts::list))
        .route(SETTINGS, get(settings::get).put(settings::save))
        .route(
            MAIL_SENDERS,
            get(mail_senders::list).post(mail_senders::create),
        )
        .route(
            MAIL_SENDER,
            put(mail_senders::update).delete(mail_senders::delete),
        )
        .route(MAIL_SENDER_DEFAULT, put(mail_senders::set_default))
        .route(MAIL_SENDER_TEST, post(mail_senders::test))
        .route(
            MAIL_SENDER_MICROSOFT,
            delete(mail_senders::microsoft_disconnect),
        )
        .route(
            MAIL_SENDER_MICROSOFT_CONNECT,
            post(mail_senders::microsoft_connect),
        )
        .route(
            MAIL_SENDER_MICROSOFT_POLL,
            post(mail_senders::microsoft_poll),
        )
        .route(
            MAIL_TEMPLATES,
            get(mail_templates::list).post(mail_templates::create),
        )
        .route(MAIL_TEMPLATE_VARIABLES, get(mail_templates::variables))
        .route(MAIL_TEMPLATE_PREVIEW, post(mail_templates::preview))
        .route(
            MAIL_TEMPLATE,
            put(mail_templates::update).delete(mail_templates::delete),
        )
        .route(MAIL_TEMPLATE_DEFAULT, put(mail_templates::set_default))
        .route(CLIENTS, get(clients::list).post(clients::create))
        .route(CLIENT, put(clients::update).delete(clients::delete))
        .route(TAXES, get(taxes::list).post(taxes::create))
        .route(TAX, put(taxes::update).delete(taxes::delete))
        .route(
            WITHHOLDINGS,
            get(withholdings::list).post(withholdings::create),
        )
        .route(
            WITHHOLDING,
            put(withholdings::update).delete(withholdings::delete),
        )
        .route(
            RECURRING_INVOICES,
            get(recurring::list).post(recurring::create),
        )
        .route(
            RECURRING_INVOICE,
            get(recurring::get)
                .put(recurring::update)
                .delete(recurring::delete),
        )
        .route(RECURRING_INVOICE_ACTIVE, put(recurring::set_active))
        .route(RECURRING_INVOICE_AUTO_SEND, put(recurring::set_auto_send))
        .route(RECURRING_INVOICE_RUNS, get(recurring::runs))
        .route(RECURRING_INVOICE_GENERATE, post(recurring::generate))
        .route(INVOICES, get(invoices::list).post(invoices::create))
        .route(INVOICES_PAGE, get(invoices::page))
        .route(INVOICES_SUMMARY, get(invoices::summary))
        .route(INVOICE_NEXT_NUMBER, get(invoices::next_number))
        .route(INVOICE_LAST_RATE, get(invoices::last_rate))
        .route(INVOICE_PDF, get(invoices::pdf))
        .route(INVOICE_STATUS, put(invoices::set_status))
        .route(INVOICE_EMAIL, post(invoices::send_email))
        .route(INVOICES_EXPORT, post(exports::request))
        .route(EXPORTS, get(exports::list))
        .route(EXPORT, get(exports::get).delete(exports::delete))
        .route(EXPORT_DOWNLOAD, get(exports::download))
        .route(
            INVOICE,
            get(invoices::get)
                .put(invoices::update)
                .delete(invoices::delete),
        )
        .route(
            ATTACHMENT,
            get(attachments::download).delete(attachments::delete),
        )
        .route(
            ATTACHMENT_SEND_BY_EMAIL,
            put(attachments::set_send_by_email),
        )
        .route(
            BANK_ACCOUNTS,
            get(banks::list_accounts).post(banks::create_account),
        )
        .route(
            BANK_ACCOUNT,
            get(banks::get_account)
                .put(banks::update_account)
                .delete(banks::delete_account),
        )
        .route(
            BANK_ACCOUNT_SYNC,
            get(bank_sync::get_config).put(bank_sync::save_config),
        )
        .route(BANK_ACCOUNT_SYNC_PROVIDERS, get(bank_sync::providers))
        .route(BANK_ACCOUNT_SYNC_ENABLE, post(bank_sync::enable))
        .route(BANK_ACCOUNT_SYNC_DISABLE, post(bank_sync::disable))
        .route(BANK_ACCOUNT_SYNC_RUNS, get(bank_sync::list_runs))
        .route(BANK_SYNC_CONFIGS, get(bank_sync::list_configs))
        .route(STATEMENT, get(banks::get_statement))
        .route(
            INVOICE_BANK_LINKS,
            get(banks::list_links).post(banks::link_movement),
        )
        .route(INVOICE_BANK_LINK, delete(banks::unlink_movement))
        .route(POCKETS, get(pockets::list).post(pockets::create))
        .route(
            POCKET,
            get(pockets::get)
                .put(pockets::update)
                .delete(pockets::delete),
        )
        .route(
            POCKET_MOVEMENTS,
            get(pockets::list_movements).post(pockets::create_movement),
        )
        .route(
            POCKET_MOVEMENT,
            put(pockets::update_movement).delete(pockets::delete_movement),
        )
        .route(
            POCKET_ATTACHMENT,
            get(pockets::download_attachment).delete(pockets::delete_attachment),
        )
        .route(MOVEMENTS_EXPORT, post(exports::request_movements))
        .route(BANK_MOVEMENTS, get(banks::list_movements))
        .merge(
            Router::new()
                .route(
                    BANK_ACCOUNT_STATEMENTS,
                    get(banks::list_statements).post(banks::import_statement),
                )
                .layer(DefaultBodyLimit::disable())
                .layer(RequestBodyLimitLayer::new(
                    state
                        .max_upload_bytes
                        .saturating_add(MULTIPART_OVERHEAD_BYTES),
                )),
        )
        .merge(
            Router::new()
                .route(
                    ATTACHMENTS,
                    get(attachments::list).post(attachments::upload),
                )
                .route(
                    POCKET_ATTACHMENTS,
                    get(pockets::list_attachments).post(pockets::upload_attachments),
                )
                .layer(DefaultBodyLimit::disable())
                .layer(RequestBodyLimitLayer::new(upload_limit)),
        );
    let app = Router::new()
        .nest(API_PREFIX, api)
        .fallback(route_not_found);
    bounded(app, bounds)
        .layer(DefaultBodyLimit::max(JSON_BODY_LIMIT_BYTES))
        .layer(from_fn_with_state(state.clone(), localize_errors))
        .layer(TraceLayer::new_for_http())
        .layer(cors(cors_origins))
        .with_state(state)
}
