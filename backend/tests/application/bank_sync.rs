//! The bank-sync repositories: one contract scenario run against the
//! in-memory fake always and against Postgres when `TEST_DATABASE_URL` is
//! set, plus Postgres-only checks of the constraints behind the contract.

use std::sync::Arc;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use facturas_backend::application::ports::{
    BankSyncConfigRepository, BankSyncCycleRepository, BankSyncRunRepository,
    BankSyncSettingsRepository,
};
use facturas_backend::domain::bank_sync::{
    AttemptStatus, BankSyncSchedule, BankSyncSettingsInput, CycleStatus, CycleTrigger,
    DisableReason, NewBankSyncConfig, RunImport, RunOutcome, RunStatus, SyncFailureCode,
};
use facturas_backend::domain::error::ErrorCode;

use super::fakes::FakeBankSync;

fn at(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, day, hour, minute, 0)
        .unwrap()
}

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

fn schedule(enabled: bool) -> BankSyncSchedule {
    BankSyncSettingsInput {
        enabled,
        frequency: "daily".into(),
        weekday: None,
        day_of_month: None,
        time: "06:00".into(),
        timezone: "America/Caracas".into(),
        lookback_days: 3,
        max_retries: 2,
        retry_delay_minutes: 15,
        suspend_after_failures: 3,
    }
    .prepare()
    .unwrap()
}

fn new_config(enabled: bool) -> NewBankSyncConfig {
    NewBankSyncConfig {
        provider: "banesco".into(),
        credentials_sealed: vec![1, 2, 3],
        account_suffix: "4508".into(),
        enabled,
    }
}

struct Repos {
    settings: Arc<dyn BankSyncSettingsRepository>,
    cycles: Arc<dyn BankSyncCycleRepository>,
    configs: Arc<dyn BankSyncConfigRepository>,
    runs: Arc<dyn BankSyncRunRepository>,
}

/// An owner and three bank accounts they own.
struct Seed {
    admin_id: i64,
    owner_id: i64,
    accounts: [i64; 3],
}

async fn contract(repos: &Repos, seed: &Seed) {
    let Repos {
        settings,
        cycles,
        configs,
        runs,
    } = repos;

    // Settings: defaults, then a save computes the next run.
    let defaults = settings.settings().await.unwrap();
    assert!(!defaults.schedule.enabled());
    assert_eq!(defaults.next_run_at, None);
    assert!(
        cycles
            .claim_scheduled_cycle(at(10, 12, 0))
            .await
            .unwrap()
            .is_none()
    );
    let saved = settings
        .update_settings(&schedule(true), seed.admin_id, at(10, 8, 0))
        .await
        .unwrap();
    // 06:00 in Caracas (UTC-4) is 10:00 UTC.
    assert_eq!(saved.next_run_at, Some(at(10, 10, 0)));
    assert_eq!(saved.updated_by, Some(seed.admin_id));
    assert!(
        cycles
            .claim_scheduled_cycle(at(10, 9, 59))
            .await
            .unwrap()
            .is_none()
    );

    // Configurations: two enabled, one disabled by the client.
    let [a, b, c] = seed.accounts;
    let config_a = configs
        .upsert_config(seed.owner_id, a, &new_config(true), at(10, 8, 0))
        .await
        .unwrap();
    let config_b = configs
        .upsert_config(seed.owner_id, b, &new_config(true), at(10, 8, 0))
        .await
        .unwrap();
    let config_c = configs
        .upsert_config(seed.owner_id, c, &new_config(false), at(10, 8, 0))
        .await
        .unwrap();
    assert!(config_a.enabled && !config_c.enabled);
    assert_eq!(config_c.disabled_reason, None);
    let stored = configs
        .find_stored_config(seed.owner_id, a)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.credentials_sealed, vec![1, 2, 3]);
    assert_eq!(
        configs
            .find_stored_config_by_id(config_a.id)
            .await
            .unwrap()
            .unwrap()
            .config
            .id,
        config_a.id
    );
    // Saving again updates in place.
    let mut changed = new_config(true);
    changed.account_suffix = "9999".into();
    let again = configs
        .upsert_config(seed.owner_id, a, &changed, at(10, 8, 30))
        .await
        .unwrap();
    assert_eq!(
        (again.id, again.account_suffix.as_str()),
        (config_a.id, "9999")
    );
    assert_eq!(configs.list_configs(seed.owner_id).await.unwrap().len(), 3);
    assert_eq!(configs.list_enabled_configs().await.unwrap().len(), 2);

    // The scheduler claims the due run once; a second claim finds a cycle
    // active and the next run already moved on.
    let cycle = cycles
        .claim_scheduled_cycle(at(10, 10, 5))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cycle.trigger, CycleTrigger::Scheduled);
    assert_eq!(cycle.status, CycleStatus::Queued);
    assert!(
        cycles
            .claim_scheduled_cycle(at(10, 10, 6))
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        settings.settings().await.unwrap().next_run_at,
        Some(at(11, 10, 0))
    );
    assert_eq!(cycles.active_cycle().await.unwrap().unwrap().id, cycle.id);

    // S9: a manual trigger while a cycle is active is refused.
    let refused = cycles
        .create_cycle(CycleTrigger::Manual, Some(seed.admin_id), at(10, 10, 7))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::BankSyncAlreadyRunning);

    // Claiming marks it running; the runs are created once per config.
    let running = cycles
        .claim_queued_cycle(at(10, 10, 8))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(running.id, cycle.id);
    assert_eq!(running.status, CycleStatus::Running);
    assert!(
        cycles
            .claim_queued_cycle(at(10, 10, 8))
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(cycles.running_cycles().await.unwrap().len(), 1);
    let (started, created) = cycles
        .start_cycle_runs(cycle.id, at(10, 10, 9))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(started.runs_total, 2);
    assert_eq!(created.len(), 2);
    assert!(
        created
            .iter()
            .all(|run| run.status == RunStatus::Queued && run.attempt == 1)
    );
    let (_, repeated) = cycles
        .start_cycle_runs(cycle.id, at(10, 10, 10))
        .await
        .unwrap()
        .unwrap();
    let mut ids: Vec<_> = created.iter().map(|run| run.id).collect();
    let mut repeated_ids: Vec<_> = repeated.iter().map(|run| run.id).collect();
    ids.sort();
    repeated_ids.sort();
    assert_eq!(ids, repeated_ids);
    let run_a = created
        .iter()
        .find(|run| run.config_id == config_a.id)
        .unwrap()
        .clone();
    let run_b = created
        .iter()
        .find(|run| run.config_id == config_b.id)
        .unwrap()
        .clone();

    // Run A succeeds; the result applies exactly once (C5).
    let begun = runs
        .begin_attempt(run_a.id, at(10, 10, 11), day(7), day(10))
        .await
        .unwrap()
        .unwrap();
    assert_eq!((begun.attempt, begun.status), (1, RunStatus::Running));
    assert_eq!(
        (begun.period_from, begun.period_to),
        (Some(day(7)), Some(day(10)))
    );
    assert!(
        runs.begin_attempt(run_a.id, at(10, 10, 11), day(7), day(10))
            .await
            .unwrap()
            .is_none()
    );
    let import = RunImport {
        rows_total: 5,
        rows_inserted: 4,
        rows_duplicated: 1,
        statement_import_id: None,
        imported_period: Some((day(3), day(9))),
    };
    assert!(
        !runs
            .apply_success(run_a.id, 2, at(10, 10, 12), &import)
            .await
            .unwrap()
    );
    assert!(
        runs.apply_success(run_a.id, 1, at(10, 10, 12), &import)
            .await
            .unwrap()
    );
    assert!(
        !runs
            .apply_success(run_a.id, 1, at(10, 10, 13), &import)
            .await
            .unwrap()
    );
    let done = runs.find_run(run_a.id).await.unwrap().unwrap();
    assert_eq!(
        (
            done.status,
            done.rows_total,
            done.rows_inserted,
            done.rows_duplicated
        ),
        (RunStatus::Succeeded, 5, 4, 1)
    );
    assert_eq!(
        (done.period_from, done.period_to),
        (Some(day(3)), Some(day(9))),
        "the imported range replaces the requested one"
    );
    assert_eq!(done.finished_at, Some(at(10, 10, 12)));
    // A failed attempt after the success is ignored too.
    assert!(
        !runs
            .apply_failure(
                run_a.id,
                1,
                at(10, 10, 14),
                SyncFailureCode::Timeout,
                None,
                &RunOutcome::Failed { disable: None }
            )
            .await
            .unwrap()
    );
    assert!(
        cycles
            .complete_cycle_if_finished(cycle.id, at(10, 10, 15))
            .await
            .unwrap()
            .is_none()
    );

    // Run B: a retryable failure schedules a retry, then a login rejection
    // ends it and disables the account.
    runs.begin_attempt(run_b.id, at(10, 10, 16), day(7), day(10))
        .await
        .unwrap()
        .unwrap();
    assert!(
        runs.apply_failure(
            run_b.id,
            1,
            at(10, 10, 17),
            SyncFailureCode::BankUnavailable,
            Some("503"),
            &RunOutcome::RetryAt(at(10, 10, 32)),
        )
        .await
        .unwrap()
    );
    let waiting = runs.find_run(run_b.id).await.unwrap().unwrap();
    assert_eq!(waiting.status, RunStatus::RetryScheduled);
    assert_eq!(waiting.next_attempt_at, Some(at(10, 10, 32)));
    assert_eq!(waiting.error_code.as_deref(), Some("BANK_UNAVAILABLE"));
    assert_eq!(waiting.finished_at, None);
    // A retry does not touch the failure counter.
    let config_b_now = configs
        .find_config(seed.owner_id, b)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(config_b_now.consecutive_failures, 0);
    assert!(
        runs.list_due_retries(at(10, 10, 31), 10)
            .await
            .unwrap()
            .is_empty()
    );
    let due = runs.list_due_retries(at(10, 10, 32), 10).await.unwrap();
    assert_eq!(
        due.iter().map(|run| run.id).collect::<Vec<_>>(),
        vec![run_b.id]
    );
    let second = runs
        .begin_attempt(run_b.id, at(10, 10, 33), day(7), day(10))
        .await
        .unwrap()
        .unwrap();
    assert_eq!((second.attempt, second.status), (2, RunStatus::Running));
    assert_eq!(second.next_attempt_at, None);
    assert_eq!(
        runs.list_stale_running(at(10, 10, 34)).await.unwrap().len(),
        1
    );
    assert!(
        runs.list_stale_running(at(10, 10, 33))
            .await
            .unwrap()
            .is_empty()
    );
    // A stale attempt number is refused.
    assert!(
        !runs
            .apply_failure(
                run_b.id,
                1,
                at(10, 10, 34),
                SyncFailureCode::LoginRejected,
                None,
                &RunOutcome::Failed {
                    disable: Some(DisableReason::LoginRejected)
                },
            )
            .await
            .unwrap()
    );
    assert!(
        runs.apply_failure(
            run_b.id,
            2,
            at(10, 10, 35),
            SyncFailureCode::LoginRejected,
            Some("Clave incorrecta"),
            &RunOutcome::Failed {
                disable: Some(DisableReason::LoginRejected)
            },
        )
        .await
        .unwrap()
    );
    let failed = runs.find_run(run_b.id).await.unwrap().unwrap();
    assert_eq!(failed.status, RunStatus::Failed);
    assert_eq!(failed.error_detail.as_deref(), Some("Clave incorrecta"));
    let config_b_now = configs
        .find_config(seed.owner_id, b)
        .await
        .unwrap()
        .unwrap();
    assert!(!config_b_now.enabled);
    assert_eq!(
        config_b_now.disabled_reason,
        Some(DisableReason::LoginRejected)
    );
    assert_eq!(config_b_now.consecutive_failures, 1);
    assert_eq!(config_b_now.disabled_at, Some(at(10, 10, 35)));

    // The attempt history is append-only and ordered.
    let attempts = runs.list_run_attempts(run_b.id).await.unwrap();
    assert_eq!(
        attempts
            .iter()
            .map(|entry| (entry.attempt, entry.status, entry.error_code.as_deref()))
            .collect::<Vec<_>>(),
        vec![
            (1, AttemptStatus::Failed, Some("BANK_UNAVAILABLE")),
            (2, AttemptStatus::Failed, Some("LOGIN_REJECTED")),
        ]
    );
    // The batched read returns each run its own attempts, in the same order,
    // refuses another owner's runs, and takes an empty list without a query.
    let batched = runs
        .list_attempts_for_runs(seed.owner_id, &[run_a.id, run_b.id])
        .await
        .unwrap();
    assert_eq!(batched.len(), 2);
    assert_eq!(
        batched[&run_b.id]
            .iter()
            .map(|entry| (entry.run_id, entry.attempt, entry.status))
            .collect::<Vec<_>>(),
        attempts
            .iter()
            .map(|entry| (entry.run_id, entry.attempt, entry.status))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        batched[&run_a.id],
        runs.list_run_attempts(run_a.id).await.unwrap()
    );
    assert!(
        runs.list_attempts_for_runs(seed.admin_id, &[run_a.id, run_b.id])
            .await
            .unwrap()
            .is_empty(),
        "another owner's runs are refused"
    );
    assert!(
        runs.list_attempts_for_runs(seed.owner_id, &[])
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(attempts[0].started_at, at(10, 10, 16));
    assert_eq!(attempts[0].finished_at, at(10, 10, 17));
    let (history, total) = runs
        .list_attempts_for_account(seed.owner_id, b, 1, 0)
        .await
        .unwrap();
    assert_eq!((history.len(), total), (1, 2));
    assert_eq!(history[0].attempt, 2, "newest first");
    let (history, _) = runs
        .list_attempts_for_account(seed.owner_id, a, 10, 0)
        .await
        .unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].status, AttemptStatus::Succeeded);
    assert_eq!(history[0].rows_inserted, 4);

    // The cycle completes once, with counters; a new one can then start.
    let finished = cycles
        .complete_cycle_if_finished(cycle.id, at(10, 10, 36))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(finished.status, CycleStatus::Completed);
    assert_eq!(
        (
            finished.runs_total,
            finished.runs_succeeded,
            finished.runs_failed
        ),
        (2, 1, 1)
    );
    assert_eq!(finished.finished_at, Some(at(10, 10, 36)));
    assert!(
        cycles
            .complete_cycle_if_finished(cycle.id, at(10, 10, 37))
            .await
            .unwrap()
            .is_none()
    );
    assert!(cycles.active_cycle().await.unwrap().is_none());
    let (page, total) = runs
        .list_runs_for_account(seed.owner_id, a, 10, 0)
        .await
        .unwrap();
    assert_eq!((page.len(), total), (1, 1));
    assert_eq!(runs.list_runs_for_cycle(cycle.id).await.unwrap().len(), 2);

    // Re-enabling clears the reason and the counter; a success resets it.
    let reenabled = configs
        .set_config_enabled(seed.owner_id, b, true, at(10, 11, 0))
        .await
        .unwrap()
        .unwrap();
    assert!(reenabled.enabled);
    assert_eq!(
        (reenabled.disabled_reason, reenabled.consecutive_failures),
        (None, 0)
    );
    assert!(
        configs
            .set_config_enabled(seed.owner_id, 999_999, true, at(10, 11, 0))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        configs
            .disable_config(
                config_b.id,
                DisableReason::SuspendedAfterFailures,
                at(10, 11, 1)
            )
            .await
            .unwrap()
    );
    let suspended = configs
        .find_config(seed.owner_id, b)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        suspended.disabled_reason,
        Some(DisableReason::SuspendedAfterFailures)
    );
    assert!(
        configs
            .reset_failures(config_b.id, at(10, 11, 2))
            .await
            .unwrap()
    );
    // Saving the credentials enabled again also clears the suspension.
    let resaved = configs
        .upsert_config(seed.owner_id, b, &new_config(true), at(10, 11, 3))
        .await
        .unwrap();
    assert!(resaved.enabled && resaved.disabled_reason.is_none());

    // A cycle with no enabled configuration completes immediately.
    configs
        .set_config_enabled(seed.owner_id, a, false, at(10, 11, 4))
        .await
        .unwrap();
    configs
        .set_config_enabled(seed.owner_id, b, false, at(10, 11, 4))
        .await
        .unwrap();
    let manual = cycles
        .create_cycle(CycleTrigger::Manual, Some(seed.admin_id), at(10, 12, 0))
        .await
        .unwrap();
    assert_eq!(
        (manual.trigger, manual.triggered_by),
        (CycleTrigger::Manual, Some(seed.admin_id))
    );
    cycles
        .claim_queued_cycle(at(10, 12, 1))
        .await
        .unwrap()
        .unwrap();
    let (empty, no_runs) = cycles
        .start_cycle_runs(manual.id, at(10, 12, 2))
        .await
        .unwrap()
        .unwrap();
    assert!(no_runs.is_empty());
    assert_eq!(
        (empty.status, empty.runs_total),
        (CycleStatus::Completed, 0)
    );
    assert!(
        cycles
            .start_cycle_runs(manual.id, at(10, 12, 3))
            .await
            .unwrap()
            .is_none()
    );
    let (listed, total) = cycles.list_cycles(1, 0).await.unwrap();
    assert_eq!((listed.len(), total), (1, 2));
    assert_eq!(listed[0].id, manual.id, "newest first");
    assert_eq!(
        cycles.find_cycle(cycle.id).await.unwrap().unwrap().status,
        CycleStatus::Completed
    );
}

#[tokio::test]
async fn the_fake_follows_the_contract() {
    let fake = FakeBankSync::default();
    let repos = Repos {
        settings: fake.settings_repository(),
        cycles: fake.cycles_repository(),
        configs: fake.configs_repository(),
        runs: fake.runs_repository(),
    };
    contract(
        &repos,
        &Seed {
            admin_id: 1,
            owner_id: 2,
            accounts: [10, 11, 12],
        },
    )
    .await;
}

mod postgres {
    use facturas_backend::application::ports::BankAccountRepository;
    use facturas_backend::infrastructure::postgres::bank_accounts::PgBankAccountRepository;
    use facturas_backend::infrastructure::postgres::bank_sync::PgBankSyncRepository;
    use facturas_backend::infrastructure::postgres::{connect, migrate};
    use sqlx::PgPool;

    use super::*;

    const TEST_DATABASE_URL: &str = "TEST_DATABASE_URL";

    /// A fresh, migrated database so the one-active-cycle rule never meets
    /// another test's rows. Dropped by the caller.
    async fn fresh_database() -> Option<(PgPool, PgPool, String)> {
        let Ok(url) = std::env::var(TEST_DATABASE_URL) else {
            eprintln!("skipping Postgres bank sync test: {TEST_DATABASE_URL} is not set");
            return None;
        };
        let admin = connect(&url, 2).await.expect("test database");
        let name = format!("banksync_{}", uuid::Uuid::new_v4().simple());
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&admin)
            .await
            .expect("create database");
        let (base, _) = url.rsplit_once('/').expect("database url");
        let pool = connect(&format!("{base}/{name}"), 4)
            .await
            .expect("fresh database");
        migrate(&pool).await.expect("migrations");
        Some((admin, pool, name))
    }

    async fn drop_database(admin: PgPool, pool: PgPool, name: &str) {
        pool.close().await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE {name} WITH (FORCE)"
        )))
        .execute(&admin)
        .await
        .expect("drop database");
    }

    async fn seed(pool: &PgPool) -> Seed {
        let admin_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, display_name, password_hash, role) \
             VALUES ('boss', 'Boss', 'x', 'admin') RETURNING id",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        let owner_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, display_name, password_hash, role) \
             VALUES ('client', 'Client', 'x', 'user') RETURNING id",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        let mut accounts = [0_i64; 3];
        for (index, slot) in accounts.iter_mut().enumerate() {
            *slot = sqlx::query_scalar(
                "INSERT INTO bank_accounts (owner_id, bank_code, alias, account_mask) \
                 VALUES ($1, '0134', $2, '****4508') RETURNING id",
            )
            .bind(owner_id)
            .bind(format!("account {index}"))
            .fetch_one(pool)
            .await
            .unwrap();
        }
        Seed {
            admin_id,
            owner_id,
            accounts,
        }
    }

    fn repos(pool: &PgPool) -> Repos {
        let repo = Arc::new(PgBankSyncRepository::new(pool.clone()));
        Repos {
            settings: repo.clone(),
            cycles: repo.clone(),
            configs: repo.clone(),
            runs: repo,
        }
    }

    #[tokio::test]
    async fn postgres_follows_the_contract() {
        let Some((admin, pool, name)) = fresh_database().await else {
            return;
        };
        let seed = seed(&pool).await;
        contract(&repos(&pool), &seed).await;
        drop_database(admin, pool, &name).await;
    }

    #[tokio::test]
    async fn the_index_blocks_a_second_active_cycle_even_under_a_race() {
        let Some((admin, pool, name)) = fresh_database().await else {
            return;
        };
        let seed = seed(&pool).await;
        let repo = Arc::new(PgBankSyncRepository::new(pool.clone()));
        let now = at(10, 12, 0);
        let attempts = (0..8).map(|_| {
            let repo = repo.clone();
            tokio::spawn(async move {
                repo.create_cycle(CycleTrigger::Manual, Some(seed.admin_id), now)
                    .await
            })
        });
        let mut created = 0;
        for attempt in attempts {
            match attempt.await.unwrap() {
                Ok(_) => created += 1,
                Err(failure) => assert_eq!(failure.code, ErrorCode::BankSyncAlreadyRunning),
            }
        }
        assert_eq!(created, 1);
        // The raw table refuses it as well.
        let raw = sqlx::query(
            "INSERT INTO bank_sync_cycles (trigger, status) VALUES ('manual', 'running')",
        )
        .execute(&pool)
        .await;
        assert!(raw.is_err());
        drop_database(admin, pool, &name).await;
    }

    #[tokio::test]
    async fn a_cycle_and_a_configuration_have_one_run_and_the_guard_applies_once() {
        let Some((admin, pool, name)) = fresh_database().await else {
            return;
        };
        let seed = seed(&pool).await;
        let repos = repos(&pool);
        let config = repos
            .configs
            .upsert_config(
                seed.owner_id,
                seed.accounts[0],
                &new_config(true),
                at(10, 8, 0),
            )
            .await
            .unwrap();
        let cycle = repos
            .cycles
            .create_cycle(CycleTrigger::Manual, None, at(10, 8, 1))
            .await
            .unwrap();
        let duplicate = |cycle_id: i64| {
            sqlx::query(
                "INSERT INTO bank_sync_runs (cycle_id, config_id, owner_id, bank_account_id) \
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(cycle_id)
            .bind(config.id)
            .bind(seed.owner_id)
            .bind(seed.accounts[0])
            .execute(&pool)
        };
        duplicate(cycle.id).await.unwrap();
        let error = duplicate(cycle.id).await.unwrap_err();
        assert!(
            error
                .as_database_error()
                .is_some_and(|db| db.is_unique_violation()
                    && db.constraint() == Some("bank_sync_runs_cycle_config_key"))
        );
        let run_id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM bank_sync_runs")
            .fetch_one(&pool)
            .await
            .unwrap();
        repos
            .runs
            .begin_attempt(run_id, at(10, 8, 2), day(7), day(10))
            .await
            .unwrap()
            .unwrap();
        // Two racing deliveries of the same result: exactly one applies.
        let results = futures_util::future::join_all((0..6).map(|_| {
            let runs = repos.runs.clone();
            async move {
                runs.apply_success(run_id, 1, at(10, 8, 3), &RunImport::default())
                    .await
                    .unwrap()
            }
        }))
        .await;
        assert_eq!(results.iter().filter(|applied| **applied).count(), 1);
        let attempts: i64 = sqlx::query_scalar("SELECT count(*) FROM bank_sync_run_attempts")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(attempts, 1);
        drop_database(admin, pool, &name).await;
    }

    #[tokio::test]
    async fn accounts_with_run_history_cannot_be_deleted_but_a_bare_configuration_cascades() {
        let Some((admin, pool, name)) = fresh_database().await else {
            return;
        };
        let seed = seed(&pool).await;
        let repos = repos(&pool);
        let accounts = PgBankAccountRepository::new(pool.clone());
        let [with_history, bare, _] = seed.accounts;
        for account in [with_history, bare] {
            repos
                .configs
                .upsert_config(seed.owner_id, account, &new_config(true), at(10, 8, 0))
                .await
                .unwrap();
        }
        repos
            .cycles
            .create_cycle(CycleTrigger::Manual, None, at(10, 8, 1))
            .await
            .unwrap();
        repos
            .cycles
            .claim_queued_cycle(at(10, 8, 2))
            .await
            .unwrap()
            .unwrap();
        let cycle = repos.cycles.active_cycle().await.unwrap().unwrap();
        repos
            .cycles
            .start_cycle_runs(cycle.id, at(10, 8, 3))
            .await
            .unwrap();
        let failure = accounts
            .delete(seed.owner_id, with_history)
            .await
            .unwrap_err();
        assert_eq!(failure.code, ErrorCode::BankAccountInUse);
        // Even the account whose config has runs of its own cycle is
        // protected; with no history left, the config would just cascade.
        sqlx::query("DELETE FROM bank_sync_runs WHERE bank_account_id = $1")
            .bind(bare)
            .execute(&pool)
            .await
            .unwrap();
        assert!(accounts.delete(seed.owner_id, bare).await.unwrap());
        assert!(
            repos
                .configs
                .find_config(seed.owner_id, bare)
                .await
                .unwrap()
                .is_none()
        );
        drop_database(admin, pool, &name).await;
    }

    #[tokio::test]
    async fn a_configuration_cannot_point_at_another_owners_account() {
        let Some((admin, pool, name)) = fresh_database().await else {
            return;
        };
        let seed = seed(&pool).await;
        let repos = repos(&pool);
        let result = repos
            .configs
            .upsert_config(
                seed.admin_id,
                seed.accounts[0],
                &new_config(true),
                at(10, 8, 0),
            )
            .await;
        assert!(result.is_err());
        drop_database(admin, pool, &name).await;
    }
}
