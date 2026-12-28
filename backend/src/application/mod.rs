pub mod access;
pub mod attachments;
pub mod auth;
pub mod backups;
pub mod bank_accounts;
pub mod bank_movements;
pub mod bank_sync;
pub mod bank_sync_engine;
pub mod blocking;
pub mod clients;
pub mod exchange_rates;
pub mod exports;
pub mod grants;
pub mod invoice_mail;
pub mod invoices;
pub mod mail_templates;
pub mod maintenance;
pub mod mfa;
pub mod notifications;
pub mod passkeys;
pub mod pocket_attachments;
pub mod pockets;
pub mod ports;
pub mod reconciliation;
pub mod recurring;
pub mod recurring_generator;
pub mod settings;
pub mod setup;
pub mod smtp;
pub mod smtp_microsoft;
pub mod statement_imports;
pub mod statements;
pub mod system_mail;
pub mod tax_units;
pub mod taxes;
pub mod users;
pub mod withholdings;

use std::sync::Arc;

use access::AccessService;
use attachments::AttachmentService;
use auth::AuthService;
use backups::{BackupService, BackupWorker};
use bank_accounts::BankAccountService;
use bank_movements::BankMovementService;
use bank_sync::{BankSyncAdminService, BankSyncService};
use bank_sync_engine::BankSyncEngine;
use clients::ClientService;
use exchange_rates::ExchangeRateService;
use exports::{ExportService, ExportWorker};
use grants::GrantService;
use invoice_mail::InvoiceMailService;
use invoices::InvoiceService;
use mail_templates::MailTemplateService;
use mfa::MfaService;
use passkeys::PasskeyService;
use pocket_attachments::PocketAttachmentService;
use pockets::PocketService;
use ports::{
    AttachmentRepository, BackupArchiver, BackupFiles, BackupQueue, BackupRepository,
    BankAccountRepository, BankSyncConfigRepository, BankSyncCycleRepository, BankSyncJobPublisher,
    BankSyncRunRepository, BankSyncSettingsRepository, BankSyncWake, BinanceAccountClient,
    ClientRepository, Clock, EmailCodeRepository, ExchangeRateRepository, ExportArchiver,
    ExportQueue, ExportRepository, FileStorage, GrantRepository, HostResolver, InvoiceRenderer,
    InvoiceRepository, MailSenderRepository, MailTemplateRepository, Mailer, MailerFactory,
    MicrosoftOAuth, PasskeyEngine, PasskeyRepository, PasswordHasher, PdfTextExtractor,
    PocketAttachmentRepository, PocketRepository, RateLimiter, RateProvider,
    ReconciliationRepository, RecurringInvoiceRepository, SecretSealer, SecurityRepository,
    SessionRepository, SettingsRepository, SmtpOAuthRepository, StatementRepository,
    SystemMailSettingsRepository, TaxRepository, TaxUnitRepository, TokenService, TotpEngine,
    UserRepository, WebauthnChallengeStore, WithholdingRepository,
};
use reconciliation::ReconciliationService;
use recurring::RecurringInvoiceService;
use recurring_generator::RecurringGenerator;
use settings::SettingsService;
use setup::SetupService;
use smtp::SmtpService;
use smtp_microsoft::MicrosoftSmtp;
use statement_imports::StatementImportService;
use statements::ParserRegistry;
use system_mail::{SystemMailService, SystemMailer};
use tax_units::TaxUnitService;
use taxes::TaxService;
use users::UserService;
use withholdings::WithholdingService;

#[derive(Clone)]
pub struct Ports {
    pub users: Arc<dyn UserRepository>,
    pub grants: Arc<dyn GrantRepository>,
    pub clients: Arc<dyn ClientRepository>,
    pub taxes: Arc<dyn TaxRepository>,
    pub withholdings: Arc<dyn WithholdingRepository>,
    pub invoices: Arc<dyn InvoiceRepository>,
    pub attachments: Arc<dyn AttachmentRepository>,
    pub settings: Arc<dyn SettingsRepository>,
    pub mail_senders: Arc<dyn MailSenderRepository>,
    pub mail_templates: Arc<dyn MailTemplateRepository>,
    pub smtp_oauth: Arc<dyn SmtpOAuthRepository>,
    pub microsoft: Arc<dyn MicrosoftOAuth>,
    pub secrets: Arc<dyn SecretSealer>,
    pub mailer_factory: Arc<dyn MailerFactory>,
    pub host_resolver: Arc<dyn HostResolver>,
    /// Lets account SMTP hosts resolve to private or loopback addresses.
    pub allow_private_smtp_hosts: bool,
    pub invoice_renderer: Arc<dyn InvoiceRenderer>,
    pub storage: Arc<dyn FileStorage>,
    pub exports: Arc<dyn ExportRepository>,
    pub archiver: Arc<dyn ExportArchiver>,
    pub queue: Arc<dyn ExportQueue>,
    pub backups: Arc<dyn BackupRepository>,
    pub backup_files: Arc<dyn BackupFiles>,
    pub backup_archiver: Arc<dyn BackupArchiver>,
    pub backup_queue: Arc<dyn BackupQueue>,
    pub exchange_rates: Arc<dyn ExchangeRateRepository>,
    pub tax_units: Arc<dyn TaxUnitRepository>,
    pub bank_accounts: Arc<dyn BankAccountRepository>,
    pub statements: Arc<dyn StatementRepository>,
    pub reconciliation: Arc<dyn ReconciliationRepository>,
    pub pockets: Arc<dyn PocketRepository>,
    pub pocket_attachments: Arc<dyn PocketAttachmentRepository>,
    pub recurring: Arc<dyn RecurringInvoiceRepository>,
    pub pdf_text: Arc<dyn PdfTextExtractor>,
    pub bank_sync_settings: Arc<dyn BankSyncSettingsRepository>,
    pub bank_sync_cycles: Arc<dyn BankSyncCycleRepository>,
    pub bank_sync_configs: Arc<dyn BankSyncConfigRepository>,
    pub bank_sync_runs: Arc<dyn BankSyncRunRepository>,
    pub bank_sync_publisher: Arc<dyn BankSyncJobPublisher>,
    pub bank_sync_wake: Arc<dyn BankSyncWake>,
    /// Minutes a sync run may wait for its result.
    pub bank_sync_run_timeout_minutes: i64,
    pub binance: Arc<dyn BinanceAccountClient>,
    pub bcv_rates: Arc<dyn RateProvider>,
    pub frankfurter_rates: Arc<dyn RateProvider>,
    pub binance_p2p_rates: Arc<dyn RateProvider>,
    pub clock: Arc<dyn Clock>,
    pub hasher: Arc<dyn PasswordHasher>,
    pub tokens: Arc<dyn TokenService>,
    pub sessions: Arc<dyn SessionRepository>,
    pub security: Arc<dyn SecurityRepository>,
    pub email_codes: Arc<dyn EmailCodeRepository>,
    pub passkeys: Arc<dyn PasskeyRepository>,
    pub webauthn_challenges: Arc<dyn WebauthnChallengeStore>,
    pub passkey_engine: Arc<dyn PasskeyEngine>,
    pub mailer: Arc<dyn Mailer>,
    /// The server's mail settings and the runtime mailer built from them
    /// (`mailer` is that mailer unless a test replaces it).
    pub system_mail: Arc<dyn SystemMailSettingsRepository>,
    pub system_mailer: Arc<SystemMailer>,
    pub totp: Arc<dyn TotpEngine>,
    pub rate_limiter: Arc<dyn RateLimiter>,
    pub session_lifetime: chrono::Duration,
}

pub struct Services {
    pub auth: Arc<AuthService>,
    pub mfa: Arc<MfaService>,
    pub passkeys: Arc<PasskeyService>,
    pub users: UserService,
    pub setup: SetupService,
    pub access: Arc<AccessService>,
    pub grants: GrantService,
    pub clients: ClientService,
    pub taxes: TaxService,
    pub withholdings: WithholdingService,
    pub invoices: Arc<InvoiceService>,
    pub invoice_mail: Arc<InvoiceMailService>,
    pub attachments: AttachmentService,
    pub settings: SettingsService,
    pub smtp: Arc<SmtpService>,
    pub mail_templates: MailTemplateService,
    pub microsoft_smtp: Arc<MicrosoftSmtp>,
    pub exports: ExportService,
    pub export_worker: Arc<ExportWorker>,
    pub backups: BackupService,
    pub backup_worker: Arc<BackupWorker>,
    pub exchange_rates: Arc<ExchangeRateService>,
    pub tax_units: TaxUnitService,
    pub bank_accounts: BankAccountService,
    pub statement_imports: Arc<StatementImportService>,
    pub bank_sync_admin: BankSyncAdminService,
    pub bank_sync: BankSyncService,
    pub bank_sync_engine: Arc<BankSyncEngine>,
    pub bank_movements: BankMovementService,
    pub reconciliation: ReconciliationService,
    pub pockets: PocketService,
    pub pocket_attachments: PocketAttachmentService,
    pub recurring: RecurringInvoiceService,
    pub system_mail: SystemMailService,
    pub recurring_generator: Arc<RecurringGenerator>,
}

impl Services {
    pub fn new(ports: Ports) -> Self {
        let access = Arc::new(AccessService::new(ports.grants.clone()));
        let mfa = Arc::new(MfaService::new(
            ports.users.clone(),
            ports.security.clone(),
            ports.email_codes.clone(),
            ports.mailer.clone(),
            ports.totp.clone(),
            ports.tokens.clone(),
            ports.hasher.clone(),
            ports.settings.clone(),
            ports.sessions.clone(),
            ports.rate_limiter.clone(),
        ));
        let auth = Arc::new(AuthService::new(
            ports.users.clone(),
            ports.hasher.clone(),
            ports.tokens.clone(),
            ports.sessions.clone(),
            ports.rate_limiter.clone(),
            mfa.clone(),
            ports.session_lifetime,
        ));
        let passkeys = Arc::new(PasskeyService::new(
            ports.users.clone(),
            ports.passkeys.clone(),
            ports.webauthn_challenges.clone(),
            ports.passkey_engine.clone(),
            ports.hasher.clone(),
            ports.rate_limiter.clone(),
            ports.clock.clone(),
            auth.clone(),
        ));
        let invoices = Arc::new(InvoiceService::new(
            access.clone(),
            ports.invoices.clone(),
            ports.clients.clone(),
            ports.taxes.clone(),
            ports.withholdings.clone(),
            ports.settings.clone(),
            ports.storage.clone(),
            ports.invoice_renderer.clone(),
            TaxUnitService::new(ports.tax_units.clone()),
        ));
        let microsoft_smtp = Arc::new(MicrosoftSmtp::new(
            access.clone(),
            ports.smtp_oauth.clone(),
            ports.mail_senders.clone(),
            ports.microsoft.clone(),
            ports.secrets.clone(),
            ports.rate_limiter.clone(),
            ports.clock.clone(),
        ));
        let smtp = Arc::new(SmtpService::new(
            access.clone(),
            ports.mail_senders.clone(),
            ports.secrets.clone(),
            ports.mailer_factory.clone(),
            ports.mailer.clone(),
            ports.host_resolver.clone(),
            ports.allow_private_smtp_hosts,
            ports.rate_limiter.clone(),
            microsoft_smtp.clone(),
        ));
        let invoice_mail = Arc::new(InvoiceMailService::new(
            access.clone(),
            invoices.clone(),
            ports.invoices.clone(),
            smtp.clone(),
            ports.mail_templates.clone(),
            ports.invoice_renderer.clone(),
            ports.attachments.clone(),
            ports.storage.clone(),
            ports.clock.clone(),
        ));
        let exchange_rates = Arc::new(ExchangeRateService::new(
            ports.bcv_rates.clone(),
            ports.frankfurter_rates.clone(),
            ports.binance_p2p_rates.clone(),
            ports.exchange_rates.clone(),
            ports.clock.clone(),
        ));
        let recurring_generator = Arc::new(RecurringGenerator::new(
            access.clone(),
            ports.recurring.clone(),
            invoices.clone(),
            invoice_mail.clone(),
            exchange_rates.clone(),
            ports.clock.clone(),
        ));
        let statement_imports = Arc::new(StatementImportService::new(
            access.clone(),
            ports.bank_accounts.clone(),
            ports.statements.clone(),
            ports.storage.clone(),
            ports.pdf_text.clone(),
            ParserRegistry::standard(),
        ));
        let bank_sync_engine = Arc::new(
            BankSyncEngine::new(
                ports.bank_sync_settings.clone(),
                ports.bank_sync_cycles.clone(),
                ports.bank_sync_configs.clone(),
                ports.bank_sync_runs.clone(),
                ports.bank_sync_publisher.clone(),
                ports.secrets.clone(),
                statement_imports.clone(),
            )
            .with_binance(ports.binance.clone())
            .with_run_timeout(ports.bank_sync_run_timeout_minutes),
        );
        let bank_sync_admin = BankSyncAdminService::new(
            ports.bank_sync_settings.clone(),
            ports.bank_sync_cycles.clone(),
            ports.bank_sync_runs.clone(),
            ports.bank_sync_publisher.clone(),
            ports.bank_sync_wake.clone(),
        );
        let bank_sync = BankSyncService::new(
            access.clone(),
            ports.bank_accounts.clone(),
            ports.bank_sync_settings.clone(),
            ports.bank_sync_configs.clone(),
            ports.bank_sync_runs.clone(),
            ports.secrets.clone(),
            ports.bank_sync_publisher.clone(),
            ports.clock.clone(),
        )
        .with_binance(ports.binance.clone());
        Self {
            statement_imports,
            bank_sync_engine,
            bank_sync_admin,
            bank_sync,
            mail_templates: MailTemplateService::new(
                access.clone(),
                ports.mail_templates.clone(),
                invoices.clone(),
                smtp.clone(),
                ports.settings.clone(),
            ),
            invoice_mail,
            recurring_generator,
            invoices,
            smtp,
            microsoft_smtp,
            auth,
            mfa,
            passkeys,
            users: UserService::new(
                ports.users.clone(),
                ports.hasher.clone(),
                ports.sessions.clone(),
                ports.settings.clone(),
                ports.mailer.clone(),
                ports.rate_limiter.clone(),
            ),
            setup: SetupService::new(
                ports.users.clone(),
                ports.hasher.clone(),
                ports.rate_limiter.clone(),
            ),
            grants: GrantService::new(ports.users.clone(), ports.grants.clone(), access.clone()),
            clients: ClientService::new(access.clone(), ports.clients.clone()),
            taxes: TaxService::new(access.clone(), ports.taxes.clone()),
            withholdings: WithholdingService::new(
                access.clone(),
                ports.withholdings.clone(),
                ports.taxes.clone(),
            ),
            attachments: AttachmentService::new(
                access.clone(),
                ports.invoices.clone(),
                ports.attachments.clone(),
                ports.storage.clone(),
            ),
            settings: SettingsService::new(access.clone(), ports.settings.clone()),
            exports: ExportService::new(
                access.clone(),
                ports.invoices.clone(),
                ports.exports.clone(),
                ports.settings.clone(),
                ports.statements.clone(),
                ports.archiver.clone(),
                ports.queue.clone(),
            ),
            export_worker: Arc::new(ExportWorker::new(
                ports.exports.clone(),
                ports.invoices.clone(),
                ports.clients.clone(),
                ports.settings.clone(),
                ports.attachments.clone(),
                ports.bank_accounts.clone(),
                ports.statements.clone(),
                ports.archiver.clone(),
            )),
            backups: BackupService::new(
                ports.backups.clone(),
                ports.backup_files.clone(),
                ports.backup_queue.clone(),
            ),
            backup_worker: Arc::new(BackupWorker::new(
                ports.backups.clone(),
                ports.backup_archiver.clone(),
                ports.backup_files.clone(),
            )),
            exchange_rates,
            tax_units: TaxUnitService::new(ports.tax_units.clone()),
            bank_accounts: BankAccountService::new(access.clone(), ports.bank_accounts.clone()),
            bank_movements: BankMovementService::new(access.clone(), ports.statements.clone()),
            reconciliation: ReconciliationService::new(
                access.clone(),
                ports.invoices.clone(),
                ports.reconciliation.clone(),
            ),
            pockets: PocketService::new(
                access.clone(),
                ports.pockets.clone(),
                ports.storage.clone(),
            ),
            pocket_attachments: PocketAttachmentService::new(
                access.clone(),
                ports.pocket_attachments.clone(),
                ports.storage.clone(),
            ),
            system_mail: SystemMailService::new(
                ports.system_mail.clone(),
                ports.system_mailer.clone(),
                ports.secrets.clone(),
                ports.mailer_factory.clone(),
                ports.host_resolver.clone(),
                ports.allow_private_smtp_hosts,
                ports.rate_limiter.clone(),
            ),
            recurring: RecurringInvoiceService::new(
                access.clone(),
                ports.recurring.clone(),
                ports.clients.clone(),
                ports.mail_senders.clone(),
                ports.mail_templates.clone(),
                ports.taxes.clone(),
                ports.withholdings.clone(),
                ports.clock.clone(),
            ),
            access,
        }
    }
}
