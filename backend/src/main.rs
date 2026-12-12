use std::error::Error;
use std::process::ExitCode;
use std::sync::Arc;

use facturas_backend::application::Services;
use facturas_backend::application::maintenance::MaintenanceService;
use facturas_backend::application::ports::{MicrosoftOAuth, PasskeyEngine};
use facturas_backend::application::system_mail::SeedOutcome;
use facturas_backend::domain::exchange_rate::CurrencyPair;
use facturas_backend::domain::smtp::AccountSmtpInput;
use facturas_backend::domain::system_mail::split_from;
use facturas_backend::infrastructure::backup::files::LocalBackupFiles;
use facturas_backend::infrastructure::backup::pg_dump::PgDumpArchiver;
use facturas_backend::infrastructure::backup::queue::{
    BackupNotifyQueue, POLL_INTERVAL as BACKUP_POLL_INTERVAL, spawn_backup_worker,
};
use facturas_backend::infrastructure::bank_sync::BankSyncRuntime;
use facturas_backend::infrastructure::binance::{
    DEFAULT_TIMEOUT_SECONDS as DEFAULT_BINANCE_TIMEOUT_SECONDS, HttpBinanceClient,
};
use facturas_backend::infrastructure::config::Config;
use facturas_backend::infrastructure::exchange_rates::job::spawn_rate_refresh_worker;
use facturas_backend::infrastructure::exchange_rates::{
    BcvRateProvider, BinanceP2pRateProvider, FrankfurterRateProvider, SystemClock,
};
use facturas_backend::infrastructure::export::files::LocalExportArchiver;
use facturas_backend::infrastructure::export::queue::{
    DEFAULT_POLL_INTERVAL, NotifyQueue, spawn_worker,
};
use facturas_backend::infrastructure::http::router::router_with_bounds;
use facturas_backend::infrastructure::http::state::AppState;
use facturas_backend::infrastructure::http::timeout::RequestBounds;
use facturas_backend::infrastructure::i18n::Catalog;
use facturas_backend::infrastructure::mail::{SmtpConfig, TimedSmtpMailerFactory};
use facturas_backend::infrastructure::maintenance::{PgMaintenanceStore, spawn_purge_worker};
use facturas_backend::infrastructure::microsoft::{HttpMicrosoftOAuth, UnavailableMicrosoft};
use facturas_backend::infrastructure::postgres::{self, DEFAULT_MAX_CONNECTIONS};
use facturas_backend::infrastructure::recurring::worker::{
    POLL_INTERVAL as RECURRING_POLL_INTERVAL, spawn_recurring_worker,
};
use facturas_backend::infrastructure::security::passkeys::WebauthnEngine;
use facturas_backend::infrastructure::statements::pdftotext::PdftotextExtractor;
use facturas_backend::infrastructure::storage::local::LocalFileStorage;
use facturas_backend::infrastructure::wiring::{
    BackupAdapters, RateAdapters, SecurityOptions, postgres_services,
};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

const DEFAULT_LOG_FILTER: &str = "info";
const RATE_BOOTSTRAP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG_FILTER)),
        )
        .init();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "backend stopped");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    let config = Config::from_env()?;
    let catalog = Catalog::load(config.default_locale)?;
    // The migrations (migration 0049 builds indexes, and builds grow with the
    // tables) run on a connection of their own, without the statement timeout.
    postgres::migrate_database(&config.database_url).await?;
    let pool = postgres::connect_with_statement_timeout(
        &config.database_url,
        DEFAULT_MAX_CONNECTIONS,
        std::time::Duration::from_secs(config.db_statement_timeout_seconds),
    )
    .await?;
    let job_pool = pool.clone();
    let storage = Arc::new(LocalFileStorage::new(config.attachments_dir.clone()).await?);
    let archiver =
        Arc::new(LocalExportArchiver::new(config.exports_dir.clone(), storage.clone()).await?);
    let queue = Arc::new(NotifyQueue::default());
    let backup_files = Arc::new(LocalBackupFiles::new(config.backups_dir.clone()).await?);
    let backup_archiver = Arc::new(PgDumpArchiver::new(
        config.pg_dump_path.clone(),
        &config.database_url,
        config.attachments_dir.clone(),
    )?);
    let backup_queue = Arc::new(BackupNotifyQueue::default());
    let rate_timeout = std::time::Duration::from_secs(config.exchange_rate_timeout_seconds);
    let bcv_rates = Arc::new(BcvRateProvider::new(&config.bcv_rates_url, rate_timeout)?);
    let frankfurter_rates = Arc::new(FrankfurterRateProvider::new(
        &config.frankfurter_url,
        rate_timeout,
    )?);
    let binance_p2p_rates = Arc::new(BinanceP2pRateProvider::new(
        &config.binance_p2p_url,
        rate_timeout,
    )?);
    let binance = Arc::new(HttpBinanceClient::new(
        &config.binance_api_url,
        std::time::Duration::from_secs(DEFAULT_BINANCE_TIMEOUT_SECONDS),
    )?);
    if config.mfa_encryption_key.is_none() {
        tracing::warn!("MFA_ENCRYPTION_KEY is not set: two-step verification is disabled");
    }
    let microsoft: Arc<dyn MicrosoftOAuth> = match &config.ms_oauth_client_id {
        Some(client_id) => Arc::new(HttpMicrosoftOAuth::new(
            client_id,
            &config.ms_oauth_authority,
        )?),
        None => Arc::new(UnavailableMicrosoft),
    };
    let passkeys: Arc<dyn PasskeyEngine> = Arc::new(WebauthnEngine::new(
        &config.webauthn_rp_id,
        &config.webauthn_rp_origin,
    )?);
    let bank_sync = BankSyncRuntime::prepare(
        config.redis_url.as_deref(),
        config.bank_sync_payload_key,
        i64::try_from(config.bank_sync_run_timeout_minutes).unwrap_or(i64::MAX),
    )
    .await;
    let bank_sync_adapters = bank_sync.adapters.clone();
    let services = Arc::new(postgres_services(
        pool,
        storage,
        archiver.clone(),
        queue.clone(),
        BackupAdapters {
            files: backup_files,
            archiver: backup_archiver,
            queue: backup_queue.clone(),
            timeout: std::time::Duration::from_secs(config.backup_timeout_minutes * 60),
        },
        RateAdapters {
            bcv: bcv_rates,
            frankfurter: frankfurter_rates,
            binance_p2p: binance_p2p_rates,
        },
        Arc::new(PdftotextExtractor::new(config.pdftotext_path.clone())),
        &config.jwt_secret,
        config.jwt_ttl_minutes,
        config.session_max_days,
        SecurityOptions {
            allow_private_smtp_hosts: config.smtp_allow_private_hosts,
            microsoft,
            bank_sync: bank_sync_adapters,
            binance,
            passkeys,
            mailer_factory: Arc::new(TimedSmtpMailerFactory::new(std::time::Duration::from_secs(
                config.smtp_timeout_seconds,
            ))),
            ..SecurityOptions::new(None, config.mfa_encryption_key)
        },
    )?);
    if !config.ignored_admin_env.is_empty() {
        tracing::warn!(
            variables = %config.ignored_admin_env.join(", "),
            "ADMIN_* variables are no longer used and are ignored; create the first admin at /setup"
        );
    }
    load_system_mail(&services, config.smtp.as_ref()).await;
    announce_setup(&services).await;
    bootstrap_rates(&services, &config.rate_pairs).await;
    spawn_purge_worker(Arc::new(MaintenanceService::new(
        Arc::new(PgMaintenanceStore::new(job_pool.clone())),
        Arc::new(SystemClock),
    )));
    spawn_rate_refresh_worker(
        job_pool,
        services.clone(),
        config.rate_pairs.clone(),
        std::time::Duration::from_secs(config.rate_refresh_seconds),
    );
    spawn_worker(services.export_worker.clone(), queue, DEFAULT_POLL_INTERVAL);
    spawn_backup_worker(
        services.backup_worker.clone(),
        backup_queue,
        BACKUP_POLL_INTERVAL,
    );
    bank_sync.spawn(&services.bank_sync_engine);
    spawn_recurring_worker(
        services.recurring_generator.clone(),
        RECURRING_POLL_INTERVAL,
    );
    let state = AppState {
        services,
        catalog: Arc::new(catalog),
        max_upload_bytes: config.max_upload_bytes,
        refresh_cookie_secure: config.refresh_cookie_secure,
        trust_proxy_headers: config.trust_proxy_headers,
        exports: archiver,
    };
    let bounds = RequestBounds::production(
        std::time::Duration::from_secs(config.request_timeout_seconds),
        rate_timeout,
    );
    let app = router_with_bounds(state, &config.cors_allowed_origins, bounds);
    let listener = TcpListener::bind(&config.bind_address).await?;
    tracing::info!(address = %config.bind_address, "listening");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

/// Loads the rates right away when the history is empty so a suggestion is
/// available from the first request. It never aborts startup.
async fn bootstrap_rates(services: &Services, pairs: &[CurrencyPair]) {
    match services.exchange_rates.is_empty().await {
        Ok(true) => {
            match tokio::time::timeout(
                RATE_BOOTSTRAP_TIMEOUT,
                services.exchange_rates.refresh_all(pairs),
            )
            .await
            {
                Ok(summary) => tracing::info!(
                    ok = summary.ok,
                    failed = summary.failed,
                    "initial exchange rates loaded"
                ),
                Err(_) => tracing::warn!("initial exchange rate load timed out"),
            }
        }
        Ok(false) => tracing::info!("exchange rate history present, initial load skipped"),
        Err(failure) => tracing::warn!(code = %failure.code, "exchange rate history unreadable"),
    }
}

async fn shutdown_signal() {
    let interrupt = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        () = interrupt => {},
        () = terminate => {},
    }
}

/// While no admin exists, creates the one-time setup token and logs it.
async fn announce_setup(services: &Services) {
    match services.setup.issue_token().await {
        Ok(Some(token)) => tracing::warn!(
            "First-run setup: no administrator exists. Open /setup in the web app and use \
             this token to create it: {token}"
        ),
        Ok(None) => {}
        Err(failure) => {
            tracing::error!(code = %failure.code, "could not prepare the first-run setup")
        }
    }
}

/// Seeds the system mail settings from `SMTP_*` once (while none exist) and
/// loads the runtime mailer. It never aborts startup.
async fn load_system_mail(services: &Services, env: Option<&SmtpConfig>) {
    let input = env.map(|smtp| {
        let (from_name, from_email) = split_from(&smtp.from);
        AccountSmtpInput {
            host: smtp.host.clone(),
            port: i64::from(smtp.port),
            tls: smtp.tls.as_str().to_string(),
            username: smtp.username.clone().unwrap_or_default(),
            password: smtp.password.clone(),
            from_email,
            from_name,
            enabled: true,
        }
    });
    match services.system_mail.seed_and_load(input.as_ref()).await {
        Ok(SeedOutcome::Seeded) => tracing::info!(
            "system mail settings were seeded from the SMTP_* environment variables; \
             manage them in Administration"
        ),
        Ok(SeedOutcome::RowExists) => {
            tracing::warn!("SMTP_* env vars are ignored; configure system mail in Administration")
        }
        Ok(SeedOutcome::KeyMissing) => tracing::error!(
            "SMTP_* is set but MFA_ENCRYPTION_KEY is not: system mail was not seeded"
        ),
        Ok(SeedOutcome::NotConfigured) => {}
        Err(failure) => {
            tracing::error!(code = %failure.code, "system mail settings could not be loaded")
        }
    }
    if !services.system_mail.available() {
        tracing::warn!(
            "system mail is not configured: email verification and 2FA recovery are disabled"
        );
    }
}
