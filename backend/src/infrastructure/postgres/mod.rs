pub mod attachments;
pub mod backups;
pub mod clients;
pub mod email_codes;
pub mod errors;
pub mod exports;
pub mod grants;
pub mod invoices;
pub mod security;
pub mod sessions;
pub mod settings;
pub mod taxes;
pub mod users;
pub mod withholdings;

use std::sync::Arc;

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

pub async fn migrate(pool: &PgPool) -> Result<(), MigrateError> {
    MIGRATOR.run(pool).await
}

pub struct PostgresRepositories {
    pub users: Arc<users::PgUserRepository>,
    pub sessions: Arc<sessions::PgSessionRepository>,
    pub security: Arc<security::PgSecurityRepository>,
    pub email_codes: Arc<email_codes::PgEmailCodeRepository>,
    pub grants: Arc<grants::PgGrantRepository>,
    pub clients: Arc<clients::PgClientRepository>,
    pub taxes: Arc<taxes::PgTaxRepository>,
    pub withholdings: Arc<withholdings::PgWithholdingRepository>,
    pub invoices: Arc<invoices::PgInvoiceRepository>,
    pub attachments: Arc<attachments::PgAttachmentRepository>,
    pub settings: Arc<settings::PgSettingsRepository>,
    pub exports: Arc<exports::PgExportRepository>,
    pub backups: Arc<backups::PgBackupRepository>,
}

impl PostgresRepositories {
    pub fn new(pool: PgPool) -> Self {
        Self {
            users: Arc::new(users::PgUserRepository::new(pool.clone())),
            sessions: Arc::new(sessions::PgSessionRepository::new(pool.clone())),
            security: Arc::new(security::PgSecurityRepository::new(pool.clone())),
            email_codes: Arc::new(email_codes::PgEmailCodeRepository::new(pool.clone())),
            grants: Arc::new(grants::PgGrantRepository::new(pool.clone())),
            clients: Arc::new(clients::PgClientRepository::new(pool.clone())),
            taxes: Arc::new(taxes::PgTaxRepository::new(pool.clone())),
            withholdings: Arc::new(withholdings::PgWithholdingRepository::new(pool.clone())),
            invoices: Arc::new(invoices::PgInvoiceRepository::new(pool.clone())),
            attachments: Arc::new(attachments::PgAttachmentRepository::new(pool.clone())),
            settings: Arc::new(settings::PgSettingsRepository::new(pool.clone())),
            exports: Arc::new(exports::PgExportRepository::new(pool.clone())),
            backups: Arc::new(backups::PgBackupRepository::new(pool)),
        }
    }
}
