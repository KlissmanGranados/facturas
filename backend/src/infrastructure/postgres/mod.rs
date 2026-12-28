pub mod account_smtp;
pub mod attachments;
pub mod backups;
pub mod bank_accounts;
pub mod bank_sync;
pub mod clients;
pub mod email_codes;
pub mod errors;
pub mod exchange_rates;
pub mod exports;
pub mod grants;
pub mod invoices;
pub mod mail_templates;
pub mod passkeys;
pub mod pockets;
pub mod reconciliation;
pub mod recurring;
pub mod security;
pub mod sessions;
pub mod settings;
pub mod smtp_oauth;
pub mod statements;
pub mod system_mail;
pub mod tax_units;
pub mod taxes;
pub mod users;
pub mod withholdings;

use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use sqlx::migrate::{MigrateError, Migrator};
use sqlx::postgres::PgPoolOptions;

pub static MIGRATOR: Migrator = sqlx::migrate!("src/infrastructure/postgres/migrations");

pub const DEFAULT_MAX_CONNECTIONS: u32 = 10;

pub async fn connect(database_url: &str, max_connections: u32) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(max_connections)
        .connect(database_url)
        .await
}

/// The pool of the request path and the workers: every connection it opens
/// refuses to run one statement for longer than `statement_timeout`.
pub async fn connect_with_statement_timeout(
    database_url: &str,
    max_connections: u32,
    statement_timeout: Duration,
) -> Result<PgPool, sqlx::Error> {
    // A session setting of each connection of the pool, not of the database
    // or of the URL: whatever opens a connection another way (the migrations,
    // `pg_dump`, the rate cycle's lock session) does not carry it.
    let millis = statement_timeout.as_millis().max(1);
    let statement = format!("SET statement_timeout = {millis}");
    PgPoolOptions::new()
        .max_connections(max_connections)
        .after_connect(move |connection, _| {
            let statement = statement.clone();
            Box::pin(async move {
                sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
                    .execute(connection)
                    .await?;
                Ok(())
            })
        })
        .connect(database_url)
        .await
}

/// Applies the pending migrations on a connection of its own, which carries no
/// statement timeout.
pub async fn migrate_database(database_url: &str) -> Result<(), Box<dyn std::error::Error>> {
    let pool = connect(database_url, 1).await?;
    migrate(&pool).await?;
    Ok(())
}

pub async fn migrate(pool: &PgPool) -> Result<(), MigrateError> {
    MIGRATOR.run(pool).await
}

pub struct PostgresRepositories {
    pub users: Arc<users::PgUserRepository>,
    pub sessions: Arc<sessions::PgSessionRepository>,
    pub security: Arc<security::PgSecurityRepository>,
    pub email_codes: Arc<email_codes::PgEmailCodeRepository>,
    pub passkeys: Arc<passkeys::PgPasskeyRepository>,
    pub webauthn_challenges: Arc<passkeys::PgWebauthnChallengeStore>,
    pub grants: Arc<grants::PgGrantRepository>,
    pub clients: Arc<clients::PgClientRepository>,
    pub taxes: Arc<taxes::PgTaxRepository>,
    pub withholdings: Arc<withholdings::PgWithholdingRepository>,
    pub invoices: Arc<invoices::PgInvoiceRepository>,
    pub attachments: Arc<attachments::PgAttachmentRepository>,
    pub settings: Arc<settings::PgSettingsRepository>,
    pub mail_senders: Arc<account_smtp::PgMailSenderRepository>,
    pub mail_templates: Arc<mail_templates::PgMailTemplateRepository>,
    pub smtp_oauth: Arc<smtp_oauth::PgSmtpOAuthRepository>,
    pub exports: Arc<exports::PgExportRepository>,
    pub backups: Arc<backups::PgBackupRepository>,
    pub exchange_rates: Arc<exchange_rates::PgExchangeRateRepository>,
    pub tax_units: Arc<tax_units::PgTaxUnitRepository>,
    pub bank_accounts: Arc<bank_accounts::PgBankAccountRepository>,
    pub statements: Arc<statements::PgStatementRepository>,
    pub reconciliation: Arc<reconciliation::PgReconciliationRepository>,
    pub pockets: Arc<pockets::PgPocketRepository>,
    pub recurring: Arc<recurring::PgRecurringInvoiceRepository>,
    pub bank_sync: Arc<bank_sync::PgBankSyncRepository>,
    pub system_mail: Arc<system_mail::PgSystemMailRepository>,
}

impl PostgresRepositories {
    pub fn new(pool: PgPool) -> Self {
        Self {
            users: Arc::new(users::PgUserRepository::new(pool.clone())),
            sessions: Arc::new(sessions::PgSessionRepository::new(pool.clone())),
            security: Arc::new(security::PgSecurityRepository::new(pool.clone())),
            email_codes: Arc::new(email_codes::PgEmailCodeRepository::new(pool.clone())),
            passkeys: Arc::new(passkeys::PgPasskeyRepository::new(pool.clone())),
            webauthn_challenges: Arc::new(passkeys::PgWebauthnChallengeStore::new(pool.clone())),
            grants: Arc::new(grants::PgGrantRepository::new(pool.clone())),
            clients: Arc::new(clients::PgClientRepository::new(pool.clone())),
            taxes: Arc::new(taxes::PgTaxRepository::new(pool.clone())),
            withholdings: Arc::new(withholdings::PgWithholdingRepository::new(pool.clone())),
            invoices: Arc::new(invoices::PgInvoiceRepository::new(pool.clone())),
            attachments: Arc::new(attachments::PgAttachmentRepository::new(pool.clone())),
            settings: Arc::new(settings::PgSettingsRepository::new(pool.clone())),
            mail_senders: Arc::new(account_smtp::PgMailSenderRepository::new(pool.clone())),
            mail_templates: Arc::new(mail_templates::PgMailTemplateRepository::new(pool.clone())),
            smtp_oauth: Arc::new(smtp_oauth::PgSmtpOAuthRepository::new(pool.clone())),
            exports: Arc::new(exports::PgExportRepository::new(pool.clone())),
            backups: Arc::new(backups::PgBackupRepository::new(pool.clone())),
            exchange_rates: Arc::new(exchange_rates::PgExchangeRateRepository::new(pool.clone())),
            tax_units: Arc::new(tax_units::PgTaxUnitRepository::new(pool.clone())),
            bank_accounts: Arc::new(bank_accounts::PgBankAccountRepository::new(pool.clone())),
            pockets: Arc::new(pockets::PgPocketRepository::new(pool.clone())),
            reconciliation: Arc::new(reconciliation::PgReconciliationRepository::new(
                pool.clone(),
            )),
            recurring: Arc::new(recurring::PgRecurringInvoiceRepository::new(pool.clone())),
            bank_sync: Arc::new(bank_sync::PgBankSyncRepository::new(pool.clone())),
            system_mail: Arc::new(system_mail::PgSystemMailRepository::new(pool.clone())),
            statements: Arc::new(statements::PgStatementRepository::new(pool)),
        }
    }
}
