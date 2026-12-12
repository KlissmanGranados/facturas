//! Background work against PostgreSQL: the dead-row purge and the lifetime of
//! the rate-refresh advisory lock.

use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use facturas_backend::application::maintenance::{
    CHALLENGE_RETENTION, MaintenanceService, SESSION_RETENTION,
};
use facturas_backend::application::ports::MaintenanceStore;
use facturas_backend::domain::exchange_rate::CurrencyPair;
use facturas_backend::infrastructure::exchange_rates::SystemClock;
use facturas_backend::infrastructure::exchange_rates::job::{REFRESH_LOCK_KEY, run_cycle};
use facturas_backend::infrastructure::maintenance::PgMaintenanceStore;
use sqlx::{Connection, PgConnection, PgPool};
use uuid::Uuid;

use facturas_backend::infrastructure::microsoft::UnavailableMicrosoft;

use axum::http::{Method, StatusCode};
use serde_json::json;

use super::support::{
    AppOptions, EXCHANGE_RATES, PASSWORD, ScratchDatabase, TestApp, app, app_on_pool,
};

fn service(pool: &PgPool) -> MaintenanceService {
    MaintenanceService::new(
        Arc::new(PgMaintenanceStore::new(pool.clone())),
        Arc::new(SystemClock),
    )
}

/// Inserts a session of `user_id` with the given absolute expiry and
/// revocation, `label` marking the row.
async fn session(
    pool: &PgPool,
    user_id: i64,
    label: &str,
    expires_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO auth_sessions (user_id, refresh_token_hash, expires_at, revoked_at, client_label) \
         VALUES ($1, 'hash', $2, $3, $4) RETURNING id",
    )
    .bind(user_id)
    .bind(expires_at)
    .bind(revoked_at)
    .bind(label)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn session_exists(pool: &PgPool, id: i64) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM auth_sessions WHERE id = $1)")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn challenge(pool: &PgPool, expires_at: DateTime<Utc>) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO webauthn_challenges (id, kind, state, expires_at) \
         VALUES ($1, 'authentication', '{}'::jsonb, $2)",
    )
    .bind(id)
    .bind(expires_at)
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn challenge_exists(pool: &PgPool, id: Uuid) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM webauthn_challenges WHERE id = $1)")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_purge_deletes_only_sessions_that_can_never_be_used_again() {
    let Some(app) = app().await else { return };
    let (admin, _) = app.admin().await;
    let now = Utc::now();
    let day = Duration::days(1);
    let label = app.username("purge");
    let past = SESSION_RETENTION + day;
    let revoked_long_ago = session(&app.pool, admin.id, &label, now + day, Some(now - past)).await;
    let lifetime_ended_long_ago = session(&app.pool, admin.id, &label, now - past, None).await;
    let revoked_recently = session(
        &app.pool,
        admin.id,
        &label,
        now + day,
        Some(now - (SESSION_RETENTION - day)),
    )
    .await;
    let ended_recently = session(
        &app.pool,
        admin.id,
        &label,
        now - (SESSION_RETENTION - day),
        None,
    )
    .await;
    // Its access token is long expired, but the refresh window is still open.
    let refreshable = session(&app.pool, admin.id, &label, now + Duration::days(20), None).await;
    let active = session(&app.pool, admin.id, &label, now + Duration::days(30), None).await;

    service(&app.pool).purge_once().await.unwrap();

    assert!(!session_exists(&app.pool, revoked_long_ago).await);
    assert!(!session_exists(&app.pool, lifetime_ended_long_ago).await);
    assert!(session_exists(&app.pool, revoked_recently).await);
    assert!(session_exists(&app.pool, ended_recently).await);
    assert!(session_exists(&app.pool, refreshable).await);
    assert!(session_exists(&app.pool, active).await);
    app.cleanup().await;
}

#[tokio::test]
async fn the_purge_deletes_challenges_that_expired_more_than_a_day_ago() {
    let Some(app) = app().await else { return };
    let now = Utc::now();
    let old = challenge(&app.pool, now - (CHALLENGE_RETENTION + Duration::days(1))).await;
    let recent = challenge(&app.pool, now - Duration::hours(1)).await;
    let live = challenge(&app.pool, now + Duration::minutes(5)).await;

    service(&app.pool).purge_once().await.unwrap();

    assert!(!challenge_exists(&app.pool, old).await);
    assert!(challenge_exists(&app.pool, recent).await);
    assert!(challenge_exists(&app.pool, live).await);
    app.cleanup().await;
}

#[tokio::test]
async fn two_purges_at_the_same_moment_both_succeed_and_delete_each_row_once() {
    // A database of its own: the other purge tests run `purge_once` on the
    // shared one at the same time and would delete these rows behind this
    // test's counters.
    let Some((scratch, pool)) = ScratchDatabase::create().await else {
        return;
    };
    let app = app_on_pool(pool, AppOptions::default(), Arc::new(UnavailableMicrosoft)).await;
    let (admin, _) = app.admin().await;
    let ended = Utc::now() - (SESSION_RETENTION + Duration::days(2));
    let label = app.username("race");
    for _ in 0..60 {
        session(&app.pool, admin.id, &label, ended, None).await;
        challenge(&app.pool, ended).await;
    }
    let cutoff = Utc::now() - SESSION_RETENTION;
    let challenge_cutoff = Utc::now() - CHALLENGE_RETENTION;
    let run = |pool: PgPool| async move {
        let store = PgMaintenanceStore::new(pool);
        let (mut sessions, mut challenges) = (0, 0);
        // Small batches so the two runs interleave on the same rows.
        loop {
            let removed = store.purge_sessions(cutoff, 7).await.unwrap();
            sessions += removed;
            if removed < 7 {
                break;
            }
        }
        loop {
            let removed = store.purge_challenges(challenge_cutoff, 7).await.unwrap();
            challenges += removed;
            if removed < 7 {
                break;
            }
        }
        (sessions, challenges)
    };
    let (first, second) = tokio::join!(
        tokio::spawn(run(app.pool.clone())),
        tokio::spawn(run(app.pool.clone()))
    );
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_eq!(first.0 + second.0, 60, "each session removed exactly once");
    assert_eq!(
        first.1 + second.1,
        60,
        "each challenge removed exactly once"
    );
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM auth_sessions WHERE client_label = $1")
            .bind(&label)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(left, 0);
    let pool = app.pool.clone();
    app.cleanup().await;
    scratch.drop(pool).await;
}

/// A session of its own (not one of the pool), like another replica's.
async fn other_replica(app: &TestApp) -> PgConnection {
    PgConnection::connect_with(&app.pool.connect_options())
        .await
        .unwrap()
}

async fn try_lock(connection: &mut PgConnection) -> bool {
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(REFRESH_LOCK_KEY)
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    if locked {
        sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(REFRESH_LOCK_KEY)
            .execute(&mut *connection)
            .await
            .unwrap();
    }
    locked
}

/// Whether another session can take the lock within a few seconds (a
/// closed session is noticed by the server a moment later).
async fn lock_becomes_free(app: &TestApp) -> bool {
    let mut other = other_replica(app).await;
    for _ in 0..50 {
        if try_lock(&mut other).await {
            return true;
        }
        tokio::time::sleep(StdDuration::from_millis(100)).await;
    }
    false
}

fn usd_ves() -> Vec<CurrencyPair> {
    vec![CurrencyPair::parse("USD", "VES").unwrap()]
}

#[tokio::test]
async fn a_rate_cycle_that_panics_does_not_keep_the_advisory_lock() {
    let Some(app) = app().await else { return };
    let _guard = EXCHANGE_RATES.lock().await;
    app.bcv
        .panics
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let (pool, services, pairs) = (app.pool.clone(), app.services.clone(), usd_ves());
    let crashed = tokio::spawn(async move { run_cycle(&pool, &services, &pairs).await }).await;
    assert!(crashed.is_err(), "the cycle panicked");
    assert!(
        lock_becomes_free(&app).await,
        "another replica can refresh after the crash"
    );
    // And the pool still works for a normal cycle afterwards.
    app.bcv
        .panics
        .store(false, std::sync::atomic::Ordering::SeqCst);
    app.bcv.answer(Ok(36.5));
    assert!(
        run_cycle(&app.pool, &app.services, &usd_ves())
            .await
            .is_some()
    );
    app.cleanup().await;
}

#[tokio::test]
async fn a_dropped_rate_cycle_does_not_keep_the_advisory_lock() {
    let Some(app) = app().await else { return };
    let _guard = EXCHANGE_RATES.lock().await;
    let gate = app.bcv.hold_fetches();
    let (pool, services, pairs) = (app.pool.clone(), app.services.clone(), usd_ves());
    let cycle = tokio::spawn(async move { run_cycle(&pool, &services, &pairs).await });
    gate.entered.notified().await;
    cycle.abort();
    let _ = cycle.await;
    assert!(lock_becomes_free(&app).await);
    app.cleanup().await;
}

#[tokio::test]
async fn a_rate_cycle_holds_the_lock_while_it_runs_and_releases_it_after() {
    let Some(app) = app().await else { return };
    let _guard = EXCHANGE_RATES.lock().await;
    app.bcv.answer(Ok(36.5));
    let gate = app.bcv.hold_fetches();
    let (pool, services, pairs) = (app.pool.clone(), app.services.clone(), usd_ves());
    let first = tokio::spawn(async move { run_cycle(&pool, &services, &pairs).await });
    gate.entered.notified().await;
    // The second replica is refused while the first one fetches.
    let mut other = other_replica(&app).await;
    assert!(!try_lock(&mut other).await);
    let calls = app.bcv.calls();
    assert!(
        run_cycle(&app.pool, &app.services, &usd_ves())
            .await
            .is_none()
    );
    assert_eq!(app.bcv.calls(), calls, "the refused cycle fetched nothing");
    gate.release.notify_one();
    assert!(first.await.unwrap().is_some());
    // A finished cycle leaves the lock free at once, no waiting for a close.
    assert!(try_lock(&mut other).await);
    app.cleanup().await;
}

#[tokio::test]
async fn a_purged_session_token_gets_the_same_answer_as_an_expired_one() {
    // A database of its own: another test's `purge_once` would delete this
    // expired session before the "before" answers are taken.
    let Some((scratch, pool)) = ScratchDatabase::create().await else {
        return;
    };
    let app = app_on_pool(pool, AppOptions::default(), Arc::new(UnavailableMicrosoft)).await;
    let (admin, _) = app.admin().await;
    let login = app.login_reply(&admin.username, PASSWORD).await;
    let body = login.json();
    let token = body["token"].as_str().unwrap().to_string();
    let refresh = body["refresh_token"].as_str().unwrap().to_string();
    let id: i64 = sqlx::query_scalar(
        "UPDATE auth_sessions SET expires_at = now() - interval '40 days' \
         WHERE id = (SELECT max(id) FROM auth_sessions WHERE user_id = $1) RETURNING id",
    )
    .bind(admin.id)
    .fetch_one(&app.pool)
    .await
    .unwrap();

    let before = ask(&app, &token, &refresh).await;
    assert_eq!(
        before.0,
        (StatusCode::UNAUTHORIZED, "auth.token_invalid".into())
    );
    assert!(session_exists(&app.pool, id).await);

    service(&app.pool).purge_once().await.unwrap();

    assert!(!session_exists(&app.pool, id).await, "the row was purged");
    assert_eq!(ask(&app, &token, &refresh).await, before);
    let pool = app.pool.clone();
    app.cleanup().await;
    scratch.drop(pool).await;
}

#[tokio::test]
async fn the_purge_leaves_a_session_with_a_future_expiry_even_if_last_used_long_ago() {
    let Some(app) = app().await else { return };
    let (admin, _) = app.admin().await;
    let label = app.username("idle");
    let id = session(
        &app.pool,
        admin.id,
        &label,
        Utc::now() + Duration::days(5),
        None,
    )
    .await;
    sqlx::query("UPDATE auth_sessions SET last_used_at = now() - interval '60 days' WHERE id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .unwrap();

    service(&app.pool).purge_once().await.unwrap();

    assert!(session_exists(&app.pool, id).await);
    app.cleanup().await;
}

/// What the three session endpoints answer for this token pair.
type Answers = ((StatusCode, String), (StatusCode, String), StatusCode);

async fn ask(app: &TestApp, token: &str, refresh: &str) -> Answers {
    let me = app.send(Method::GET, "/me", Some(token), None, None).await;
    let refreshed = app
        .send(
            Method::POST,
            "/auth/refresh",
            Some(token),
            None,
            Some(json!({ "refresh_token": refresh })),
        )
        .await;
    let out = app
        .send(Method::POST, "/auth/logout", Some(token), None, None)
        .await;
    (
        (me.status, me.code()),
        (refreshed.status, refreshed.code()),
        out.status,
    )
}
