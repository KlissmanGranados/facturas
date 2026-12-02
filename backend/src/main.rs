use std::error::Error;
use std::process::ExitCode;
use std::sync::Arc;

use facturas_backend::application::Services;
use facturas_backend::application::ports::{Mailer, MicrosoftOAuth, PasskeyEngine};
use facturas_backend::domain::exchange_rate::CurrencyPair;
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
    BcvRateProvider, BinanceP2pRateProvider, FrankfurterRateProvider,
};
use facturas_backend::infrastructure::export::files::LocalExportArchiver;
use facturas_backend::infrastructure::export::queue::{
    DEFAULT_POLL_INTERVAL, NotifyQueue, spawn_worker,
};
use facturas_backend::infrastructure::http::router::router;
use facturas_backend::infrastructure::http::state::AppState;
use facturas_backend::infrastructure::i18n::Catalog;
use facturas_backend::infrastructure::mail::{SmtpMailer, UnavailableMailer};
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
    let pool = postgres::connect(&config.database_url, DEFAULT_MAX_CONNECTIONS).await?;
    postgres::migrate(&pool).await?;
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
    let mailer: Arc<dyn Mailer> = match &config.smtp {
        Some(smtp) => Arc::new(SmtpMailer::new(smtp)?),
        None => {
            tracing::warn!(
                "SMTP_HOST is not set: email verification and 2FA recovery are disabled"
            );
            Arc::new(UnavailableMailer)
        }
    };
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
            ..SecurityOptions::new(mailer, config.mfa_encryption_key)
        },
    )?);
    if let Some(admin) = &config.admin {
        match services.users.bootstrap_admin(admin).await {
            Ok(Some(user)) => tracing::info!(username = %user.username, "bootstrap admin created"),
            Ok(None) => tracing::info!("an admin already exists, bootstrap skipped"),
            Err(failure) => tracing::warn!(code = %failure.code, "bootstrap admin not created"),
        }
    }
    bootstrap_rates(&services, &config.rate_pairs).await;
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
    let app = router(state, &config.cors_allowed_origins);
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
