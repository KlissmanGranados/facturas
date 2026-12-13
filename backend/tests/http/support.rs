use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::header::{ACCEPT_LANGUAGE, AUTHORIZATION, CONTENT_TYPE};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use std::sync::Mutex;

use async_trait::async_trait;
use facturas_backend::application::Services;
use facturas_backend::application::ports::{
    ArchiveSummary, BackupArchiver, BankSyncJobPublisher, EmailMessage, HostResolver, Mailer,
    MailerFactory, MicrosoftOAuth, NewUserRecord, PasswordHasher, PdfTextExtractor, RateProvider,
    UserRepository,
};
use facturas_backend::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use facturas_backend::domain::exchange_rate::{RateError, RateQuote};
use facturas_backend::domain::settings::Language;
use facturas_backend::domain::smtp::AccountSmtp;
use facturas_backend::domain::user::{Role, User};
use facturas_backend::infrastructure::backup::files::LocalBackupFiles;
use facturas_backend::infrastructure::backup::queue::BackupNotifyQueue;
use facturas_backend::infrastructure::export::files::LocalExportArchiver;
use facturas_backend::infrastructure::export::queue::NotifyQueue;
use facturas_backend::infrastructure::http::router::{router, router_with_bounds};
use facturas_backend::infrastructure::http::state::AppState;
use facturas_backend::infrastructure::http::timeout::RequestBounds;
use facturas_backend::infrastructure::i18n::Catalog;
use facturas_backend::infrastructure::microsoft::UnavailableMicrosoft;
use facturas_backend::infrastructure::postgres::users::PgUserRepository;
use facturas_backend::infrastructure::postgres::{connect, migrate};
use facturas_backend::infrastructure::security::argon::Argon2Hasher;
use facturas_backend::infrastructure::storage::local::LocalFileStorage;
use facturas_backend::infrastructure::wiring::{
    BackupAdapters, BankSyncAdapters, RateAdapters, SecurityOptions, postgres_services,
};

pub const TEST_DATABASE_URL: &str = "TEST_DATABASE_URL";
pub const API: &str = "/api/v1";
pub const PASSWORD: &str = "correct-horse-battery";
pub const MAX_UPLOAD_BYTES: usize = 4096;
pub const BOUNDARY: &str = "facturas-test-boundary";
pub const JWT_SECRET: &str = "integration-test-secret-0123456789abcdef";
const JWT_TTL_MINUTES: i64 = 60;
const SESSION_MAX_DAYS: i64 = 30;
const POOL_SIZE: u32 = 4;
const BEARER: &str = "Bearer ";
const JSON_CONTENT_TYPE: &str = "application/json";
const MULTIPART_CONTENT_TYPE: &str = "multipart/form-data; boundary=";

/// Tests that run the export worker share one queue table; each holds this
/// lock so its worker never processes (and files) another test's jobs.
pub static EXPORT_QUEUE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Tests that touch backups share one table and one settings row; each holds
/// this lock for its whole run.
pub static BACKUPS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Tests that touch the shared exchange-rate history hold this lock for
/// their whole run and clear the pairs they use first.
pub static EXCHANGE_RATES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// What the test archiver writes, so downloads can be compared byte for byte.
pub const FAKE_ARCHIVE: &[u8] = b"fake backup archive bytes";

/// Stands in for `pg_dump`, which the test machines do not have.
pub struct FakeArchiver;

#[async_trait]
impl BackupArchiver for FakeArchiver {
    async fn create(&self, destination: &std::path::Path) -> DomainResult<ArchiveSummary> {
        tokio::fs::write(destination, FAKE_ARCHIVE)
            .await
            .map_err(facturas_backend::domain::error::Failure::internal)?;
        Ok(ArchiveSummary {
            size_bytes: FAKE_ARCHIVE.len() as i64,
            sha256: "ab".repeat(32),
        })
    }
}

pub const MFA_KEY: [u8; 32] = [42; 32];

pub struct FakeMailer {
    available: bool,
    sent: Mutex<Vec<EmailMessage>>,
    /// The reason, and whether the outcome of the failed send is unknown.
    failure: Mutex<Option<(String, bool)>>,
    /// While `false`, a send waits (the mail host does not answer).
    gate: tokio::sync::watch::Sender<bool>,
}

/// Resolves only the names it was told about; any other name is unresolvable.
#[derive(Default)]
pub struct FakeResolver {
    hosts: Mutex<std::collections::HashMap<String, Vec<std::net::IpAddr>>>,
}

impl FakeResolver {
    /// Changes what `host` resolves to (DNS can change between two calls).
    pub fn set(&self, host: &str, ips: &[&str]) {
        self.hosts.lock().unwrap().insert(
            host.to_string(),
            ips.iter().map(|ip| ip.parse().unwrap()).collect(),
        );
    }
}

#[async_trait]
impl HostResolver for FakeResolver {
    async fn resolve(&self, host: &str) -> Vec<std::net::IpAddr> {
        self.hosts
            .lock()
            .unwrap()
            .get(host)
            .cloned()
            .unwrap_or_default()
    }
}

/// Builds the per-account mailers: every one is the same `FakeMailer`, and
/// each build is recorded with the password it was given.
pub struct FakeFactory {
    pub mailer: Arc<FakeMailer>,
    pub built: Mutex<Vec<(AccountSmtp, Option<String>)>>,
}

impl MailerFactory for FakeFactory {
    fn build(&self, smtp: &AccountSmtp, password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
        self.built
            .lock()
            .unwrap()
            .push((smtp.clone(), password.map(str::to_string)));
        Ok(self.mailer.clone())
    }
}

impl FakeMailer {
    pub fn new(available: bool) -> Self {
        Self {
            available,
            sent: Mutex::new(Vec::new()),
            failure: Mutex::new(None),
            gate: tokio::sync::watch::channel(true).0,
        }
    }

    /// Makes every later send wait until `release`, like a mail host that
    /// accepts the connection and never answers.
    pub fn block(&self) {
        self.gate.send_replace(false);
    }

    /// Lets the sends that wait (and the later ones) go on.
    pub fn release(&self) {
        self.gate.send_replace(true);
    }

    /// Makes every later send fail the way an SMTP server refusal does.
    pub fn fail_with(&self, reason: &str) {
        *self.failure.lock().unwrap() = Some((reason.to_string(), false));
    }

    /// Makes every later send fail the way a connection lost after the body
    /// does: the message may have been accepted.
    pub fn fail_with_unknown_outcome(&self, reason: &str) {
        *self.failure.lock().unwrap() = Some((reason.to_string(), true));
    }

    /// Stops failing: later sends succeed again.
    pub fn recover(&self) {
        *self.failure.lock().unwrap() = None;
    }

    pub fn messages(&self) -> Vec<EmailMessage> {
        self.sent.lock().unwrap().clone()
    }

    pub fn count(&self) -> usize {
        self.sent.lock().unwrap().len()
    }

    pub fn last(&self) -> EmailMessage {
        self.messages().last().cloned().expect("an email was sent")
    }

    pub fn last_code(&self) -> String {
        digits_of(&self.last().body)
    }
}

pub fn digits_of(text: &str) -> String {
    let mut run = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            run.push(c);
        } else {
            if run.len() == 6 {
                return run;
            }
            run.clear();
        }
    }
    run
}

#[async_trait]
impl Mailer for FakeMailer {
    fn available(&self) -> bool {
        self.available
    }

    async fn send(&self, message: EmailMessage) -> DomainResult<()> {
        let mut gate = self.gate.subscribe();
        let _ = gate.wait_for(|open| *open).await;
        if let Some((reason, unknown)) = self.failure.lock().unwrap().clone() {
            let failure = Failure::new(ErrorCode::EmailSendFailed).with(ErrorParam::Reason, reason);
            return Err(if unknown {
                failure.with_unknown_outcome()
            } else {
                failure
            });
        }
        self.sent.lock().unwrap().push(message);
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub struct AppOptions {
    pub trust_proxy_headers: bool,
    pub mailer: bool,
    pub mfa_key: bool,
    /// `SMTP_ALLOW_PRIVATE_HOSTS`.
    pub allow_private_smtp_hosts: bool,
    /// A bank-sync queue that accepts jobs (the default is unavailable).
    pub bank_sync_queue: bool,
    /// Use the runtime system mailer (built from the system mail settings)
    /// instead of the `FakeMailer` standing in for it; the tests that use it
    /// hold `SYSTEM_MAIL`.
    pub system_mailer: bool,
}

/// A queue that accepts and drops every job.
pub struct AcceptingBankSyncQueue;

#[async_trait]
impl BankSyncJobPublisher for AcceptingBankSyncQueue {
    fn available(&self) -> bool {
        true
    }

    async fn publish(&self, _: Uuid, _: i32, _: &[u8]) -> DomainResult<()> {
        Ok(())
    }
}

/// Tests that touch the single system mail settings row hold this lock for
/// their whole run (and restore the row they found).
pub static SYSTEM_MAIL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Tests that touch bank-sync cycles share one table and one settings row;
/// each holds this lock for its whole run.
pub static BANK_SYNC: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

impl Default for AppOptions {
    fn default() -> Self {
        Self {
            trust_proxy_headers: false,
            mailer: true,
            mfa_key: true,
            allow_private_smtp_hosts: false,
            bank_sync_queue: false,
            system_mailer: false,
        }
    }
}

/// A rate source the tests steer: it answers with `outcome` and counts calls.
pub struct FakeRates {
    pub outcome: Mutex<Result<f64, RateError>>,
    pub calls: std::sync::atomic::AtomicUsize,
    /// Every (from, to) pair asked for, in order.
    pub pairs: Mutex<Vec<(String, String)>>,
    /// When set, `fetch` panics (a source that blows up on odd data).
    pub panics: std::sync::atomic::AtomicBool,
    /// When set, `fetch` announces itself and waits until released.
    gate: Mutex<Option<Arc<FetchGate>>>,
}

/// Lets a test hold a rate fetch open: `entered` fires when a fetch starts,
/// the fetch then waits for `release`.
#[derive(Default)]
pub struct FetchGate {
    pub entered: tokio::sync::Notify,
    pub release: tokio::sync::Notify,
}

impl FakeRates {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            outcome: Mutex::new(Err(RateError::SourceUnavailable)),
            calls: std::sync::atomic::AtomicUsize::new(0),
            pairs: Mutex::new(Vec::new()),
            panics: std::sync::atomic::AtomicBool::new(false),
            gate: Mutex::new(None),
        })
    }

    /// Makes the next fetches wait on the returned gate.
    pub fn hold_fetches(&self) -> Arc<FetchGate> {
        let gate = Arc::new(FetchGate::default());
        *self.gate.lock().unwrap() = Some(gate.clone());
        gate
    }

    pub fn answer(&self, outcome: Result<f64, RateError>) {
        *self.outcome.lock().unwrap() = outcome;
    }

    pub fn calls(&self) -> usize {
        self.calls.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[async_trait]
impl RateProvider for FakeRates {
    async fn fetch(&self, from: &str, to: &str) -> Result<RateQuote, RateError> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.pairs
            .lock()
            .unwrap()
            .push((from.to_string(), to.to_string()));
        if self.panics.load(std::sync::atomic::Ordering::SeqCst) {
            panic!("rate source blew up");
        }
        let gate = self.gate.lock().unwrap().clone();
        if let Some(gate) = gate {
            gate.entered.notify_one();
            gate.release.notified().await;
        }
        let rate = (*self.outcome.lock().unwrap())?;
        Ok(RateQuote {
            from: from.to_string(),
            to: to.to_string(),
            rate,
            source: "Fake source".to_string(),
            source_url: "https://rates.example/".to_string(),
            fetched_at: chrono::Utc::now(),
        })
    }
}

/// Stands in for `pdftotext`: a "PDF" is `FAKE_PDF_MAGIC` followed by its text.
pub struct FakePdf;

pub const FAKE_PDF_MAGIC: &[u8] = b"%PDF-FAKE\n";

#[async_trait]
impl PdfTextExtractor for FakePdf {
    async fn extract(&self, pdf: &[u8]) -> DomainResult<String> {
        let text = pdf.strip_prefix(FAKE_PDF_MAGIC).ok_or(
            facturas_backend::domain::error::Failure::new(
                facturas_backend::domain::error::ErrorCode::StatementUnreadable,
            ),
        )?;
        Ok(String::from_utf8_lossy(text).into_owned())
    }
}

pub struct TestApp {
    pub bcv: Arc<FakeRates>,
    pub frankfurter: Arc<FakeRates>,
    pub binance_p2p: Arc<FakeRates>,
    pub mailer: Arc<FakeMailer>,
    /// What the per-account mailers send (and the builds they were given).
    pub account_mailer: Arc<FakeMailer>,
    pub factory: Arc<FakeFactory>,
    /// What account SMTP hosts resolve to (unlisted names do not resolve).
    pub resolver: Arc<FakeResolver>,
    pub router: Router,
    pub state: AppState,
    pub pool: PgPool,
    /// No background worker runs in tests: they drive it with `run_once`.
    pub services: Arc<Services>,
    pub storage_dir: PathBuf,
    pub exports_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub prefix: String,
    /// Whether every request waits, before it returns, for the notification
    /// emails it queued (the default: tests then read them like a reply).
    pub settle_requests: std::sync::atomic::AtomicBool,
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub bytes: Vec<u8>,
}

impl Reply {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }

    pub fn json(&self) -> Value {
        if self.bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&self.bytes).expect("json body")
        }
    }

    pub fn code(&self) -> String {
        self.json()["error"]["code"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    pub fn message(&self) -> String {
        self.json()["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

pub async fn app() -> Option<TestApp> {
    app_with_proxy_trust(false).await
}

pub async fn app_with_proxy_trust(trust_proxy_headers: bool) -> Option<TestApp> {
    app_with(AppOptions {
        trust_proxy_headers,
        ..AppOptions::default()
    })
    .await
}

pub async fn app_with(options: AppOptions) -> Option<TestApp> {
    app_with_microsoft(options, Arc::new(UnavailableMicrosoft)).await
}

/// Like `app_with`, with the given Microsoft OAuth port.
pub async fn app_with_microsoft(
    options: AppOptions,
    microsoft: Arc<dyn MicrosoftOAuth>,
) -> Option<TestApp> {
    let Ok(url) = std::env::var(TEST_DATABASE_URL) else {
        eprintln!("skipping HTTP integration test: {TEST_DATABASE_URL} is not set");
        return None;
    };
    let pool = connect(&url, POOL_SIZE).await.expect("test database");
    Some(app_on_pool(pool, options, microsoft).await)
}

/// Like `app_with_microsoft`, on a database the caller prepared (migrations
/// are applied here, so it may be at an older schema version).
pub async fn app_on_pool(
    pool: PgPool,
    options: AppOptions,
    microsoft: Arc<dyn MicrosoftOAuth>,
) -> TestApp {
    app_on_pool_with_binance(
        pool,
        options,
        microsoft,
        Arc::new(facturas_backend::infrastructure::binance::UnavailableBinanceClient),
    )
    .await
}

/// Like `app_on_pool`, with the client Binance runs and key checks use.
pub async fn app_on_pool_with_binance(
    pool: PgPool,
    options: AppOptions,
    microsoft: Arc<dyn MicrosoftOAuth>,
    binance: Arc<dyn facturas_backend::application::ports::BinanceAccountClient>,
) -> TestApp {
    let trust_proxy_headers = options.trust_proxy_headers;
    let mailer = Arc::new(FakeMailer::new(options.mailer));
    let account_mailer = Arc::new(FakeMailer::new(true));
    let resolver = Arc::new(FakeResolver::default());
    let factory = Arc::new(FakeFactory {
        mailer: account_mailer.clone(),
        built: Mutex::new(Vec::new()),
    });
    migrate(&pool).await.expect("migrations");
    let storage_dir = std::env::temp_dir().join(format!("facturas-http-test-{}", Uuid::new_v4()));
    let exports_dir = storage_dir.with_extension("exports");
    let storage = Arc::new(
        LocalFileStorage::new(storage_dir.clone())
            .await
            .expect("storage"),
    );
    let archiver = Arc::new(
        LocalExportArchiver::new(exports_dir.clone(), storage.clone())
            .await
            .expect("exports dir"),
    );
    let backups_dir = storage_dir.with_extension("backups");
    let backup_files = Arc::new(
        LocalBackupFiles::new(backups_dir.clone())
            .await
            .expect("backups dir"),
    );
    let bcv = FakeRates::new();
    let frankfurter = FakeRates::new();
    let binance_p2p = FakeRates::new();
    let services = Arc::new(
        postgres_services(
            pool.clone(),
            storage,
            archiver.clone(),
            Arc::new(NotifyQueue::default()),
            BackupAdapters {
                files: backup_files,
                archiver: Arc::new(FakeArchiver),
                queue: Arc::new(BackupNotifyQueue::default()),
                timeout: std::time::Duration::from_secs(120 * 60),
            },
            RateAdapters {
                bcv: bcv.clone(),
                frankfurter: frankfurter.clone(),
                binance_p2p: binance_p2p.clone(),
            },
            Arc::new(FakePdf),
            JWT_SECRET,
            JWT_TTL_MINUTES,
            SESSION_MAX_DAYS,
            SecurityOptions {
                binance,
                mailer: (!options.system_mailer).then(|| mailer.clone() as Arc<dyn Mailer>),
                mfa_key: options.mfa_key.then_some(MFA_KEY),
                mailer_factory: factory.clone(),
                host_resolver: resolver.clone(),
                allow_private_smtp_hosts: options.allow_private_smtp_hosts,
                microsoft,
                passkeys: Arc::new(
                    facturas_backend::infrastructure::security::passkeys::WebauthnEngine::development(),
                ),
                bank_sync: if options.bank_sync_queue {
                    BankSyncAdapters {
                        publisher: Arc::new(AcceptingBankSyncQueue),
                        ..Default::default()
                    }
                } else {
                    Default::default()
                },
            },
        )
        .expect("services"),
    );
    if options.system_mailer {
        services
            .system_mail
            .seed_and_load(None)
            .await
            .expect("system mail");
    }
    let state = AppState {
        services: services.clone(),
        catalog: Arc::new(Catalog::load(Language::Es).expect("catalog")),
        max_upload_bytes: MAX_UPLOAD_BYTES,
        refresh_cookie_secure: true,
        trust_proxy_headers,
        exports: archiver,
    };
    let prefix = Uuid::new_v4().simple().to_string()[..10].to_string();
    TestApp {
        bcv,
        frankfurter,
        binance_p2p,
        mailer,
        account_mailer,
        factory,
        resolver,
        router: router(state.clone(), &["http://localhost:8081".to_string()]),
        state,
        pool,
        services,
        storage_dir,
        exports_dir,
        backups_dir,
        prefix,
        settle_requests: std::sync::atomic::AtomicBool::new(true),
    }
}

impl TestApp {
    pub fn username(&self, name: &str) -> String {
        format!("t{}-{name}", self.prefix)
    }

    pub async fn admin(&self) -> (User, String) {
        let username = self.username("admin");
        let user = PgUserRepository::new(self.pool.clone())
            .create(NewUserRecord {
                username: username.clone(),
                display_name: "Administrator".into(),
                password_hash: Argon2Hasher::new().hash(PASSWORD).unwrap(),
                role: Role::Admin,
            })
            .await
            .unwrap();
        let token = self.login(&username).await;
        (user, token)
    }

    /// A normal user that was also granted administration rights.
    pub async fn admin_granted_user(&self, name: &str) -> (User, String) {
        let username = self.username(name);
        let mut user = PgUserRepository::new(self.pool.clone())
            .create(NewUserRecord {
                username: username.clone(),
                display_name: name.into(),
                password_hash: Argon2Hasher::new().hash(PASSWORD).unwrap(),
                role: Role::User,
            })
            .await
            .unwrap();
        sqlx::query("UPDATE users SET admin_granted = true WHERE id = $1")
            .bind(user.id)
            .execute(&self.pool)
            .await
            .unwrap();
        user.admin_granted = true;
        let token = self.login(&username).await;
        (user, token)
    }

    pub async fn login(&self, username: &str) -> String {
        let reply = self
            .send(
                Method::POST,
                "/auth/login",
                None,
                None,
                Some(json!({ "username": username, "password": PASSWORD })),
            )
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()["token"].as_str().unwrap().to_string()
    }

    pub async fn user(&self, admin_token: &str, name: &str) -> (i64, String) {
        let username = self.username(name);
        let reply = self
            .send(
                Method::POST,
                "/users",
                Some(admin_token),
                None,
                Some(json!({ "username": username, "display_name": name, "password": PASSWORD, "role": "user" })),
            )
            .await;
        assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
        let id = reply.json()["id"].as_i64().unwrap();
        (id, self.login(&username).await)
    }

    pub async fn send(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        language: Option<&str>,
        body: Option<Value>,
    ) -> Reply {
        let mut builder = Request::builder()
            .method(method)
            .uri(format!("{API}{path}"));
        if let Some(token) = token {
            builder = builder.header(AUTHORIZATION, format!("{BEARER}{token}"));
        }
        if let Some(language) = language {
            builder = builder.header(ACCEPT_LANGUAGE, language);
        }
        let request = match body {
            Some(body) => builder
                .header(CONTENT_TYPE, JSON_CONTENT_TYPE)
                .body(Body::from(body.to_string()))
                .unwrap(),
            None => builder.body(Body::empty()).unwrap(),
        };
        self.dispatch(request).await
    }

    pub async fn send_with_headers(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Reply {
        let mut builder = Request::builder()
            .method(method)
            .uri(format!("{API}{path}"));
        if let Some(token) = token {
            builder = builder.header(AUTHORIZATION, format!("{BEARER}{token}"));
        }
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        if body.is_some() {
            builder = builder.header(CONTENT_TYPE, JSON_CONTENT_TYPE);
        }
        let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));
        self.dispatch(builder.body(body).unwrap()).await
    }

    pub async fn login_reply(&self, username: &str, password: &str) -> Reply {
        self.send(
            Method::POST,
            "/auth/login",
            None,
            None,
            Some(json!({ "username": username, "password": password })),
        )
        .await
    }

    pub async fn send_raw(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        content_type: &str,
        body: Vec<u8>,
    ) -> Reply {
        let mut builder = Request::builder()
            .method(method)
            .uri(format!("{API}{path}"))
            .header(CONTENT_TYPE, content_type);
        if let Some(token) = token {
            builder = builder.header(AUTHORIZATION, format!("{BEARER}{token}"));
        }
        self.dispatch(builder.body(Body::from(body)).unwrap()).await
    }

    pub async fn upload(&self, path: &str, token: &str, parts: &[(&str, &str, &[u8])]) -> Reply {
        self.send_raw(
            Method::POST,
            path,
            Some(token),
            &format!("{MULTIPART_CONTENT_TYPE}{BOUNDARY}"),
            multipart(parts),
        )
        .await
    }

    /// Waits until the notification emails queued so far were delivered or
    /// given up. They are sent from tasks of their own, after the reply.
    pub async fn settle(&self) {
        self.services.users.notifier().settled().await;
        self.services.mfa.notifier().settled().await;
    }

    pub async fn dispatch(&self, request: Request<Body>) -> Reply {
        let reply = self.dispatch_unsettled(request).await;
        if self
            .settle_requests
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            self.settle().await;
        }
        reply
    }

    pub async fn dispatch_unsettled(&self, request: Request<Body>) -> Reply {
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec();
        Reply {
            status,
            headers,
            bytes,
        }
    }

    /// The same app answering under other request bounds.
    pub fn with_bounds(mut self, bounds: RequestBounds) -> Self {
        self.router = router_with_bounds(
            self.state.clone(),
            &["http://localhost:8081".to_string()],
            bounds,
        );
        self
    }

    pub fn stored_files(&self) -> usize {
        std::fs::read_dir(&self.storage_dir)
            .map(|entries| entries.count())
            .unwrap_or(0)
    }

    pub async fn cleanup(self) {
        let _ = tokio::fs::remove_dir_all(&self.storage_dir).await;
        let _ = tokio::fs::remove_dir_all(&self.exports_dir).await;
        let _ = tokio::fs::remove_dir_all(&self.backups_dir).await;
    }
}

pub fn multipart(parts: &[(&str, &str, &[u8])]) -> Vec<u8> {
    let mut body = Vec::new();
    for (field, file_name, bytes) in parts {
        body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"{field}\"; filename=\"{file_name}\"\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(b"Content-Type: text/plain\r\n\r\n");
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    body
}

/// A database of its own, so a test can start with no users at all.
pub struct ScratchDatabase {
    admin: PgPool,
    name: String,
}

impl ScratchDatabase {
    pub async fn create() -> Option<(Self, PgPool)> {
        let url = std::env::var(TEST_DATABASE_URL).ok()?;
        let admin = connect(&url, 2).await.expect("test database");
        let name = format!("scratch_{}", Uuid::new_v4().simple());
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&admin)
            .await
            .expect("create database");
        let (base, _) = url.rsplit_once('/').expect("database url");
        let pool = connect(&format!("{base}/{name}"), POOL_SIZE)
            .await
            .expect("scratch database");
        Some((Self { admin, name }, pool))
    }

    /// The URL of this database.
    pub fn url(&self) -> String {
        let url = std::env::var(TEST_DATABASE_URL).expect("test database");
        let (base, _) = url.rsplit_once('/').expect("database url");
        format!("{base}/{}", self.name)
    }

    pub async fn drop(self, pool: PgPool) {
        pool.close().await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE {} WITH (FORCE)",
            self.name
        )))
        .execute(&self.admin)
        .await
        .expect("drop database");
    }
}
