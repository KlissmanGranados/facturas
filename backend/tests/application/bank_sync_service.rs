//! The bank-sync services and the dispatcher / result handler / watchdog,
//! against the in-memory repositories and a recording publisher.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Duration, TimeZone, Utc};
use facturas_backend::application::bank_sync::{
    AnswerInput, BankSyncAdminService, BankSyncService, ConfigInput,
};
use facturas_backend::application::bank_sync_engine::{BankSyncEngine, ResultDisposition};
use facturas_backend::application::ports::{
    BankAccountRepository, BankSyncConfigRepository, BankSyncJobPublisher, BankSyncWake,
    BinanceAccountClient, Clock, SecretSealer, StatementRepository,
};
use facturas_backend::application::statement_imports::StatementImportService;
use facturas_backend::application::statements::ParserRegistry;
use facturas_backend::domain::bank::{BankAccount, BankAccountDraft};
use facturas_backend::domain::bank_sync::{
    BankSyncConfig, NewBankSyncConfig, StoredBankSyncConfig,
};
use facturas_backend::domain::bank_sync::{
    BankSyncSettingsInput, DisableReason, RunStatus, SyncFailureCode,
};
use facturas_backend::domain::binance::{
    BinanceError, BinanceKey, BinanceMovement, BinanceMovementKind, BinanceRestrictions,
};
use facturas_backend::domain::error::{DomainResult, ErrorCode, Failure};
use facturas_backend::domain::statement::{
    BankMovement, ImportStatus, MovementCursor, MovementFilter, NewImport, NewMovement,
    StatementFormat, StatementImport,
};
use facturas_backend::infrastructure::security::cipher::SecretCipher;
use serde_json::{Value, json};
use uuid::Uuid;

use super::fakes::{FakeBankSync, NoBank};
use super::{World, code, shared_world};

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap()
}

struct FixedClock(DateTime<Utc>);

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
}

#[derive(Default)]
struct CountingWake(Mutex<usize>);

impl BankSyncWake for CountingWake {
    fn wake(&self) {
        *self.0.lock().unwrap() += 1;
    }
}

#[derive(Default)]
struct RecordingPublisher {
    jobs: Mutex<Vec<(Uuid, i32, Value)>>,
    fail: Mutex<bool>,
    unavailable: bool,
}

impl RecordingPublisher {
    fn jobs(&self) -> Vec<(Uuid, i32, Value)> {
        self.jobs.lock().unwrap().clone()
    }
}

#[async_trait]
impl BankSyncJobPublisher for RecordingPublisher {
    fn available(&self) -> bool {
        !self.unavailable
    }

    async fn publish(&self, run_id: Uuid, attempt: i32, job_json: &[u8]) -> DomainResult<()> {
        if *self.fail.lock().unwrap() {
            return Err(Failure::internal("redis is down"));
        }
        self.jobs.lock().unwrap().push((
            run_id,
            attempt,
            serde_json::from_slice(job_json).unwrap(),
        ));
        Ok(())
    }
}

struct Accounts(Vec<BankAccount>);

#[async_trait]
impl BankAccountRepository for Accounts {
    async fn list(&self, _: i64) -> DomainResult<Vec<BankAccount>> {
        Ok(self.0.clone())
    }
    async fn find_many(&self, _: i64, ids: &[i64]) -> DomainResult<Vec<BankAccount>> {
        Ok(self
            .0
            .iter()
            .filter(|account| ids.contains(&account.id))
            .cloned()
            .collect())
    }
    async fn find(&self, _: i64, id: i64) -> DomainResult<Option<BankAccount>> {
        Ok(self.0.iter().find(|account| account.id == id).cloned())
    }
    async fn create(&self, _: i64, _: &BankAccountDraft) -> DomainResult<BankAccount> {
        unimplemented!()
    }
    async fn update(
        &self,
        _: i64,
        _: i64,
        _: &BankAccountDraft,
    ) -> DomainResult<Option<BankAccount>> {
        unimplemented!()
    }
    async fn delete(&self, _: i64, _: i64) -> DomainResult<bool> {
        unimplemented!()
    }
}

/// Statement imports with the fingerprint dedupe of the Postgres one.
#[derive(Default)]
struct Statements {
    imports: Mutex<Vec<StatementImport>>,
    fingerprints: Mutex<HashSet<String>>,
    /// (booked_on, reference) of the newest inserted movement.
    latest: Mutex<Option<(chrono::NaiveDate, String)>>,
}

impl Statements {
    fn imports(&self) -> Vec<StatementImport> {
        self.imports.lock().unwrap().clone()
    }
}

fn import_row(id: i64, new: &NewImport, inserted: i32, duplicated: i32) -> StatementImport {
    StatementImport {
        id,
        bank_account_id: new.bank_account_id,
        format: new.format,
        file_name: new.file_name.clone(),
        file_sha256: new.file_sha256.clone(),
        status: new.status,
        period_from: new.period_from,
        period_to: new.period_to,
        opening_balance_cents: None,
        closing_balance_cents: None,
        rows_total: new.rows_total,
        rows_inserted: inserted,
        rows_duplicated: duplicated,
        error_code: new.error_code.clone(),
        error_line: new.error_line,
        uploaded_by: Some(new.uploaded_by),
        uploaded_at: t0(),
    }
}

#[async_trait]
impl StatementRepository for Statements {
    async fn completed_import_exists(&self, _: i64, _: i64, sha: &str) -> DomainResult<bool> {
        Ok(self
            .imports
            .lock()
            .unwrap()
            .iter()
            .any(|import| import.file_sha256 == sha && import.status == ImportStatus::Completed))
    }
    async fn existing_fingerprints(
        &self,
        _: i64,
        _: i64,
        fingerprints: &[String],
    ) -> DomainResult<HashSet<String>> {
        let known = self.fingerprints.lock().unwrap();
        Ok(fingerprints
            .iter()
            .filter(|fingerprint| known.contains(*fingerprint))
            .cloned()
            .collect())
    }
    async fn record_failed(&self, _: i64, new: &NewImport) -> DomainResult<StatementImport> {
        let mut imports = self.imports.lock().unwrap();
        let import = import_row(imports.len() as i64 + 1, new, 0, 0);
        imports.push(import.clone());
        Ok(import)
    }
    async fn record_completed(
        &self,
        _: i64,
        new: &NewImport,
        movements: &[NewMovement],
    ) -> DomainResult<StatementImport> {
        let mut known = self.fingerprints.lock().unwrap();
        let mut latest = self.latest.lock().unwrap();
        let mut inserted = 0;
        for movement in movements {
            if known.insert(movement.fingerprint.clone()) {
                inserted += 1;
                let row = &movement.row;
                if latest.as_ref().is_none_or(|(day, _)| row.booked_on >= *day) {
                    *latest = Some((row.booked_on, row.reference.clone()));
                }
            }
        }
        let mut imports = self.imports.lock().unwrap();
        let duplicated = movements.len() as i32 - inserted;
        let import = import_row(imports.len() as i64 + 1, new, inserted, duplicated);
        imports.push(import.clone());
        Ok(import)
    }
    async fn list_imports(&self, _: i64, account: i64) -> DomainResult<Vec<StatementImport>> {
        Ok(self
            .imports
            .lock()
            .unwrap()
            .iter()
            .filter(|import| import.bank_account_id == account)
            .cloned()
            .collect())
    }
    async fn find_import(&self, _: i64, _: i64) -> DomainResult<Option<StatementImport>> {
        Ok(None)
    }
    async fn list_movements(&self, _: i64, _: &MovementFilter) -> DomainResult<Vec<BankMovement>> {
        Ok(Vec::new())
    }
    async fn list_movements_after(
        &self,
        _: i64,
        _: &MovementFilter,
        _: Option<&MovementCursor>,
        _: i64,
    ) -> DomainResult<Vec<BankMovement>> {
        Ok(Vec::new())
    }
    async fn find_movement(&self, _: i64, _: i64) -> DomainResult<Option<BankMovement>> {
        Ok(None)
    }
    async fn latest_movement_reference(&self, _: i64, _: i64) -> DomainResult<Option<String>> {
        Ok(self
            .latest
            .lock()
            .unwrap()
            .as_ref()
            .map(|(_, reference)| reference.clone()))
    }
}

const ACCOUNT: i64 = 7;
const OTHER_BANK_ACCOUNT: i64 = 8;
const BDV_ACCOUNT: i64 = 9;
const USDT_ACCOUNT: i64 = 10;
const VES_BINANCE_ACCOUNT: i64 = 11;
const UNSUPPORTED_BANK_ACCOUNT: i64 = 12;
const SECOND_USDT_ACCOUNT: i64 = 13;

/// The config repository with one switch: the next `find_stored_config_by_id`
/// fails (a transient database error); every other call passes through.
struct FlakyConfigs {
    inner: Arc<dyn BankSyncConfigRepository>,
    fail_next_lookup: Mutex<bool>,
    /// What every `find_stored_config_by_id` does (a database that is down,
    /// a bug, a stuck query).
    lookups: Mutex<Lookups>,
}

#[derive(Clone, Copy, PartialEq)]
enum Lookups {
    Pass,
    Fail,
    Panic,
    Hang,
}

#[async_trait]
impl BankSyncConfigRepository for FlakyConfigs {
    async fn upsert_config(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        config: &NewBankSyncConfig,
        now: DateTime<Utc>,
    ) -> DomainResult<BankSyncConfig> {
        self.inner
            .upsert_config(owner_id, bank_account_id, config, now)
            .await
    }
    async fn find_config(&self, owner_id: i64, id: i64) -> DomainResult<Option<BankSyncConfig>> {
        self.inner.find_config(owner_id, id).await
    }
    async fn find_stored_config(
        &self,
        owner_id: i64,
        id: i64,
    ) -> DomainResult<Option<StoredBankSyncConfig>> {
        self.inner.find_stored_config(owner_id, id).await
    }
    async fn find_stored_config_by_id(
        &self,
        config_id: i64,
    ) -> DomainResult<Option<StoredBankSyncConfig>> {
        if std::mem::take(&mut *self.fail_next_lookup.lock().unwrap()) {
            return Err(Failure::internal("database hiccup"));
        }
        let mode = *self.lookups.lock().unwrap();
        match mode {
            Lookups::Pass => {}
            Lookups::Fail => return Err(Failure::internal("database is down")),
            Lookups::Panic => panic!("a bug while applying a result"),
            Lookups::Hang => std::future::pending::<()>().await,
        }
        self.inner.find_stored_config_by_id(config_id).await
    }
    async fn list_configs(&self, owner_id: i64) -> DomainResult<Vec<BankSyncConfig>> {
        self.inner.list_configs(owner_id).await
    }
    async fn list_enabled_configs(&self) -> DomainResult<Vec<BankSyncConfig>> {
        self.inner.list_enabled_configs().await
    }
    async fn set_config_enabled(
        &self,
        owner_id: i64,
        id: i64,
        enabled: bool,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<BankSyncConfig>> {
        self.inner
            .set_config_enabled(owner_id, id, enabled, now)
            .await
    }
    async fn disable_config(
        &self,
        config_id: i64,
        reason: DisableReason,
        now: DateTime<Utc>,
    ) -> DomainResult<bool> {
        self.inner.disable_config(config_id, reason, now).await
    }
    async fn reset_failures(&self, config_id: i64, now: DateTime<Utc>) -> DomainResult<bool> {
        self.inner.reset_failures(config_id, now).await
    }
}

/// A Binance client the tests script: what it answers and the windows asked.
struct ScriptedBinance {
    restrictions: Mutex<Result<BinanceRestrictions, BinanceError>>,
    movements: Mutex<Result<Vec<BinanceMovement>, BinanceError>>,
    windows: Mutex<Vec<(DateTime<Utc>, DateTime<Utc>)>>,
    keys: Mutex<Vec<BinanceKey>>,
    /// When set, `usdt_movements` reports it was entered and then waits to be
    /// released: a Binance API that does not answer.
    gate: Mutex<Option<Arc<Gate>>>,
    panic_on_read: Mutex<bool>,
}

/// A held call: `entered` receives one message per call that arrives, and
/// the call goes on once `release` is notified.
struct Gate {
    entered: tokio::sync::mpsc::UnboundedSender<()>,
    release: tokio::sync::Notify,
}

fn gate() -> (Arc<Gate>, tokio::sync::mpsc::UnboundedReceiver<()>) {
    let (entered, receiver) = tokio::sync::mpsc::unbounded_channel();
    let gate = Arc::new(Gate {
        entered,
        release: tokio::sync::Notify::new(),
    });
    (gate, receiver)
}

impl ScriptedBinance {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            restrictions: Mutex::new(Ok(BinanceRestrictions::default())),
            movements: Mutex::new(Ok(Vec::new())),
            windows: Mutex::new(Vec::new()),
            keys: Mutex::new(Vec::new()),
            gate: Mutex::new(None),
            panic_on_read: Mutex::new(false),
        })
    }
}

#[async_trait]
impl BinanceAccountClient for ScriptedBinance {
    async fn api_restrictions(
        &self,
        key: &BinanceKey,
    ) -> Result<BinanceRestrictions, BinanceError> {
        self.keys.lock().unwrap().push(key.clone());
        self.restrictions.lock().unwrap().clone()
    }
    async fn usdt_movements(
        &self,
        _: &BinanceKey,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Result<Vec<BinanceMovement>, BinanceError> {
        self.windows.lock().unwrap().push((from, to));
        if *self.panic_on_read.lock().unwrap() {
            panic!("a bug in the Binance client");
        }
        let held = self.gate.lock().unwrap().clone();
        if let Some(held) = held {
            let _ = held.entered.send(());
            held.release.notified().await;
        }
        self.movements.lock().unwrap().clone()
    }
}

struct Sync {
    w: World,
    fake: FakeBankSync,
    publisher: Arc<RecordingPublisher>,
    statements: Arc<Statements>,
    wake: Arc<CountingWake>,
    admin: BankSyncAdminService,
    client: BankSyncService,
    engine: Arc<BankSyncEngine>,
    binance: Arc<ScriptedBinance>,
    flaky: Arc<FlakyConfigs>,
}

fn account(id: i64, bank_code: &str) -> BankAccount {
    BankAccount {
        id,
        bank_code: bank_code.into(),
        alias: "Main".into(),
        account_mask: "0134****4508".into(),
        currency_code: if id == USDT_ACCOUNT || id == SECOND_USDT_ACCOUNT {
            "USDT"
        } else {
            "VES"
        }
        .into(),
        movement_count: 0,
        created_at: t0(),
    }
}

async fn sync_with(
    secrets: Arc<dyn SecretSealer>,
    unavailable: bool,
    suspend_after: i32,
    max_retries: i32,
) -> Sync {
    sync_with_limit(secrets, unavailable, suspend_after, max_retries, None).await
}

async fn sync_with_limit(
    secrets: Arc<dyn SecretSealer>,
    unavailable: bool,
    suspend_after: i32,
    max_retries: i32,
    binance_limit: Option<usize>,
) -> Sync {
    let w = shared_world().await;
    let fake = FakeBankSync::default();
    let publisher = Arc::new(RecordingPublisher {
        unavailable,
        ..RecordingPublisher::default()
    });
    let statements = Arc::new(Statements::default());
    let wake = Arc::new(CountingWake::default());
    let accounts: Arc<dyn BankAccountRepository> = Arc::new(Accounts(vec![
        account(ACCOUNT, "0134"),
        account(OTHER_BANK_ACCOUNT, "0105"),
        account(BDV_ACCOUNT, "0102"),
        account(USDT_ACCOUNT, "9901"),
        account(VES_BINANCE_ACCOUNT, "9901"),
        account(UNSUPPORTED_BANK_ACCOUNT, "0108"),
        account(SECOND_USDT_ACCOUNT, "9901"),
    ]));
    let binance = ScriptedBinance::new();
    let flaky = Arc::new(FlakyConfigs {
        inner: fake.configs_repository(),
        fail_next_lookup: Mutex::new(false),
        lookups: Mutex::new(Lookups::Pass),
    });
    let imports = Arc::new(StatementImportService::new(
        w.services.access.clone(),
        accounts.clone(),
        statements.clone(),
        Arc::new(w.memory.clone()),
        Arc::new(NoBank),
        ParserRegistry::standard(),
    ));
    let admin = BankSyncAdminService::new(
        fake.settings_repository(),
        fake.cycles_repository(),
        fake.runs_repository(),
        publisher.clone(),
        wake.clone(),
    );
    let client = BankSyncService::new(
        w.services.access.clone(),
        accounts,
        fake.settings_repository(),
        fake.configs_repository(),
        fake.runs_repository(),
        secrets.clone(),
        publisher.clone(),
        Arc::new(FixedClock(t0())),
    )
    .with_binance(binance.clone());
    let mut engine = BankSyncEngine::new(
        fake.settings_repository(),
        fake.cycles_repository(),
        flaky.clone(),
        fake.runs_repository(),
        publisher.clone(),
        secrets,
        imports,
    )
    .with_binance(binance.clone());
    if let Some(limit) = binance_limit {
        engine = engine.with_binance_concurrency(limit);
    }
    let engine = Arc::new(engine);
    let sync = Sync {
        w,
        fake,
        publisher,
        statements,
        wake,
        admin,
        client,
        engine,
        binance,
        flaky,
    };
    sync.admin
        .update_settings(
            &sync.w.admin,
            &settings(true, suspend_after, max_retries),
            t0(),
        )
        .await
        .unwrap();
    sync
}

async fn sync() -> Sync {
    sync_with(Arc::new(SecretCipher::new(Some([9; 32]))), false, 3, 2).await
}

fn settings(enabled: bool, suspend_after: i32, max_retries: i32) -> BankSyncSettingsInput {
    BankSyncSettingsInput {
        enabled,
        frequency: "daily".into(),
        weekday: None,
        day_of_month: None,
        time: "06:00".into(),
        timezone: "America/Caracas".into(),
        lookback_days: 3,
        max_retries,
        retry_delay_minutes: 15,
        suspend_after_failures: suspend_after,
    }
}

fn config_input(password: Option<&str>, answer: Option<&str>) -> ConfigInput {
    ConfigInput {
        username: "user1".into(),
        password: password.map(str::to_string),
        security_answers: vec![AnswerInput {
            question: "Color favorito?".into(),
            answer: answer.map(str::to_string),
        }],
        account_suffix: "4508".into(),
        enabled: true,
    }
}

impl Sync {
    async fn configure(&self) {
        self.client
            .save_config(
                &self.w.owner,
                self.w.owner.id,
                ACCOUNT,
                config_input(Some("p4ssw0rd"), Some("azul")),
            )
            .await
            .unwrap();
    }

    async fn trigger_and_dispatch(&self, now: DateTime<Utc>) -> usize {
        self.admin.trigger_manual(&self.w.admin, now).await.unwrap();
        self.engine.dispatch_once(now).await.unwrap()
    }

    async fn run(&self) -> facturas_backend::domain::bank_sync::BankSyncRun {
        let runs = self.fake.runs_repository();
        let cycles = self.fake.cycles_repository();
        let (cycles, _) = cycles.list_cycles(1, 0).await.unwrap();
        runs.list_runs_for_cycle(cycles[0].id)
            .await
            .unwrap()
            .remove(0)
    }

    async fn config(&self) -> facturas_backend::domain::bank_sync::BankSyncConfig {
        self.client
            .get_config(&self.w.owner, self.w.owner.id, ACCOUNT)
            .await
            .unwrap()
            .unwrap()
            .config
    }

    async fn result(
        &self,
        run: &facturas_backend::domain::bank_sync::BankSyncRun,
        body: &Value,
        now: DateTime<Utc>,
    ) -> ResultDisposition {
        self.engine
            .handle_result(run.id, run.attempt, body.to_string().as_bytes(), now)
            .await
            .unwrap()
    }
}

fn failure_body(code: &str, detail: Option<&str>) -> Value {
    match detail {
        Some(detail) => {
            json!({"status":"failed","error":{"code":code,"message":"m","detail":detail}})
        }
        None => json!({"status":"failed","error":{"code":code,"message":"m"}}),
    }
}

const RAW: &str = "HEADER\nL1 -10,00\nL2 +20,00\n";

const MERCANTIL_RAW: &str = "Fecha\tReferencia\tDescripción\tTipo\tMonto\n\
01/06/2026\t000025515746036\tPAGO A TERCEROS VIA INTERNET\tDEBITO\t1.000,00\n\
04/06/2026\t000047900077235\tTRANSF ENTRE CTAS BM PERS JURIDICA\tCREDITO\t7.780,00\n\
15/06/2026\t000084739383224\tPAGO MOVIL INTERBANCARIO\tDEBITO\t470,00\n";

fn success_body(raw_text: &str, movements: Vec<Value>) -> Value {
    json!({"status":"succeeded","format":"BANESCO_TXT","fileName":"V0.txt",
        "period":{"from":"2026-12-07","to":"2026-12-10"},"movements":movements,"rawText":raw_text})
}

fn movements() -> Vec<Value> {
    vec![
        json!({"bookedOn":"2026-12-09","reference":"111","description":"COMPRA","amountCents":-1000,"balanceCents":5000,"rawLine":"L1 -10,00"}),
        json!({"bookedOn":"2026-12-10","reference":"222","description":"ABONO","amountCents":2000,"balanceCents":7000,"rawLine":"L2 +20,00"}),
    ]
}

fn mercantil_success_body() -> Value {
    json!({
        "status": "succeeded",
        "format": "MERCANTIL_ONLINE",
        "fileName": "mercantil-movimientos-4508-20261210.tsv",
        "rawText": MERCANTIL_RAW,
        "movements": [
            {"bookedOn":"2026-06-01","reference":"000025515746036","description":"PAGO A TERCEROS VIA INTERNET","amountCents":-100000,"balanceCents":null,"rawLine":"01/06/2026\t000025515746036\tPAGO A TERCEROS VIA INTERNET\tDEBITO\t1.000,00"},
            {"bookedOn":"2026-06-04","reference":"000047900077235","description":"TRANSF ENTRE CTAS BM PERS JURIDICA","amountCents":778000,"balanceCents":null,"rawLine":"04/06/2026\t000047900077235\tTRANSF ENTRE CTAS BM PERS JURIDICA\tCREDITO\t7.780,00"},
            {"bookedOn":"2026-06-15","reference":"000084739383224","description":"PAGO MOVIL INTERBANCARIO","amountCents":-47000,"balanceCents":null,"rawLine":"15/06/2026\t000084739383224\tPAGO MOVIL INTERBANCARIO\tDEBITO\t470,00"}
        ]
    })
}

#[tokio::test]
async fn manual_trigger_twice_is_refused_and_wakes_the_dispatcher_once() {
    let s = sync().await;
    s.admin.trigger_manual(&s.w.admin, t0()).await.unwrap();
    let second = s.admin.trigger_manual(&s.w.admin, t0()).await;
    assert_eq!(code(second), ErrorCode::BankSyncAlreadyRunning);
    assert_eq!(*s.wake.0.lock().unwrap(), 1);
    assert_eq!(
        code(s.admin.trigger_manual(&s.w.owner, t0()).await),
        ErrorCode::AccessAdminRequired
    );
}

#[tokio::test]
async fn a_backend_without_queue_refuses_the_trigger_and_config_writes() {
    let s = sync_with(Arc::new(SecretCipher::new(Some([9; 32]))), true, 3, 2).await;
    assert_eq!(
        code(s.admin.trigger_manual(&s.w.admin, t0()).await),
        ErrorCode::BankSyncUnavailable
    );
    assert_eq!(
        code(
            s.client
                .save_config(
                    &s.w.owner,
                    s.w.owner.id,
                    ACCOUNT,
                    config_input(Some("x"), Some("y"))
                )
                .await
        ),
        ErrorCode::BankSyncUnavailable
    );
    // Reads still work.
    assert!(
        s.client
            .get_config(&s.w.owner, s.w.owner.id, ACCOUNT)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn scheduled_and_manual_cycles_collide_into_one() {
    let s = sync().await;
    // The schedule (06:00 Caracas = 10:00 UTC) is due at t0 + 1 day; the
    // dispatcher claims it, so a manual trigger meanwhile is refused.
    let due = t0() + Duration::days(1);
    s.configure().await;
    s.engine.dispatch_once(due).await.unwrap();
    assert_eq!(
        code(s.admin.trigger_manual(&s.w.admin, due).await),
        ErrorCode::BankSyncAlreadyRunning
    );
    // And the other way round: a manual cycle makes the due schedule wait.
    let s = sync().await;
    s.configure().await;
    s.admin.trigger_manual(&s.w.admin, t0()).await.unwrap();
    s.engine.dispatch_once(due).await.unwrap();
    let (_, total) = s.admin.list_cycles(&s.w.admin, 10, 0).await.unwrap();
    assert_eq!(total, 1);
}

#[tokio::test]
async fn the_dispatcher_publishes_one_job_per_enabled_config_with_the_period() {
    let s = sync().await;
    s.configure().await;
    s.client
        .save_config(
            &s.w.owner,
            s.w.owner.id,
            UNSUPPORTED_BANK_ACCOUNT,
            config_input(Some("x"), Some("y")),
        )
        .await
        .unwrap_err();
    assert_eq!(s.trigger_and_dispatch(t0()).await, 1);
    let jobs = s.publisher.jobs();
    assert_eq!(jobs.len(), 1);
    let (run_id, attempt, job) = &jobs[0];
    assert_eq!(*attempt, 1);
    assert_eq!(s.run().await.id, *run_id);
    assert_eq!(
        *job,
        json!({"bank":"banesco","credentials":{"username":"user1","password":"p4ssw0rd",
            "securityAnswers":[{"question":"Color favorito?","answer":"azul"}]},
            "accountSuffix":"4508","from":"2026-12-07","to":"2026-12-10"})
    );
    // A later tick does not publish the same attempt again.
    assert_eq!(
        s.engine
            .dispatch_once(t0() + Duration::minutes(1))
            .await
            .unwrap(),
        0
    );
    assert_eq!(s.publisher.jobs().len(), 1);
}

#[tokio::test]
async fn a_success_result_imports_the_rows_once() {
    let s = sync().await;
    s.configure().await;
    s.trigger_and_dispatch(t0()).await;
    let run = s.run().await;
    let body = success_body(RAW, movements());
    let done = t0() + Duration::minutes(2);
    assert_eq!(
        s.result(&run, &body, done).await,
        ResultDisposition::Applied
    );
    // The same message delivered again does not import again.
    assert_eq!(
        s.result(&run, &body, done).await,
        ResultDisposition::Ignored
    );
    let run = s.run().await;
    assert_eq!(run.status, RunStatus::Succeeded);
    assert_eq!(
        (run.rows_total, run.rows_inserted, run.rows_duplicated),
        (2, 2, 0)
    );
    // The run shows the range of the rows it imported, not the one it asked for.
    assert_eq!(
        (run.period_from, run.period_to),
        (Some(date(2026, 12, 9)), Some(date(2026, 12, 10)))
    );
    let imports = s.statements.imports();
    assert_eq!(imports.len(), 1);
    assert_eq!(run.statement_import_id, Some(imports[0].id));
    assert_eq!(imports[0].uploaded_by, Some(s.w.owner.id));
    let cycle = s
        .fake
        .cycles_repository()
        .find_cycle(run.cycle_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((cycle.runs_succeeded, cycle.runs_failed), (1, 0));
}

#[tokio::test]
async fn an_identical_file_is_a_success_with_nothing_inserted() {
    let s = sync().await;
    s.configure().await;
    s.trigger_and_dispatch(t0()).await;
    let first = s.run().await;
    s.result(&first, &success_body(RAW, movements()), t0())
        .await;
    let next = t0() + Duration::hours(1);
    s.trigger_and_dispatch(next).await;
    let cycles = s.fake.cycles_repository();
    let (list, _) = cycles.list_cycles(1, 0).await.unwrap();
    let run = s
        .fake
        .runs_repository()
        .list_runs_for_cycle(list[0].id)
        .await
        .unwrap()
        .remove(0);
    s.result(&run, &success_body(RAW, movements()), next).await;
    let run = s
        .fake
        .runs_repository()
        .find_run(run.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(run.status, RunStatus::Succeeded);
    assert_eq!(
        (run.rows_total, run.rows_inserted, run.rows_duplicated),
        (2, 0, 2)
    );
    assert_eq!(run.statement_import_id, Some(s.statements.imports()[0].id));
    assert_eq!(s.statements.imports().len(), 1);
}

#[tokio::test]
async fn an_empty_file_succeeds_without_an_import_record() {
    let s = sync().await;
    s.configure().await;
    s.trigger_and_dispatch(t0()).await;
    let run = s.run().await;
    s.result(&run, &success_body("", vec![]), t0()).await;
    let run = s.run().await;
    assert_eq!(run.status, RunStatus::Succeeded);
    assert_eq!(
        (run.rows_total, run.rows_inserted, run.statement_import_id),
        (0, 0, None)
    );
    // Nothing imported: the run keeps the period it asked for.
    assert_eq!(
        (run.period_from, run.period_to),
        (Some(date(2026, 12, 7)), Some(date(2026, 12, 10)))
    );
    assert!(s.statements.imports().is_empty());
}

#[tokio::test]
async fn rows_that_fail_validation_fail_the_run_with_the_line() {
    let s = sync().await;
    s.configure().await;
    s.trigger_and_dispatch(t0()).await;
    let run = s.run().await;
    let mut broken = movements();
    broken[1]["balanceCents"] = json!(9999);
    s.result(&run, &success_body(RAW, broken), t0()).await;
    let run = s.run().await;
    assert_eq!(run.status, RunStatus::Failed);
    assert_eq!(run.error_code.as_deref(), Some("IMPORT_INVALID"));
    assert_eq!(run.error_detail.as_deref(), Some("line 3"));
    let imports = s.statements.imports();
    assert_eq!(imports.len(), 1);
    assert_eq!(imports[0].status, ImportStatus::Failed);
}

#[tokio::test]
async fn login_rejected_disables_the_config_and_is_never_retried() {
    let s = sync().await;
    s.configure().await;
    s.trigger_and_dispatch(t0()).await;
    let run = s.run().await;
    s.result(
        &run,
        &failure_body("LOGIN_REJECTED", Some("bad password")),
        t0(),
    )
    .await;
    let run = s.run().await;
    assert_eq!(run.status, RunStatus::Failed);
    let config = s.config().await;
    assert!(!config.enabled);
    assert_eq!(config.disabled_reason, Some(DisableReason::LoginRejected));
    s.engine
        .dispatch_once(t0() + Duration::hours(1))
        .await
        .unwrap();
    assert_eq!(s.publisher.jobs().len(), 1);
    // Enabling again clears the reason and the counter.
    let enabled = s
        .client
        .set_enabled(&s.w.owner, s.w.owner.id, ACCOUNT, true)
        .await
        .unwrap();
    assert_eq!(
        (enabled.disabled_reason, enabled.consecutive_failures),
        (None, 0)
    );
}

#[tokio::test]
async fn a_retryable_failure_is_retried_as_the_next_attempt_after_the_delay() {
    let s = sync().await;
    s.configure().await;
    s.trigger_and_dispatch(t0()).await;
    let run = s.run().await;
    // The detail may be absent from the worker's message.
    s.result(&run, &failure_body("BANK_UNAVAILABLE", None), t0())
        .await;
    let run = s.run().await;
    assert_eq!(run.status, RunStatus::RetryScheduled);
    assert_eq!(run.next_attempt_at, Some(t0() + Duration::minutes(15)));
    assert_eq!(
        s.engine
            .dispatch_once(t0() + Duration::minutes(14))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        s.engine
            .dispatch_once(t0() + Duration::minutes(15))
            .await
            .unwrap(),
        1
    );
    let jobs = s.publisher.jobs();
    assert_eq!((jobs.len(), jobs[1].1, jobs[1].0), (2, 2, run.id));
    assert_eq!(s.run().await.attempt, 2);
}

#[tokio::test]
async fn exhausted_retries_fail_the_run_and_count_it() {
    let s = sync().await;
    s.configure().await;
    s.trigger_and_dispatch(t0()).await;
    let mut now = t0();
    for _ in 0..3 {
        let run = s.run().await;
        s.result(&run, &failure_body("TIMEOUT", Some("slow")), now)
            .await;
        now += Duration::minutes(15);
        s.engine.dispatch_once(now).await.unwrap();
    }
    let run = s.run().await;
    assert_eq!((run.status, run.attempt), (RunStatus::Failed, 3));
    assert_eq!(s.config().await.consecutive_failures, 1);
    assert_eq!(s.publisher.jobs().len(), 3);
    let (views, _) = s
        .client
        .list_runs(&s.w.owner, s.w.owner.id, ACCOUNT, 10, 0)
        .await
        .unwrap();
    assert_eq!(views[0].attempts.len(), 3);
    assert_eq!(
        views[0].note.as_ref().unwrap().code,
        ErrorCode::BankSyncRetriesExhausted
    );
    assert_eq!(
        views[0].failure.as_ref().unwrap().code,
        ErrorCode::BankSyncTimeout
    );
}

#[tokio::test]
async fn listing_runs_reads_every_runs_attempts_in_one_query() {
    let s = sync_with(Arc::new(SecretCipher::new(Some([9; 32]))), false, 10, 2).await;
    s.configure().await;
    let mut now = t0();
    // Three runs: the first retried twice (3 attempts), the others one attempt.
    for _ in 0..3 {
        s.trigger_and_dispatch(now).await;
        let run = s.run().await;
        s.result(&run, &failure_body("ACCOUNT_NOT_FOUND", Some("4508")), now)
            .await;
        now += Duration::hours(1);
    }
    s.trigger_and_dispatch(now).await;
    for _ in 0..3 {
        let run = s.run().await;
        s.result(&run, &failure_body("TIMEOUT", Some("slow")), now)
            .await;
        now += Duration::minutes(15);
        s.engine.dispatch_once(now).await.unwrap();
    }

    let before = s.fake.attempt_queries();
    let (views, total) = s
        .client
        .list_runs(&s.w.owner, s.w.owner.id, ACCOUNT, 10, 0)
        .await
        .unwrap();
    assert_eq!(total, 4);
    assert_eq!(
        s.fake.attempt_queries() - before,
        1,
        "one attempts query however many runs are listed"
    );
    let mut counts: Vec<usize> = views.iter().map(|view| view.attempts.len()).collect();
    counts.sort();
    assert_eq!(counts, [1, 1, 1, 3]);
    for view in &views {
        let numbers: Vec<i32> = view.attempts.iter().map(|a| a.attempt.attempt).collect();
        let expected: Vec<i32> = (1..=i32::try_from(numbers.len()).unwrap()).collect();
        assert_eq!(
            numbers, expected,
            "each run keeps its own attempts, oldest first"
        );
    }
}

#[tokio::test]
async fn consecutive_failures_suspend_and_a_success_resets_the_counter() {
    let s = sync_with(Arc::new(SecretCipher::new(Some([9; 32]))), false, 3, 0).await;
    s.configure().await;
    let mut now = t0();
    for _ in 0..2 {
        s.trigger_and_dispatch(now).await;
        let run = s.run().await;
        s.result(&run, &failure_body("ACCOUNT_NOT_FOUND", Some("4508")), now)
            .await;
        now += Duration::hours(1);
    }
    assert_eq!(s.config().await.consecutive_failures, 2);
    // A success resets the counter, so two more failures do not suspend.
    s.trigger_and_dispatch(now).await;
    let run = s.run().await;
    s.result(&run, &success_body("", vec![]), now).await;
    assert_eq!(s.config().await.consecutive_failures, 0);
    now += Duration::hours(1);
    for _ in 0..2 {
        s.trigger_and_dispatch(now).await;
        let run = s.run().await;
        s.result(&run, &failure_body("ACCOUNT_NOT_FOUND", None), now)
            .await;
        now += Duration::hours(1);
    }
    assert!(s.config().await.enabled);
    // The third consecutive failure suspends.
    s.trigger_and_dispatch(now).await;
    let run = s.run().await;
    s.result(&run, &failure_body("ACCOUNT_NOT_FOUND", None), now)
        .await;
    let config = s.config().await;
    assert!(!config.enabled);
    assert_eq!(
        config.disabled_reason,
        Some(DisableReason::SuspendedAfterFailures)
    );
}

#[tokio::test]
async fn the_watchdog_fails_runs_the_worker_never_answered() {
    let s = sync().await;
    s.configure().await;
    s.trigger_and_dispatch(t0()).await;
    assert_eq!(
        s.engine
            .watchdog_once(t0() + Duration::minutes(9))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        s.engine
            .watchdog_once(t0() + Duration::minutes(11))
            .await
            .unwrap(),
        1
    );
    let run = s.run().await;
    assert_eq!(run.status, RunStatus::RetryScheduled);
    assert_eq!(
        run.error_code.as_deref(),
        Some(SyncFailureCode::WorkerUnresponsive.as_str())
    );
    // A late result for the timed out attempt is ignored.
    let late = success_body("", vec![]);
    assert_eq!(
        s.engine
            .handle_result(
                run.id,
                1,
                late.to_string().as_bytes(),
                t0() + Duration::minutes(12)
            )
            .await
            .unwrap(),
        ResultDisposition::Ignored
    );
}

#[tokio::test]
async fn a_failed_publish_leaves_the_run_for_the_watchdog_without_republishing() {
    let s = sync().await;
    s.configure().await;
    *s.publisher.fail.lock().unwrap() = true;
    assert_eq!(s.trigger_and_dispatch(t0()).await, 0);
    assert_eq!(s.run().await.status, RunStatus::Running);
    *s.publisher.fail.lock().unwrap() = false;
    assert_eq!(
        s.engine
            .dispatch_once(t0() + Duration::minutes(1))
            .await
            .unwrap(),
        0
    );
    assert!(s.publisher.jobs().is_empty());
    s.engine
        .watchdog_once(t0() + Duration::minutes(11))
        .await
        .unwrap();
    s.engine
        .dispatch_once(t0() + Duration::minutes(26))
        .await
        .unwrap();
    let jobs = s.publisher.jobs();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].1, 2);
}

#[tokio::test]
async fn saving_a_config_keeps_the_omitted_secrets_and_never_returns_them() {
    let s = sync().await;
    s.configure().await;
    // Changes the username only: password and the answer are kept.
    let mut input = config_input(None, None);
    input.username = "user2".into();
    let view = s
        .client
        .save_config(&s.w.owner, s.w.owner.id, ACCOUNT, input)
        .await
        .unwrap();
    assert!(view.password_set);
    assert!(view.security_questions[0].answer_set);
    assert_eq!(view.username, "user2");
    let debug = format!("{view:?}");
    assert!(!debug.contains("p4ssw0rd") && !debug.contains("azul"));
    s.trigger_and_dispatch(t0()).await;
    let jobs = s.publisher.jobs();
    let job = &jobs[0].2;
    assert_eq!(job["credentials"]["username"], "user2");
    assert_eq!(job["credentials"]["password"], "p4ssw0rd");
    assert_eq!(job["credentials"]["securityAnswers"][0]["answer"], "azul");
    // A new question without its answer is refused.
    let mut input = config_input(None, None);
    input.security_answers.push(AnswerInput {
        question: "Mascota?".into(),
        answer: None,
    });
    assert_eq!(
        code(
            s.client
                .save_config(&s.w.owner, s.w.owner.id, ACCOUNT, input)
                .await
        ),
        ErrorCode::BankSyncFieldRequired
    );
    // A first save needs the password.
    let s2 = sync().await;
    assert_eq!(
        code(
            s2.client
                .save_config(
                    &s2.w.owner,
                    s2.w.owner.id,
                    ACCOUNT,
                    config_input(None, Some("a"))
                )
                .await
        ),
        ErrorCode::BankSyncFieldRequired
    );
    let debug = format!("{:?}", config_input(Some("p4ssw0rd"), Some("azul")));
    assert!(!debug.contains("p4ssw0rd") && !debug.contains("azul"));
}

#[tokio::test]
async fn banesco_and_mercantil_accounts_offer_the_feature_and_the_sealer_is_required() {
    let s = sync().await;
    let offer = s
        .client
        .providers(&s.w.owner, s.w.owner.id, ACCOUNT)
        .await
        .unwrap();
    assert_eq!(offer.providers.len(), 1);
    assert_eq!(offer.providers[0].id, "banesco");
    assert_eq!(offer.default_account_suffix.as_deref(), Some("4508"));
    let mercantil_offer = s
        .client
        .providers(&s.w.owner, s.w.owner.id, OTHER_BANK_ACCOUNT)
        .await
        .unwrap();
    assert_eq!(mercantil_offer.providers.len(), 1);
    assert_eq!(mercantil_offer.providers[0].id, "mercantil");
    assert_eq!(
        mercantil_offer.default_account_suffix.as_deref(),
        Some("4508")
    );
    let mercantil = s
        .client
        .save_config(
            &s.w.owner,
            s.w.owner.id,
            OTHER_BANK_ACCOUNT,
            config_input(Some("mercantil-secret"), Some("respuesta")),
        )
        .await
        .unwrap();
    assert_eq!(mercantil.config.provider, "mercantil");
    assert!(mercantil.password_set);
    assert!(mercantil.security_questions[0].answer_set);
    let debug = format!("{mercantil:?}");
    assert!(!debug.contains("mercantil-secret") && !debug.contains("respuesta"));

    let none = s
        .client
        .providers(&s.w.owner, s.w.owner.id, UNSUPPORTED_BANK_ACCOUNT)
        .await
        .unwrap();
    assert!(none.providers.is_empty());
    assert_eq!(
        code(
            s.client
                .save_config(
                    &s.w.owner,
                    s.w.owner.id,
                    UNSUPPORTED_BANK_ACCOUNT,
                    config_input(Some("x"), Some("y"))
                )
                .await
        ),
        ErrorCode::BankSyncProviderUnsupported
    );
    let keyless = sync_with(Arc::new(SecretCipher::new(None)), false, 3, 2).await;
    assert_eq!(
        code(
            keyless
                .client
                .save_config(
                    &keyless.w.owner,
                    keyless.w.owner.id,
                    ACCOUNT,
                    config_input(Some("x"), Some("y"))
                )
                .await
        ),
        ErrorCode::BankSyncSecretKeyMissing
    );
}

#[tokio::test]
async fn a_mercantil_online_result_uses_the_shared_import_and_deduplication_flow() {
    let s = sync().await;
    s.client
        .save_config(
            &s.w.owner,
            s.w.owner.id,
            OTHER_BANK_ACCOUNT,
            config_input(Some("p4ssw0rd"), Some("azul")),
        )
        .await
        .unwrap();

    s.trigger_and_dispatch(t0()).await;
    let jobs = s.publisher.jobs();
    let job = &jobs[0].2;
    assert_eq!(job["bank"], "mercantil");
    assert_eq!(job["credentials"]["username"], "user1");
    assert_eq!(job["credentials"]["password"], "p4ssw0rd");
    assert_eq!(job["credentials"]["securityAnswers"][0]["answer"], "azul");
    assert_eq!(job["accountSuffix"], "4508");
    let first = s.run().await;
    let body = mercantil_success_body();
    assert_eq!(
        s.result(&first, &body, t0() + Duration::minutes(2)).await,
        ResultDisposition::Applied
    );
    let first = s.run().await;
    assert_eq!(first.status, RunStatus::Succeeded);
    assert_eq!(
        (first.rows_total, first.rows_inserted, first.rows_duplicated),
        (3, 3, 0)
    );
    let imports = s.statements.imports();
    assert_eq!(imports.len(), 1);
    assert_eq!(imports[0].bank_account_id, OTHER_BANK_ACCOUNT);
    assert_eq!(imports[0].format, Some(StatementFormat::MercantilOnline));
    assert_eq!(
        imports[0].file_name,
        "mercantil-movimientos-4508-20261210.tsv"
    );
    assert_eq!(first.statement_import_id, Some(imports[0].id));

    let next = t0() + Duration::hours(1);
    s.trigger_and_dispatch(next).await;
    let repeated = s.run().await;
    assert_eq!(
        s.result(&repeated, &body, next + Duration::minutes(2))
            .await,
        ResultDisposition::Applied
    );
    let repeated = s.run().await;
    assert_eq!(repeated.status, RunStatus::Succeeded);
    assert_eq!(
        (
            repeated.rows_total,
            repeated.rows_inserted,
            repeated.rows_duplicated
        ),
        (3, 0, 3)
    );
    assert_eq!(repeated.statement_import_id, Some(imports[0].id));
    assert_eq!(s.statements.imports().len(), 1);
}

#[tokio::test]
async fn an_unknown_worker_format_fails_import_without_creating_a_statement() {
    let s = sync().await;
    s.client
        .save_config(
            &s.w.owner,
            s.w.owner.id,
            OTHER_BANK_ACCOUNT,
            config_input(Some("p4ssw0rd"), Some("azul")),
        )
        .await
        .unwrap();
    s.trigger_and_dispatch(t0()).await;
    let run = s.run().await;
    let mut body = mercantil_success_body();
    body["format"] = json!("MERCANTIL_UNKNOWN");
    s.result(&run, &body, t0() + Duration::minutes(2)).await;
    let run = s.run().await;
    assert_eq!(run.status, RunStatus::Failed);
    assert_eq!(run.error_code.as_deref(), Some("IMPORT_INVALID"));
    assert!(s.statements.imports().is_empty());
}

#[tokio::test]
async fn a_read_only_grantee_reads_the_history_but_cannot_change_anything() {
    let s = sync().await;
    s.configure().await;
    s.trigger_and_dispatch(t0()).await;
    let run = s.run().await;
    s.result(&run, &failure_body("EXPORT_FAILED", Some("denied")), t0())
        .await;
    let owner = s.w.owner.id;
    let (views, total) = s
        .client
        .list_runs(&s.w.reader, owner, ACCOUNT, 10, 0)
        .await
        .unwrap();
    assert_eq!(total, 1);
    assert_eq!(
        views[0].failure.as_ref().unwrap().code,
        ErrorCode::BankSyncExportFailed
    );
    assert!(
        s.client
            .get_config(&s.w.reader, owner, ACCOUNT)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(
        code(
            s.client
                .save_config(
                    &s.w.reader,
                    owner,
                    ACCOUNT,
                    config_input(Some("x"), Some("y"))
                )
                .await
        ),
        ErrorCode::AccessReadOnly
    );
    assert_eq!(
        code(
            s.client
                .set_enabled(&s.w.reader, owner, ACCOUNT, false)
                .await
        ),
        ErrorCode::AccessReadOnly
    );
    assert_eq!(
        code(
            s.client
                .list_runs(&s.w.stranger, owner, ACCOUNT, 10, 0)
                .await
        ),
        ErrorCode::AccessDenied
    );
}

/// The Redis tests flush the whole instance: they run one at a time.
static REDIS_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Needs a throwaway Redis: `REDIS_TEST_URL=redis://127.0.0.1:56398`.
#[tokio::test]
async fn redis_queue_publishes_encrypted_jobs_and_consumes_results() {
    let _serial = REDIS_LOCK.lock().await;
    use facturas_backend::infrastructure::bank_sync::crypto::{PayloadCipher, PayloadKind, aad};
    use facturas_backend::infrastructure::bank_sync::redis_queue::{
        self, JOBS_STREAM, RESULTS_DEAD_STREAM, RESULTS_STREAM, RedisBankSyncPublisher,
        ResultConsumer,
    };
    use redis::AsyncCommands;
    use redis::streams::{StreamPendingReply, StreamReadOptions, StreamReadReply};

    let Ok(url) = std::env::var("REDIS_TEST_URL") else {
        eprintln!("REDIS_TEST_URL is not set: skipping the Redis queue test");
        return;
    };
    let cipher = PayloadCipher::new(&[0x42; 32]);
    let (client, mut conn) = redis_queue::connect(&url).await.unwrap();
    // The consumer reads streams of its own, unique to this test; only the
    // publisher's fixed jobs stream is shared, emptied before and after.
    let unique = Uuid::new_v4().simple().to_string();
    let results = format!("bank-sync:test:{unique}:results");
    let group = format!("test-{unique}");
    let dead_stream = format!("bank-sync:test:{unique}:dead");
    let _: () = conn.del(JOBS_STREAM).await.unwrap();
    let _: () = conn
        .xgroup_create_mkstream(&results, &group, "0")
        .await
        .unwrap();
    redis_queue::ensure_groups(&mut conn).await.unwrap();
    // Creating the groups again (BUSYGROUP) is fine.
    redis_queue::ensure_groups(&mut conn).await.unwrap();

    // Publisher: one entry with the contract fields and a decryptable payload.
    let publisher = RedisBankSyncPublisher::new(conn.clone(), cipher.clone());
    let run_id = Uuid::new_v4();
    publisher
        .publish(run_id, 2, br#"{"bank":"banesco"}"#)
        .await
        .unwrap();
    let read: StreamReadReply = conn
        .xread_options(&[JOBS_STREAM], &["0"], &StreamReadOptions::default())
        .await
        .unwrap();
    let entry = &read.keys[0].ids[0];
    assert_eq!(entry.get::<String>("v").as_deref(), Some("1"));
    assert_eq!(entry.get::<String>("runId"), Some(run_id.to_string()));
    assert_eq!(entry.get::<String>("attempt").as_deref(), Some("2"));
    let payload = entry.get::<String>("payload").unwrap();
    assert!(!payload.contains("banesco"));
    assert_eq!(
        cipher
            .decrypt(&payload, &aad(PayloadKind::Job, run_id, 2))
            .unwrap(),
        br#"{"bank":"banesco"}"#
    );

    // Consumer: a real run waiting for its result.
    let s = sync().await;
    s.configure().await;
    s.trigger_and_dispatch(t0()).await;
    let run = s.run().await;
    let shared = conn.clone();
    let consumer = |name: &str| {
        ResultConsumer::new(
            client.clone(),
            shared.clone(),
            cipher.clone(),
            s.engine.clone(),
            name.into(),
        )
        .with_streams(&results, &group, &dead_stream)
        .with_timing(0, 200)
    };
    let send = |version: &str, id: Uuid, attempt: i32, aad_attempt: i32, body: &Value| {
        let payload = cipher
            .encrypt(
                body.to_string().as_bytes(),
                &aad(PayloadKind::Result, id, aad_attempt),
            )
            .unwrap();
        let mut conn = shared.clone();
        let version = version.to_string();
        let results = results.clone();
        async move {
            let _: Option<String> = conn
                .xadd(
                    &results,
                    "*",
                    &[
                        ("v", version),
                        ("runId", id.to_string()),
                        ("attempt", attempt.to_string()),
                        ("payload", payload),
                    ],
                )
                .await
                .unwrap();
        }
    };
    let pending = |mut conn: redis::aio::ConnectionManager| {
        let (results, group) = (results.clone(), group.clone());
        async move {
            let reply: StreamPendingReply = conn.xpending(&results, &group).await.unwrap();
            match reply {
                StreamPendingReply::Data(data) => data.count,
                _ => 0,
            }
        }
    };
    // Bad messages are acknowledged and drop without touching the run.
    let body = success_body(RAW, movements());
    send("2", run.id, 1, 1, &body).await;
    send("1", run.id, 1, 9, &body).await;
    assert_eq!(consumer("c1").poll_once().await.unwrap(), 2);
    assert_eq!(pending(conn.clone()).await, 0);
    assert_eq!(s.run().await.status, RunStatus::Running);
    // A good result, delivered twice, imports once.
    send("1", run.id, 1, 1, &body).await;
    send("1", run.id, 1, 1, &body).await;
    assert_eq!(consumer("c1").poll_once().await.unwrap(), 2);
    assert_eq!(pending(conn.clone()).await, 0);
    assert_eq!(s.run().await.status, RunStatus::Succeeded);
    assert_eq!(s.statements.imports().len(), 1);
    // A message read by a consumer that died is reclaimed by another.
    s.trigger_and_dispatch(t0() + Duration::hours(1)).await;
    let run = s.run().await;
    let late = failure_body("ACCOUNT_NOT_FOUND", Some("x"));
    send("1", run.id, 1, 1, &late).await;
    let options = StreamReadOptions::default().group(&group, "dead").count(5);
    let taken: StreamReadReply = conn
        .xread_options(&[results.as_str()], &[">"], &options)
        .await
        .unwrap();
    assert_eq!(taken.keys[0].ids.len(), 1);
    assert_eq!(pending(conn.clone()).await, 1);
    assert_eq!(consumer("c2").poll_once().await.unwrap(), 1);
    assert_eq!(pending(conn.clone()).await, 0);
    assert_eq!(s.run().await.status, RunStatus::Failed);
    let _: () = conn
        .del(&[
            JOBS_STREAM,
            RESULTS_STREAM,
            RESULTS_DEAD_STREAM,
            results.as_str(),
            dead_stream.as_str(),
        ])
        .await
        .unwrap();
}

/// An empty results stream must not make a blocking read fail, and the
/// blocked read must not stall the commands of the shared connection.
/// Needs a throwaway Redis: `REDIS_TEST_URL=redis://127.0.0.1:56397`.
#[tokio::test]
async fn redis_result_consumer_blocks_on_an_empty_stream_without_errors() {
    use facturas_backend::infrastructure::bank_sync::crypto::{PayloadCipher, PayloadKind, aad};
    use facturas_backend::infrastructure::bank_sync::redis_queue::{self, ResultConsumer};
    use redis::AsyncCommands;

    let _serial = REDIS_LOCK.lock().await;
    let Ok(url) = std::env::var("REDIS_TEST_URL") else {
        eprintln!("REDIS_TEST_URL is not set: skipping the Redis queue test");
        return;
    };
    let cipher = PayloadCipher::new(&[0x42; 32]);
    let (client, mut conn) = redis_queue::connect(&url).await.unwrap();
    let unique = Uuid::new_v4().simple().to_string();
    let results = format!("bank-sync:test:{unique}:results");
    let group = format!("test-{unique}");
    let dead_stream = format!("bank-sync:test:{unique}:dead");
    let _: () = conn
        .xgroup_create_mkstream(&results, &group, "0")
        .await
        .unwrap();

    let s = sync().await;
    s.configure().await;
    s.trigger_and_dispatch(t0()).await;
    let run = s.run().await;
    let consumer = std::sync::Arc::new(
        ResultConsumer::new(
            client.clone(),
            conn.clone(),
            cipher.clone(),
            s.engine.clone(),
            "c1".into(),
        )
        .with_streams(&results, &group, &dead_stream)
        .with_timing(0, 1_500),
    );

    // Empty stream: the read blocks the whole period and returns no entry.
    let blocked = tokio::spawn({
        let consumer = consumer.clone();
        async move {
            let started = std::time::Instant::now();
            (consumer.poll_once().await, started.elapsed())
        }
    });
    // While it blocks, the shared connection keeps answering promptly.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let started = std::time::Instant::now();
    let _: Option<String> = conn.xadd(&results, "*", &[("v", "2")]).await.unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
    let (outcome, elapsed) = blocked.await.unwrap();
    assert_eq!(outcome.unwrap(), 1, "the unknown-version entry is dropped");
    assert!(elapsed < std::time::Duration::from_millis(1_400));

    // Nothing left: a full blocking period yields Ok(0), not an error.
    let started = std::time::Instant::now();
    assert_eq!(consumer.poll_once().await.unwrap(), 0);
    assert!(started.elapsed() >= std::time::Duration::from_millis(1_000));

    // A valid result published afterwards is processed.
    let body = success_body(RAW, movements());
    let payload = cipher
        .encrypt(
            body.to_string().as_bytes(),
            &aad(PayloadKind::Result, run.id, 1),
        )
        .unwrap();
    let _: Option<String> = conn
        .xadd(
            &results,
            "*",
            &[
                ("v", "1".to_string()),
                ("runId", run.id.to_string()),
                ("attempt", "1".to_string()),
                ("payload", payload),
            ],
        )
        .await
        .unwrap();
    assert_eq!(consumer.poll_once().await.unwrap(), 1);
    assert_eq!(s.run().await.status, RunStatus::Succeeded);
    let _: () = conn
        .del(&[results.as_str(), dead_stream.as_str()])
        .await
        .unwrap();
}

fn bdv_input(password: Option<&str>) -> ConfigInput {
    ConfigInput {
        username: "user1".into(),
        password: password.map(str::to_string),
        security_answers: Vec::new(),
        account_suffix: "8348".into(),
        enabled: true,
    }
}

#[tokio::test]
async fn a_bdv_config_needs_no_security_answers_and_refuses_them() {
    let s = sync().await;
    let offer = s
        .client
        .providers(&s.w.owner, s.w.owner.id, BDV_ACCOUNT)
        .await
        .unwrap();
    assert_eq!(offer.providers.len(), 1);
    assert_eq!(offer.providers[0].id, "bdv");
    let view = s
        .client
        .save_config(
            &s.w.owner,
            s.w.owner.id,
            BDV_ACCOUNT,
            bdv_input(Some("p4ssw0rd")),
        )
        .await
        .unwrap();
    assert_eq!(view.config.provider, "bdv");
    assert!(view.password_set);
    assert!(view.security_questions.is_empty());
    // Editing without the password keeps it.
    let mut input = bdv_input(None);
    input.username = "user2".into();
    s.client
        .save_config(&s.w.owner, s.w.owner.id, BDV_ACCOUNT, input)
        .await
        .unwrap();
    let stored = s
        .client
        .get_config(&s.w.owner, s.w.owner.id, BDV_ACCOUNT)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.username, "user2");
    assert!(stored.security_questions.is_empty());
    // A provider that declares no security answers refuses them.
    let mut input = bdv_input(Some("p4ssw0rd"));
    input.security_answers.push(AnswerInput {
        question: "Color favorito?".into(),
        answer: Some("azul".into()),
    });
    assert_eq!(
        code(
            s.client
                .save_config(&s.w.owner, s.w.owner.id, BDV_ACCOUNT, input)
                .await
        ),
        ErrorCode::BankSyncFieldInvalid
    );
    assert_eq!(s.trigger_and_dispatch(t0()).await, 1);
    assert_eq!(
        s.publisher.jobs()[0].2,
        json!({"bank":"bdv","credentials":{"username":"user2","password":"p4ssw0rd",
            "securityAnswers":[]},
            "accountSuffix":"8348","from":"2026-12-07","to":"2026-12-10"})
    );
}

#[tokio::test]
async fn a_bdv_online_success_imports_the_rows_like_a_banesco_file() {
    let s = sync().await;
    s.client
        .save_config(
            &s.w.owner,
            s.w.owner.id,
            BDV_ACCOUNT,
            bdv_input(Some("p4ssw0rd")),
        )
        .await
        .unwrap();
    s.trigger_and_dispatch(t0()).await;
    let run = s.run().await;
    let mut body = success_body(RAW, movements());
    body["format"] = json!("BDV_ONLINE");
    body["fileName"] = json!("movimientos.tsv");
    assert_eq!(
        s.result(&run, &body, t0() + Duration::minutes(2)).await,
        ResultDisposition::Applied
    );
    let run = s.run().await;
    assert_eq!(run.status, RunStatus::Succeeded);
    assert_eq!(
        (run.rows_total, run.rows_inserted, run.rows_duplicated),
        (2, 2, 0)
    );
    let imports = s.statements.imports();
    assert_eq!(imports.len(), 1);
    assert_eq!(imports[0].bank_account_id, BDV_ACCOUNT);
    assert_eq!(imports[0].format, Some(StatementFormat::BdvOnline));
    assert_eq!(imports[0].file_name, "movimientos.tsv");
    assert_eq!(run.statement_import_id, Some(imports[0].id));
}

#[tokio::test]
async fn the_next_job_carries_the_last_stored_reference() {
    let s = sync().await;
    s.configure().await;
    s.trigger_and_dispatch(t0()).await;
    assert!(s.publisher.jobs()[0].2.get("lastReference").is_none());
    let run = s.run().await;
    let done = t0() + Duration::minutes(2);
    assert_eq!(
        s.result(&run, &success_body(RAW, movements()), done).await,
        ResultDisposition::Applied
    );
    let later = t0() + Duration::minutes(10);
    assert_eq!(s.trigger_and_dispatch(later).await, 1);
    let jobs = s.publisher.jobs();
    assert_eq!(jobs.len(), 2);
    assert_eq!(jobs[1].2["lastReference"], "222");
}

fn date(year: i32, month: u32, day: u32) -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(year, month, day).unwrap()
}

fn binance_input(key: Option<&str>, secret: Option<&str>) -> ConfigInput {
    ConfigInput {
        username: key.unwrap_or_default().into(),
        password: secret.map(str::to_string),
        security_answers: Vec::new(),
        account_suffix: String::new(),
        enabled: true,
    }
}

fn usdt(reference: &str, hour: u32, cents: i64) -> BinanceMovement {
    BinanceMovement {
        kind: BinanceMovementKind::Deposit,
        reference: reference.into(),
        booked_at: Utc.with_ymd_and_hms(2026, 12, 9, hour, 0, 0).unwrap(),
        amount_cents: cents,
        description: "USDT deposit".into(),
    }
}

impl Sync {
    async fn configure_binance(&self) {
        self.client
            .save_config(
                &self.w.owner,
                self.w.owner.id,
                USDT_ACCOUNT,
                binance_input(Some("KEY-1234"), Some("SECRET-5678")),
            )
            .await
            .unwrap();
    }

    async fn latest_run(&self) -> facturas_backend::domain::bank_sync::BankSyncRun {
        let (cycles, _) = self
            .fake
            .cycles_repository()
            .list_cycles(1, 0)
            .await
            .unwrap();
        self.fake
            .runs_repository()
            .list_runs_for_cycle(cycles[0].id)
            .await
            .unwrap()
            .remove(0)
    }
}

#[tokio::test]
async fn a_binance_config_checks_the_key_is_read_only_and_stores_it_sealed() {
    let s = sync().await;
    let offer = s
        .client
        .providers(&s.w.owner, s.w.owner.id, USDT_ACCOUNT)
        .await
        .unwrap();
    assert_eq!(offer.providers[0].id, "binance");

    // A key that can withdraw is refused and nothing is stored.
    *s.binance.restrictions.lock().unwrap() = Ok(BinanceRestrictions {
        enable_withdrawals: true,
        enable_futures: true,
        ..BinanceRestrictions::default()
    });
    let refused = s
        .client
        .save_config(
            &s.w.owner,
            s.w.owner.id,
            USDT_ACCOUNT,
            binance_input(Some("KEY-1234"), Some("SECRET-5678")),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::BankSyncBinanceKeyNotReadOnly);
    assert_eq!(
        refused.param(facturas_backend::domain::error::ErrorParam::Detail),
        Some("enableWithdrawals, enableFutures")
    );
    assert!(
        s.client
            .get_config(&s.w.owner, s.w.owner.id, USDT_ACCOUNT)
            .await
            .unwrap()
            .is_none()
    );

    // A read-only key is accepted; the key is never returned.
    *s.binance.restrictions.lock().unwrap() = Ok(BinanceRestrictions::default());
    let view = s
        .client
        .save_config(
            &s.w.owner,
            s.w.owner.id,
            USDT_ACCOUNT,
            binance_input(Some("KEY-1234"), Some("SECRET-5678")),
        )
        .await
        .unwrap();
    assert_eq!(view.config.provider, "binance");
    assert!(view.api_key_set && view.password_set);
    assert_eq!(view.username, "");
    let stored = s
        .fake
        .configs_repository()
        .find_stored_config(s.w.owner.id, USDT_ACCOUNT)
        .await
        .unwrap()
        .unwrap();
    assert!(!String::from_utf8_lossy(&stored.credentials_sealed).contains("SECRET-5678"));

    // Editing without the secret keeps it and re-checks the stored pair.
    s.client
        .save_config(
            &s.w.owner,
            s.w.owner.id,
            USDT_ACCOUNT,
            binance_input(None, None),
        )
        .await
        .unwrap();
    let last = s.binance.keys.lock().unwrap().last().unwrap().clone();
    assert_eq!(
        (last.api_key.as_str(), last.api_secret.as_str()),
        ("KEY-1234", "SECRET-5678")
    );
}

#[tokio::test]
async fn a_binance_config_reports_invalid_keys_unreachable_api_and_wrong_accounts() {
    let s = sync().await;
    let save = |account: i64, key: Option<&'static str>, secret: Option<&'static str>| {
        let s = &s;
        async move {
            s.client
                .save_config(
                    &s.w.owner,
                    s.w.owner.id,
                    account,
                    binance_input(key, secret),
                )
                .await
        }
    };
    *s.binance.restrictions.lock().unwrap() = Err(BinanceError::KeyInvalid);
    assert_eq!(
        code(save(USDT_ACCOUNT, Some("K"), Some("S")).await),
        ErrorCode::BankSyncBinanceKeyInvalid
    );
    *s.binance.restrictions.lock().unwrap() = Err(BinanceError::Unavailable("timeout".into()));
    assert_eq!(
        code(save(USDT_ACCOUNT, Some("K"), Some("S")).await),
        ErrorCode::BankSyncBinanceUnavailable
    );
    *s.binance.restrictions.lock().unwrap() = Ok(BinanceRestrictions::default());
    // Missing fields and a non-USDT account.
    assert_eq!(
        code(save(USDT_ACCOUNT, None, Some("S")).await),
        ErrorCode::BankSyncFieldRequired
    );
    assert_eq!(
        code(save(USDT_ACCOUNT, Some("K"), None).await),
        ErrorCode::BankSyncFieldRequired
    );
    assert_eq!(
        code(save(VES_BINANCE_ACCOUNT, Some("K"), Some("S")).await),
        ErrorCode::BankSyncFieldInvalid
    );
}

#[tokio::test]
async fn a_binance_run_imports_usdt_rows_and_an_overlapping_run_adds_no_duplicates() {
    let s = sync().await;
    s.configure_binance().await;
    *s.binance.movements.lock().unwrap() =
        Ok(vec![usdt("tx-a", 8, 10_000), usdt("tx-b", 9, -2_500)]);
    // Manual trigger; nothing goes to the queue.
    assert_eq!(s.trigger_and_dispatch(t0()).await, 1);
    assert!(s.publisher.jobs().is_empty());
    let run = s.latest_run().await;
    assert_eq!(run.status, RunStatus::Succeeded);
    assert_eq!(
        (run.rows_total, run.rows_inserted, run.rows_duplicated),
        (2, 2, 0)
    );
    // First sync reads 90 days back.
    assert_eq!(
        s.binance.windows.lock().unwrap()[0],
        (t0() - Duration::days(90), t0())
    );
    let imports = s.statements.imports();
    assert_eq!(imports[0].format, Some(StatementFormat::BinanceApi));
    assert_eq!(imports[0].bank_account_id, USDT_ACCOUNT);

    // Second sync, a day later, overlapping one row and adding one.
    *s.binance.movements.lock().unwrap() = Ok(vec![usdt("tx-b", 9, -2_500), usdt("tx-c", 10, 700)]);
    let later = t0() + Duration::days(1);
    assert_eq!(s.trigger_and_dispatch(later).await, 1);
    let run = s.latest_run().await;
    assert_eq!(run.status, RunStatus::Succeeded);
    assert_eq!(
        (run.rows_total, run.rows_inserted, run.rows_duplicated),
        (2, 1, 1)
    );
    // The window starts a day before the last successful sync.
    assert_eq!(
        s.binance.windows.lock().unwrap()[1].0,
        t0() + Duration::minutes(0) - Duration::days(1)
    );
    // The very same rows again are recognized as an already imported file.
    let even_later = later + Duration::days(1);
    assert_eq!(s.trigger_and_dispatch(even_later).await, 1);
    let run = s.latest_run().await;
    assert_eq!((run.rows_inserted, run.rows_duplicated), (0, 2));
}

#[tokio::test]
async fn a_binance_api_failure_is_recorded_through_the_retry_policy() {
    // No retries: the run fails right away with the Binance reason.
    let s = sync_with(Arc::new(SecretCipher::new(Some([9; 32]))), false, 3, 0).await;
    s.configure_binance().await;
    *s.binance.movements.lock().unwrap() = Err(BinanceError::Unavailable("http 503".into()));
    s.trigger_and_dispatch(t0()).await;
    let run = s.latest_run().await;
    assert_eq!(run.status, RunStatus::Failed);
    assert_eq!(run.error_code.as_deref(), Some("BANK_UNAVAILABLE"));
    assert_eq!(run.error_detail.as_deref(), Some("http 503"));
    assert!(!run.error_detail.unwrap().contains("SECRET-5678"));

    // With retries, a transient failure schedules the next attempt.
    let s = sync().await;
    s.configure_binance().await;
    *s.binance.movements.lock().unwrap() = Err(BinanceError::Unavailable("timeout".into()));
    s.trigger_and_dispatch(t0()).await;
    assert_eq!(s.latest_run().await.status, RunStatus::RetryScheduled);
}

#[tokio::test]
async fn a_rejected_or_no_longer_read_only_key_fails_the_run_and_turns_the_sync_off() {
    for restrictions in [
        Err(BinanceError::KeyInvalid),
        Ok(BinanceRestrictions {
            enable_withdrawals: true,
            ..BinanceRestrictions::default()
        }),
    ] {
        let s = sync().await;
        s.configure_binance().await;
        *s.binance.restrictions.lock().unwrap() = restrictions;
        s.trigger_and_dispatch(t0()).await;
        let run = s.latest_run().await;
        assert_eq!(run.status, RunStatus::Failed);
        assert_eq!(run.error_code.as_deref(), Some("BINANCE_KEY_REJECTED"));
        // The message is the Binance one, not the bank login one.
        assert_eq!(
            run.failure().unwrap().code,
            ErrorCode::BankSyncBinanceRunKeyRejected
        );
        assert!(
            s.binance.windows.lock().unwrap().is_empty(),
            "no history was read"
        );
        let config = s
            .client
            .get_config(&s.w.owner, s.w.owner.id, USDT_ACCOUNT)
            .await
            .unwrap()
            .unwrap()
            .config;
        assert!(!config.enabled);
        assert_eq!(config.disabled_reason, Some(DisableReason::LoginRejected));
    }
}

#[tokio::test]
async fn the_scheduled_cycle_also_runs_binance_configs() {
    let s = sync().await;
    s.configure_binance().await;
    *s.binance.movements.lock().unwrap() = Ok(vec![usdt("tx-a", 8, 10_000)]);
    // 06:00 in Caracas is 10:00 UTC; the schedule claims its cycle then.
    let due = Utc.with_ymd_and_hms(2026, 12, 11, 10, 1, 0).unwrap();
    assert_eq!(s.engine.dispatch_once(due).await.unwrap(), 1);
    assert_eq!(s.latest_run().await.status, RunStatus::Succeeded);
    assert!(s.publisher.jobs().is_empty());
}

#[tokio::test]
async fn a_failed_config_lookup_fails_the_attempt_and_never_publishes_a_job() {
    let s = sync_with(Arc::new(SecretCipher::new(Some([9; 32]))), false, 3, 0).await;
    s.configure_binance().await;
    *s.flaky.fail_next_lookup.lock().unwrap() = true;
    s.trigger_and_dispatch(t0()).await;
    // The provider could not be determined: no worker job (which would carry
    // the credentials) and no Binance call; the attempt is recorded failed.
    assert!(s.publisher.jobs().is_empty());
    assert!(s.binance.windows.lock().unwrap().is_empty());
    let run = s.latest_run().await;
    assert_eq!(run.status, RunStatus::Failed);
    assert_eq!(run.error_code.as_deref(), Some("BANK_UNAVAILABLE"));
}

// ---------------------------------------------------------------------------
// Binance runs leave the dispatcher loop (S25, finding 1)
// ---------------------------------------------------------------------------

const GENEROUS: std::time::Duration = std::time::Duration::from_secs(5);

impl Sync {
    /// Every run of the newest cycle, in creation order.
    async fn cycle_runs(&self) -> Vec<facturas_backend::domain::bank_sync::BankSyncRun> {
        let (cycles, _) = self
            .fake
            .cycles_repository()
            .list_cycles(1, 0)
            .await
            .unwrap();
        self.fake
            .runs_repository()
            .list_runs_for_cycle(cycles[0].id)
            .await
            .unwrap()
    }

    async fn second_binance(&self) {
        self.client
            .save_config(
                &self.w.owner,
                self.w.owner.id,
                SECOND_USDT_ACCOUNT,
                binance_input(Some("KEY-4321"), Some("SECRET-8765")),
            )
            .await
            .unwrap();
    }
}

/// Ticks the way the production loop does, with a bound that fails the test
/// instead of hanging it when the tick waits for a held Binance call.
async fn tick_in_time(s: &Sync, now: DateTime<Utc>, held: &Gate) -> Option<usize> {
    let tick = tokio::time::timeout(GENEROUS, s.engine.dispatch(now)).await;
    if tick.is_err() {
        // Let the abandoned tick finish so the test can end.
        held.release.notify_one();
    }
    tick.ok().map(|result| result.unwrap())
}

#[tokio::test]
async fn a_held_binance_run_does_not_stop_the_dispatcher() {
    let s = sync().await;
    s.configure_binance().await;
    s.configure().await;
    let (held, mut entered) = gate();
    *s.binance.gate.lock().unwrap() = Some(held.clone());
    s.admin.trigger_manual(&s.w.admin, t0()).await.unwrap();

    let started = tick_in_time(&s, t0(), &held).await;
    assert!(
        started.is_some(),
        "the dispatcher waited for a Binance call that has not answered"
    );
    // Both runs of the cycle were started: the bank run was published while
    // the Binance one is still being read.
    assert_eq!(started, Some(2));
    assert_eq!(s.publisher.jobs().len(), 1, "the bank run was published");
    tokio::time::timeout(GENEROUS, entered.recv())
        .await
        .expect("the Binance read started")
        .unwrap();
    let runs = s.cycle_runs().await;
    assert_eq!(runs[0].status, RunStatus::Running);

    held.release.notify_one();
    s.engine.wait_for_binance_runs().await;
    let runs = s.cycle_runs().await;
    assert_eq!(runs[0].status, RunStatus::Succeeded);
    assert_eq!(s.binance.windows.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_binance_run_in_flight_is_never_started_twice() {
    let s = sync().await;
    s.configure_binance().await;
    let (held, mut entered) = gate();
    *s.binance.gate.lock().unwrap() = Some(held.clone());
    *s.binance.movements.lock().unwrap() = Ok(vec![usdt("tx-a", 8, 10_000)]);
    s.admin.trigger_manual(&s.w.admin, t0()).await.unwrap();

    assert_eq!(tick_in_time(&s, t0(), &held).await, Some(1));
    tokio::time::timeout(GENEROUS, entered.recv())
        .await
        .expect("the Binance read started")
        .unwrap();
    // More ticks while it is in flight (the dispatcher polls every 30 s).
    for minutes in 1..=3 {
        let again = tick_in_time(&s, t0() + Duration::minutes(minutes), &held).await;
        assert_eq!(again, Some(0), "nothing is started again");
    }
    assert_eq!(s.binance.windows.lock().unwrap().len(), 1);
    assert_eq!(s.cycle_runs().await[0].attempt, 1);

    held.release.notify_one();
    s.engine.wait_for_binance_runs().await;
    assert_eq!(s.cycle_runs().await[0].status, RunStatus::Succeeded);
    assert_eq!(s.statements.imports().len(), 1, "imported once");
}

#[tokio::test]
async fn binance_runs_are_bounded_and_the_rest_wait_for_the_next_tick() {
    let s = sync_with_limit(
        Arc::new(SecretCipher::new(Some([9; 32]))),
        false,
        3,
        2,
        Some(1),
    )
    .await;
    s.configure_binance().await;
    s.second_binance().await;
    let (held, mut entered) = gate();
    *s.binance.gate.lock().unwrap() = Some(held.clone());
    s.admin.trigger_manual(&s.w.admin, t0()).await.unwrap();

    assert_eq!(tick_in_time(&s, t0(), &held).await, Some(1));
    tokio::time::timeout(GENEROUS, entered.recv())
        .await
        .expect("the first read started")
        .unwrap();
    let runs = s.cycle_runs().await;
    assert_eq!(runs[0].status, RunStatus::Running);
    // Not claimed: it stays queued, its attempt not started, until a slot is free.
    assert_eq!(runs[1].status, RunStatus::Queued);

    held.release.notify_one();
    s.engine.wait_for_binance_runs().await;
    *s.binance.gate.lock().unwrap() = None;
    assert_eq!(s.cycle_runs().await[0].status, RunStatus::Succeeded);
    assert_eq!(
        s.engine
            .dispatch(t0() + Duration::seconds(30))
            .await
            .unwrap(),
        1
    );
    s.engine.wait_for_binance_runs().await;
    let runs = s.cycle_runs().await;
    assert_eq!(runs[1].status, RunStatus::Succeeded);
    assert_eq!(runs[1].attempt, 1, "waiting for a slot used no attempt");
    let cycle = s.fake.cycles_repository().running_cycles().await.unwrap();
    assert!(cycle.is_empty(), "the cycle completed with its last run");
}

#[tokio::test]
async fn a_crashing_binance_read_fails_its_run_and_the_dispatcher_goes_on() {
    let s = sync().await;
    s.configure_binance().await;
    s.configure().await;
    *s.binance.panic_on_read.lock().unwrap() = true;
    s.admin.trigger_manual(&s.w.admin, t0()).await.unwrap();

    assert_eq!(s.engine.dispatch(t0()).await.unwrap(), 2);
    s.engine.wait_for_binance_runs().await;
    let runs = s.cycle_runs().await;
    // A crash is a failed attempt the user sees (not retried by itself: it
    // is a bug, not a bank that was busy).
    assert_eq!(runs[0].status, RunStatus::Failed);
    assert_eq!(runs[0].error_code.as_deref(), Some("EXPORT_FAILED"));
    assert_eq!(s.publisher.jobs().len(), 1);
    // The dispatcher survived: the next tick runs and the cycle completes
    // once the bank run answers.
    assert_eq!(
        s.engine
            .dispatch(t0() + Duration::minutes(1))
            .await
            .unwrap(),
        0
    );
    let bank_run = s.cycle_runs().await.remove(1);
    s.result(
        &bank_run,
        &success_body(RAW, movements()),
        t0() + Duration::minutes(2),
    )
    .await;
    assert!(
        s.fake
            .cycles_repository()
            .running_cycles()
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test(start_paused = true)]
async fn a_binance_read_that_never_answers_is_failed_at_the_run_timeout() {
    let s = sync().await;
    s.configure_binance().await;
    let (held, _entered) = gate();
    *s.binance.gate.lock().unwrap() = Some(held);
    s.admin.trigger_manual(&s.w.admin, t0()).await.unwrap();

    assert_eq!(s.engine.dispatch(t0()).await.unwrap(), 1);
    // Paused time advances by itself once everything is waiting: the task's
    // own deadline (the watchdog's timeout) is reached.
    s.engine.wait_for_binance_runs().await;
    let run = s.cycle_runs().await.remove(0);
    assert_eq!(run.status, RunStatus::RetryScheduled);
    assert_eq!(run.error_code.as_deref(), Some("WORKER_UNRESPONSIVE"));
}

#[tokio::test]
async fn a_binance_run_killed_by_a_shutdown_is_recovered_by_the_watchdog() {
    let s = sync().await;
    s.configure_binance().await;
    let (held, entered) = gate();
    *s.binance.gate.lock().unwrap() = Some(held);
    s.admin.trigger_manual(&s.w.admin, t0()).await.unwrap();
    // A process of its own: its runtime is dropped with the read in flight,
    // which is what the end of the backend does to every background task.
    let engine = s.engine.clone();
    std::thread::spawn(move || {
        let mut entered = entered;
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            assert_eq!(engine.dispatch(t0()).await.unwrap(), 1);
            entered.recv().await.expect("the Binance read started");
        });
        drop(runtime);
    })
    .join()
    .unwrap();
    let run = s.cycle_runs().await.remove(0);
    assert_eq!(run.status, RunStatus::Running, "nobody recorded the end");

    // Not yet stale: nothing to recover.
    assert_eq!(
        s.engine
            .watchdog_once(t0() + Duration::minutes(9))
            .await
            .unwrap(),
        0
    );
    // After the run timeout the watchdog fails it through the retry policy.
    assert_eq!(
        s.engine
            .watchdog_once(t0() + Duration::minutes(11))
            .await
            .unwrap(),
        1
    );
    let run = s.cycle_runs().await.remove(0);
    assert_eq!(run.status, RunStatus::RetryScheduled);
    assert_eq!(run.error_code.as_deref(), Some("WORKER_UNRESPONSIVE"));
    // The slot was released with the dropped task: the retry runs.
    *s.binance.gate.lock().unwrap() = None;
    assert_eq!(
        s.engine
            .dispatch(t0() + Duration::minutes(30))
            .await
            .unwrap(),
        1
    );
    s.engine.wait_for_binance_runs().await;
    assert_eq!(s.cycle_runs().await[0].status, RunStatus::Succeeded);
}

// ---------------------------------------------------------------------------
// The results consumer and a message that can never be processed (S25,
// finding 3). Needs a throwaway Redis: `REDIS_TEST_URL=redis://127.0.0.1:56379`.
// Streams and groups are unique to each test and deleted at its end.
// ---------------------------------------------------------------------------

mod poison {
    use super::*;
    use facturas_backend::infrastructure::bank_sync::crypto::{PayloadCipher, PayloadKind, aad};
    use facturas_backend::infrastructure::bank_sync::redis_queue::{
        MAX_RESULT_DELIVERIES, ResultConsumer,
    };
    use redis::AsyncCommands;
    use redis::aio::ConnectionManager;
    use redis::streams::{StreamPendingCountReply, StreamRangeReply};

    struct Case {
        conn: ConnectionManager,
        client: redis::Client,
        cipher: PayloadCipher,
        results: String,
        group: String,
        dead: String,
    }

    async fn case() -> Option<Case> {
        let Ok(url) = std::env::var("REDIS_TEST_URL") else {
            eprintln!("REDIS_TEST_URL is not set: skipping the Redis queue test");
            return None;
        };
        let unique = Uuid::new_v4().simple().to_string();
        let (client, mut conn) =
            facturas_backend::infrastructure::bank_sync::redis_queue::connect(&url)
                .await
                .unwrap();
        let results = format!("bank-sync:test:{unique}:results");
        let group = format!("test-{unique}");
        let _: () = conn
            .xgroup_create_mkstream(&results, &group, "0")
            .await
            .unwrap();
        Some(Case {
            conn,
            client,
            cipher: PayloadCipher::new(&[0x42; 32]),
            dead: format!("bank-sync:test:{unique}:dead"),
            results,
            group,
        })
    }

    impl Case {
        fn consumer(&self, s: &Sync, name: &str, min_idle_ms: usize) -> ResultConsumer {
            ResultConsumer::new(
                self.client.clone(),
                self.conn.clone(),
                self.cipher.clone(),
                s.engine.clone(),
                name.into(),
            )
            .with_streams(&self.results, &self.group, &self.dead)
            .with_timing(min_idle_ms, 50)
        }

        async fn send(
            &self,
            version: &str,
            run_id: Uuid,
            attempt: &str,
            aad_attempt: i32,
            body: &Value,
        ) -> String {
            let payload = self
                .cipher
                .encrypt(
                    body.to_string().as_bytes(),
                    &aad(PayloadKind::Result, run_id, aad_attempt),
                )
                .unwrap();
            self.add(&[
                ("v", version.to_string()),
                ("runId", run_id.to_string()),
                ("attempt", attempt.to_string()),
                ("payload", payload),
            ])
            .await
        }

        async fn add(&self, fields: &[(&str, String)]) -> String {
            let mut conn = self.conn.clone();
            conn.xadd(&self.results, "*", fields).await.unwrap()
        }

        /// Entries pending in the group and how often the first was delivered.
        async fn pending(&self) -> (usize, usize) {
            let mut conn = self.conn.clone();
            let reply: StreamPendingCountReply = conn
                .xpending_count(&self.results, &self.group, "-", "+", 100)
                .await
                .unwrap();
            (
                reply.ids.len(),
                reply.ids.first().map_or(0, |entry| entry.times_delivered),
            )
        }

        async fn dead_entries(&self) -> Vec<redis::streams::StreamId> {
            let mut conn = self.conn.clone();
            let reply: StreamRangeReply = conn.xrange_all(&self.dead).await.unwrap();
            reply.ids
        }

        async fn clean(&self) {
            let mut conn = self.conn.clone();
            let _: () = conn.del(&[&self.results, &self.dead]).await.unwrap();
        }
    }

    async fn started(s: &Sync) -> facturas_backend::domain::bank_sync::BankSyncRun {
        s.configure().await;
        s.trigger_and_dispatch(t0()).await;
        s.run().await
    }

    #[tokio::test]
    async fn a_result_that_cannot_be_applied_is_attempted_a_bounded_number_of_times_then_dead_lettered()
     {
        let _serial = REDIS_LOCK.lock().await;
        let Some(case) = case().await else { return };
        let s = sync().await;
        let run = started(&s).await;
        *s.flaky.lookups.lock().unwrap() = Lookups::Fail;
        let id = case
            .send(
                "1",
                run.id,
                "1",
                1,
                &failure_body("ACCOUNT_NOT_FOUND", Some("x")),
            )
            .await;
        // Reclaim at once (idle time 0) so the deliveries come one after the other.
        let consumer = case.consumer(&s, "c1", 0);
        for delivery in 1..=MAX_RESULT_DELIVERIES {
            assert_eq!(
                consumer.poll_once().await.unwrap(),
                1,
                "delivery {delivery}"
            );
        }
        assert_eq!(case.pending().await, (1, MAX_RESULT_DELIVERIES));
        assert!(
            case.dead_entries().await.is_empty(),
            "attempts are not spent yet"
        );

        // The database is back by the time the cap is reached: the run the
        // result belonged to is failed on the spot instead of waiting for the watchdog.
        *s.flaky.lookups.lock().unwrap() = Lookups::Pass;
        assert_eq!(consumer.poll_once().await.unwrap(), 1);
        assert_eq!(case.pending().await.0, 0, "acknowledged");
        let dead = case.dead_entries().await;
        assert_eq!(dead.len(), 1, "moved to the dead-letter stream");
        let entry = &dead[0];
        assert_eq!(entry.get::<String>("runId"), Some(run.id.to_string()));
        assert_eq!(entry.get::<String>("originalId"), Some(id));
        assert_eq!(
            entry.get::<String>("deliveries"),
            Some((MAX_RESULT_DELIVERIES + 1).to_string())
        );
        assert!(entry.get::<String>("reason").is_some());
        // The next poll has nothing left to deliver.
        assert_eq!(consumer.poll_once().await.unwrap(), 0);

        let run = s.run().await;
        assert_eq!(run.status, RunStatus::RetryScheduled);
        assert_eq!(run.error_code.as_deref(), Some("WORKER_UNRESPONSIVE"));
        case.clean().await;
    }

    #[tokio::test]
    async fn a_dead_lettered_result_leaves_its_run_to_the_watchdog_when_the_database_is_still_down()
    {
        let _serial = REDIS_LOCK.lock().await;
        let Some(case) = case().await else { return };
        let s = sync().await;
        let run = started(&s).await;
        *s.flaky.lookups.lock().unwrap() = Lookups::Fail;
        case.send(
            "1",
            run.id,
            "1",
            1,
            &failure_body("ACCOUNT_NOT_FOUND", None),
        )
        .await;
        let consumer = case.consumer(&s, "c1", 0);
        for _ in 0..=MAX_RESULT_DELIVERIES {
            assert_eq!(consumer.poll_once().await.unwrap(), 1);
        }
        assert_eq!(case.pending().await.0, 0);
        assert_eq!(case.dead_entries().await.len(), 1);
        assert_eq!(s.run().await.status, RunStatus::Running);
        // What recovers a run with no result: the watchdog, after the run timeout.
        *s.flaky.lookups.lock().unwrap() = Lookups::Pass;
        assert_eq!(
            s.engine
                .watchdog_once(t0() + Duration::minutes(11))
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            s.run().await.error_code.as_deref(),
            Some("WORKER_UNRESPONSIVE")
        );
        case.clean().await;
    }

    #[tokio::test]
    async fn a_result_at_the_cap_whose_run_cannot_be_failed_is_parked_once_and_the_consumer_goes_on()
     {
        let _serial = REDIS_LOCK.lock().await;
        let Some(case) = case().await else { return };
        let s = sync().await;
        s.client
            .save_config(
                &s.w.owner,
                s.w.owner.id,
                OTHER_BANK_ACCOUNT,
                config_input(Some("p4ssw0rd"), Some("azul")),
            )
            .await
            .unwrap();
        started(&s).await;
        let runs = s.cycle_runs().await;
        let poisoned = runs
            .iter()
            .find(|run| run.bank_account_id == OTHER_BANK_ACCOUNT)
            .unwrap();
        let good = runs
            .iter()
            .find(|run| run.bank_account_id == ACCOUNT)
            .unwrap();
        // The database is down for the whole story: applying the result
        // fails, and so does failing its run when the cap is reached.
        *s.flaky.lookups.lock().unwrap() = Lookups::Fail;
        case.send(
            "1",
            poisoned.id,
            "1",
            1,
            &failure_body("ACCOUNT_NOT_FOUND", None),
        )
        .await;
        let consumer = case.consumer(&s, "c1", 0);
        for _ in 0..MAX_RESULT_DELIVERIES {
            assert_eq!(consumer.poll_once().await.unwrap(), 1);
        }
        assert!(case.dead_entries().await.is_empty());
        // The next message arrives behind the exhausted one.
        case.send("1", good.id, "1", 1, &success_body(RAW, movements()))
            .await;
        assert_eq!(consumer.poll_once().await.unwrap(), 2);
        let dead = case.dead_entries().await;
        assert_eq!(dead.len(), 1, "parked once");
        assert_eq!(
            dead[0].get::<String>("runId"),
            Some(poisoned.id.to_string())
        );
        assert_eq!(case.pending().await.0, 0, "acknowledged");
        let runs = s.cycle_runs().await;
        let status_of = |account: i64| {
            runs.iter()
                .find(|run| run.bank_account_id == account)
                .unwrap()
                .status
        };
        assert_eq!(
            status_of(OTHER_BANK_ACCOUNT),
            RunStatus::Running,
            "left to the watchdog"
        );
        assert_eq!(
            status_of(ACCOUNT),
            RunStatus::Succeeded,
            "the next message was applied"
        );
        assert_eq!(
            consumer.poll_once().await.unwrap(),
            0,
            "nothing is parked twice"
        );
        assert_eq!(case.dead_entries().await.len(), 1);
        case.clean().await;
    }

    #[tokio::test]
    async fn a_malformed_result_is_not_retried_and_is_kept_in_the_dead_letter_stream() {
        let _serial = REDIS_LOCK.lock().await;
        let Some(case) = case().await else { return };
        let s = sync().await;
        let run = started(&s).await;
        let body = success_body(RAW, movements());
        case.send("2", run.id, "1", 1, &body).await;
        case.send("1", run.id, "1", 9, &body).await;
        case.add(&[("v", "1".into()), ("runId", "not-a-uuid".into())])
            .await;
        let consumer = case.consumer(&s, "c1", 0);
        assert_eq!(consumer.poll_once().await.unwrap(), 3);
        assert_eq!(
            case.pending().await.0,
            0,
            "acknowledged at the first delivery"
        );
        let dead = case.dead_entries().await;
        assert_eq!(dead.len(), 3);
        for entry in &dead {
            assert!(entry.get::<String>("reason").is_some());
            assert!(entry.get::<String>("originalId").is_some());
        }
        assert_eq!(
            consumer.poll_once().await.unwrap(),
            0,
            "nothing is delivered again"
        );
        assert_eq!(
            s.run().await.status,
            RunStatus::Running,
            "the run is untouched"
        );
        case.clean().await;
    }

    #[tokio::test]
    async fn a_result_that_panics_does_not_stop_the_results_behind_it() {
        let _serial = REDIS_LOCK.lock().await;
        let Some(case) = case().await else { return };
        let s = sync().await;
        s.client
            .save_config(
                &s.w.owner,
                s.w.owner.id,
                OTHER_BANK_ACCOUNT,
                config_input(Some("p4ssw0rd"), Some("azul")),
            )
            .await
            .unwrap();
        let first = started(&s).await;
        let runs = s.cycle_runs().await;
        let (poisoned, good) = (
            runs.iter()
                .find(|run| run.bank_account_id == OTHER_BANK_ACCOUNT)
                .unwrap(),
            runs.iter()
                .find(|run| run.bank_account_id == ACCOUNT)
                .unwrap(),
        );
        let _ = first;
        *s.flaky.lookups.lock().unwrap() = Lookups::Panic;
        case.send(
            "1",
            poisoned.id,
            "1",
            1,
            &failure_body("ACCOUNT_NOT_FOUND", None),
        )
        .await;
        case.send("1", good.id, "1", 1, &success_body(RAW, movements()))
            .await;
        let consumer = std::sync::Arc::new(case.consumer(&s, "c1", 60_000));
        let poll = tokio::spawn({
            let consumer = consumer.clone();
            async move { consumer.poll_once().await }
        })
        .await;
        let handled = poll.expect("a panic while applying one result crashed the whole poll");
        assert_eq!(handled.unwrap(), 2);
        let runs = s.cycle_runs().await;
        let status_of = |account: i64| {
            runs.iter()
                .find(|run| run.bank_account_id == account)
                .unwrap()
                .status
        };
        assert_eq!(
            status_of(ACCOUNT),
            RunStatus::Succeeded,
            "the next result was applied"
        );
        assert_eq!(status_of(OTHER_BANK_ACCOUNT), RunStatus::Running);
        assert_eq!(
            case.pending().await,
            (1, 1),
            "only the poisoned one stays pending"
        );
        case.clean().await;
    }

    #[tokio::test]
    async fn a_result_that_never_finishes_is_given_up_without_stalling_the_stream() {
        let _serial = REDIS_LOCK.lock().await;
        let Some(case) = case().await else { return };
        let s = sync().await;
        s.client
            .save_config(
                &s.w.owner,
                s.w.owner.id,
                OTHER_BANK_ACCOUNT,
                config_input(Some("p4ssw0rd"), Some("azul")),
            )
            .await
            .unwrap();
        started(&s).await;
        let runs = s.cycle_runs().await;
        let stuck = runs
            .iter()
            .find(|run| run.bank_account_id == OTHER_BANK_ACCOUNT)
            .unwrap();
        let good = runs
            .iter()
            .find(|run| run.bank_account_id == ACCOUNT)
            .unwrap();
        *s.flaky.lookups.lock().unwrap() = Lookups::Hang;
        case.send(
            "1",
            stuck.id,
            "1",
            1,
            &failure_body("ACCOUNT_NOT_FOUND", None),
        )
        .await;
        case.send("1", good.id, "1", 1, &success_body(RAW, movements()))
            .await;
        let consumer = case
            .consumer(&s, "c1", 60_000)
            .with_handling_timeout(std::time::Duration::from_millis(300));
        let poll = tokio::time::timeout(GENEROUS, consumer.poll_once()).await;
        assert!(
            poll.is_ok(),
            "one result that never finishes stalled the consumer"
        );
        assert_eq!(poll.unwrap().unwrap(), 2);
        let runs = s.cycle_runs().await;
        assert_eq!(
            runs.iter()
                .find(|run| run.bank_account_id == ACCOUNT)
                .unwrap()
                .status,
            RunStatus::Succeeded
        );
        assert_eq!(case.pending().await, (1, 1));
        case.clean().await;
    }

    #[tokio::test]
    async fn a_failing_result_is_not_delivered_again_before_the_idle_time() {
        let _serial = REDIS_LOCK.lock().await;
        let Some(case) = case().await else { return };
        let s = sync().await;
        let run = started(&s).await;
        *s.flaky.lookups.lock().unwrap() = Lookups::Fail;
        case.send(
            "1",
            run.id,
            "1",
            1,
            &failure_body("ACCOUNT_NOT_FOUND", None),
        )
        .await;
        let consumer = case.consumer(&s, "c1", 60_000);
        assert_eq!(consumer.poll_once().await.unwrap(), 1);
        // A database that stays down does not spin through the attempts: the
        // entry waits for the reclaim idle time between deliveries.
        for _ in 0..5 {
            assert_eq!(consumer.poll_once().await.unwrap(), 0);
        }
        assert_eq!(case.pending().await, (1, 1));
        case.clean().await;
    }
}

#[tokio::test]
async fn a_result_for_a_run_the_watchdog_already_failed_is_ignored() {
    let s = sync().await;
    s.configure().await;
    s.trigger_and_dispatch(t0()).await;
    let run = s.run().await;
    assert_eq!(
        s.engine
            .watchdog_once(t0() + Duration::minutes(11))
            .await
            .unwrap(),
        1
    );
    let late = success_body(RAW, movements());
    assert_eq!(
        s.engine
            .handle_result(
                run.id,
                run.attempt,
                late.to_string().as_bytes(),
                t0() + Duration::minutes(12)
            )
            .await
            .unwrap(),
        ResultDisposition::Ignored
    );
    assert!(s.statements.imports().is_empty());
}
