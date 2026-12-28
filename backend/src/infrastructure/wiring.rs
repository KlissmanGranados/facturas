use std::sync::Arc;

use sqlx::PgPool;

use crate::application::backups::BackupWorker;
use crate::application::ports::{
    BackupArchiver, BackupFiles, BackupQueue, BankSyncJobPublisher, BankSyncWake,
    BinanceAccountClient, ExportArchiver, ExportQueue, FileStorage, HostResolver, Mailer,
    MailerFactory, MicrosoftOAuth, PasskeyEngine, PdfTextExtractor, RateProvider,
};
use crate::application::system_mail::SystemMailer;
use crate::application::{Ports, Services};

use super::bank_sync::redis_queue::UnavailableBankSyncPublisher;
use super::bank_sync::worker::BankSyncNotify;
use super::binance::UnavailableBinanceClient;
use super::exchange_rates::SystemClock;
use super::mail::{SmtpMailerFactory, SystemHostResolver};
use super::microsoft::UnavailableMicrosoft;
use super::pdf::PdfInvoiceRenderer;
use super::postgres::PostgresRepositories;
use super::security::argon::Argon2Hasher;
use super::security::cipher::SecretCipher;
use super::security::jwt::JwtTokenService;
use super::security::passkeys::WebauthnEngine;
use super::security::rate_limit::InMemoryRateLimiter;
use super::security::totp::{Aes256GcmTotp, KEY_BYTES};

/// The adapters behind the bank-sync queue. The default is the unavailable
/// publisher: the automation then refuses to start or configure.
#[derive(Clone)]
pub struct BankSyncAdapters {
    pub publisher: Arc<dyn BankSyncJobPublisher>,
    pub wake: Arc<dyn BankSyncWake>,
    /// Minutes a run may wait for its result before the watchdog fails it.
    pub run_timeout_minutes: i64,
}

impl Default for BankSyncAdapters {
    fn default() -> Self {
        Self {
            publisher: Arc::new(UnavailableBankSyncPublisher),
            wake: Arc::new(BankSyncNotify::default()),
            run_timeout_minutes: crate::application::bank_sync_engine::DEFAULT_RUN_TIMEOUT_MINUTES,
        }
    }
}

pub struct SecurityOptions {
    /// Binance account client (bank-sync runs and key checks of Binance
    /// configurations); unavailable by default.
    pub binance: Arc<dyn BinanceAccountClient>,
    /// Bank-sync queue adapters.
    pub bank_sync: BankSyncAdapters,
    /// Replaces the server mailer (tests). `None`: the runtime mailer built
    /// from the system mail settings.
    pub mailer: Option<Arc<dyn Mailer>>,
    pub mfa_key: Option<[u8; KEY_BYTES]>,
    /// Builds the per-account mailers; the server one in production.
    pub mailer_factory: Arc<dyn MailerFactory>,
    /// Resolves account SMTP hosts to check where they point.
    pub host_resolver: Arc<dyn HostResolver>,
    /// `SMTP_ALLOW_PRIVATE_HOSTS`: account SMTP hosts may be internal.
    pub allow_private_smtp_hosts: bool,
    /// Microsoft OAuth for personal Outlook mailboxes; unavailable without
    /// `MS_OAUTH_CLIENT_ID`.
    pub microsoft: Arc<dyn MicrosoftOAuth>,
    /// WebAuthn relying party (`WEBAUTHN_RP_ID`, `WEBAUTHN_RP_ORIGIN`); the
    /// localhost development one by default.
    pub passkeys: Arc<dyn PasskeyEngine>,
}

impl SecurityOptions {
    pub fn new(mailer: Option<Arc<dyn Mailer>>, mfa_key: Option<[u8; KEY_BYTES]>) -> Self {
        Self {
            bank_sync: BankSyncAdapters::default(),
            binance: Arc::new(UnavailableBinanceClient),
            mailer,
            mfa_key,
            mailer_factory: Arc::new(SmtpMailerFactory),
            host_resolver: Arc::new(SystemHostResolver),
            allow_private_smtp_hosts: false,
            microsoft: Arc::new(UnavailableMicrosoft),
            passkeys: Arc::new(WebauthnEngine::development()),
        }
    }
}

/// The adapters behind the backup ports.
pub struct BackupAdapters {
    pub files: Arc<dyn BackupFiles>,
    pub archiver: Arc<dyn BackupArchiver>,
    pub queue: Arc<dyn BackupQueue>,
    /// Longest a backup may run before it is failed.
    pub timeout: std::time::Duration,
}

/// The adapters behind the exchange-rate sources.
pub struct RateAdapters {
    pub bcv: Arc<dyn RateProvider>,
    pub frankfurter: Arc<dyn RateProvider>,
    pub binance_p2p: Arc<dyn RateProvider>,
}

#[allow(clippy::too_many_arguments)]
pub fn postgres_services(
    pool: PgPool,
    storage: Arc<dyn FileStorage>,
    archiver: Arc<dyn ExportArchiver>,
    queue: Arc<dyn ExportQueue>,
    backups: BackupAdapters,
    rates: RateAdapters,
    pdf_text: Arc<dyn PdfTextExtractor>,
    jwt_secret: &str,
    jwt_ttl_minutes: i64,
    session_max_days: i64,
    security: SecurityOptions,
) -> Result<Services, jsonwebtoken::errors::Error> {
    let secrets = Arc::new(SecretCipher::new(security.mfa_key));
    let tokens = Arc::new(JwtTokenService::new(jwt_secret, jwt_ttl_minutes)?);
    let repositories = PostgresRepositories::new(pool);
    let backup_worker = (
        repositories.backups.clone(),
        backups.archiver.clone(),
        backups.files.clone(),
    );
    let backup_timeout = backups.timeout;
    let system_mailer = Arc::new(SystemMailer::new(
        repositories.system_mail.clone(),
        secrets.clone(),
        security.mailer_factory.clone(),
    ));
    let mailer: Arc<dyn Mailer> = match security.mailer {
        Some(mailer) => mailer,
        None => system_mailer.clone(),
    };
    let mut services = Services::new(Ports {
        users: repositories.users,
        grants: repositories.grants,
        clients: repositories.clients,
        taxes: repositories.taxes,
        withholdings: repositories.withholdings,
        invoices: repositories.invoices,
        attachments: repositories.attachments,
        settings: repositories.settings,
        mail_senders: repositories.mail_senders,
        mail_templates: repositories.mail_templates,
        smtp_oauth: repositories.smtp_oauth,
        microsoft: security.microsoft,
        secrets,
        mailer_factory: security.mailer_factory,
        host_resolver: security.host_resolver,
        allow_private_smtp_hosts: security.allow_private_smtp_hosts,
        invoice_renderer: Arc::new(PdfInvoiceRenderer),
        storage,
        exports: repositories.exports,
        archiver,
        queue,
        backups: repositories.backups,
        backup_files: backups.files,
        backup_archiver: backups.archiver,
        backup_queue: backups.queue,
        exchange_rates: repositories.exchange_rates,
        tax_units: repositories.tax_units,
        bank_accounts: repositories.bank_accounts,
        statements: repositories.statements,
        reconciliation: repositories.reconciliation,
        pockets: repositories.pockets.clone(),
        pocket_attachments: repositories.pockets,
        recurring: repositories.recurring,
        pdf_text,
        bank_sync_settings: repositories.bank_sync.clone(),
        bank_sync_cycles: repositories.bank_sync.clone(),
        bank_sync_configs: repositories.bank_sync.clone(),
        bank_sync_runs: repositories.bank_sync,
        bank_sync_publisher: security.bank_sync.publisher,
        bank_sync_wake: security.bank_sync.wake,
        bank_sync_run_timeout_minutes: security.bank_sync.run_timeout_minutes,
        binance: security.binance,
        bcv_rates: rates.bcv,
        frankfurter_rates: rates.frankfurter,
        binance_p2p_rates: rates.binance_p2p,
        clock: Arc::new(SystemClock),
        hasher: Arc::new(Argon2Hasher::new()),
        tokens,
        sessions: repositories.sessions,
        security: repositories.security,
        email_codes: repositories.email_codes,
        passkeys: repositories.passkeys,
        webauthn_challenges: repositories.webauthn_challenges,
        passkey_engine: security.passkeys,
        mailer,
        system_mail: repositories.system_mail,
        system_mailer,
        totp: Arc::new(Aes256GcmTotp::new(security.mfa_key)),
        rate_limiter: Arc::new(InMemoryRateLimiter::default()),
        session_lifetime: chrono::Duration::days(session_max_days),
    });
    let (repository, archiver, files) = backup_worker;
    services.backup_worker =
        Arc::new(BackupWorker::new(repository, archiver, files).with_timeout(backup_timeout));
    Ok(services)
}
