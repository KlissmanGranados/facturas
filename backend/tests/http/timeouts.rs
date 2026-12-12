//! The upper bound on a request: every route has one, the long routes have
//! their own, and a response that is already streaming is never cut.

use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::{Method, Request, StatusCode};
use axum::routing::get;
use facturas_backend::domain::error::{ErrorCode, Failure};
use facturas_backend::infrastructure::http::routes::{
    ATTACHMENTS, BANK_ACCOUNT_STATEMENTS, BANK_ACCOUNT_SYNC, EXCHANGE_RATE_SUGGESTION, HEALTH,
    INVOICE, INVOICE_EMAIL, INVOICE_PDF, MAIL_SENDER_TEST, MY_EMAIL,
};
use facturas_backend::infrastructure::http::timeout::{
    DEFAULT_REQUEST_TIMEOUT, RequestBounds, bounded,
};
use facturas_backend::infrastructure::postgres::{
    connect, connect_with_statement_timeout, migrate, migrate_database,
};
use sqlx::{Connection, PgConnection};
use tower::ServiceExt;

use super::support::{AppOptions, ScratchDatabase, TEST_DATABASE_URL, app_on_pool};

const API: &str = "/api/v1";

async fn sleeping(millis: u64) -> &'static str {
    tokio::time::sleep(Duration::from_millis(millis)).await;
    "done"
}

fn failure_of(response: &axum::response::Response) -> Option<Failure> {
    response.extensions().get::<Failure>().cloned()
}

async fn get_path(router: &Router, path: &str) -> axum::response::Response {
    router
        .clone()
        .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn an_ordinary_route_that_outlives_the_default_bound_answers_the_timeout() {
    let router = bounded(
        Router::new()
            .route("/slow", get(|| sleeping(600)))
            .route("/quick", get(|| sleeping(0))),
        RequestBounds::new(Duration::from_millis(80)),
    );
    let slow = get_path(&router, "/slow").await;
    assert_eq!(slow.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(failure_of(&slow).unwrap().code, ErrorCode::RequestTimeout);
    let quick = get_path(&router, "/quick").await;
    assert_eq!(quick.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_long_route_is_not_cut_at_the_default_bound_and_is_cut_at_its_own() {
    let router = bounded(
        Router::new()
            .route("/send/{id}", get(|| sleeping(250)))
            .route("/upload", get(|| sleeping(900))),
        RequestBounds::new(Duration::from_millis(60))
            .route("/send/{id}", Duration::from_millis(800))
            .route("/upload", Duration::from_millis(200)),
    );
    let send = get_path(&router, "/send/7").await;
    assert_eq!(
        send.status(),
        StatusCode::OK,
        "past the default, inside its own"
    );
    let upload = get_path(&router, "/upload").await;
    assert_eq!(upload.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(failure_of(&upload).unwrap().code, ErrorCode::RequestTimeout);
}

#[tokio::test]
async fn a_response_that_is_already_streaming_is_not_cut_by_the_bound() {
    let stream = || async {
        let chunks = futures_util::stream::unfold(0u8, |step| async move {
            if step == 5 {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
            Some((
                Ok::<_, std::io::Error>(Bytes::from_static(b"chunk;")),
                step + 1,
            ))
        });
        Body::from_stream(chunks)
    };
    let router = bounded(
        Router::new().route("/download", get(stream)),
        RequestBounds::new(Duration::from_millis(100)),
    );
    let response = get_path(&router, "/download").await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(&body[..], b"chunk;chunk;chunk;chunk;chunk;");
}

#[test]
fn the_table_gives_every_long_route_a_bound_longer_than_what_it_can_legitimately_need() {
    let bounds = RequestBounds::production(DEFAULT_REQUEST_TIMEOUT, Duration::from_secs(8));
    let at = |route: &str| bounds.bound_for(Some(&format!("{API}{route}")));
    assert_eq!(at(HEALTH), DEFAULT_REQUEST_TIMEOUT);
    assert_eq!(at(INVOICE), DEFAULT_REQUEST_TIMEOUT);
    assert_eq!(bounds.bound_for(None), DEFAULT_REQUEST_TIMEOUT);
    // The invoice delivery alone may take 300 seconds (invoice_mail.rs).
    assert!(at(INVOICE_EMAIL) > Duration::from_secs(300));
    assert!(at(MAIL_SENDER_TEST) > DEFAULT_REQUEST_TIMEOUT);
    assert!(at(INVOICE_PDF) > DEFAULT_REQUEST_TIMEOUT);
    assert!(at(ATTACHMENTS) >= Duration::from_secs(600));
    assert!(at(BANK_ACCOUNT_STATEMENTS) >= Duration::from_secs(600));
    // A long route is never shorter than the default an operator chose.
    let generous = RequestBounds::production(Duration::from_secs(900), Duration::from_secs(8));
    assert!(generous.bound_for(Some(&format!("{API}{INVOICE_PDF}"))) >= Duration::from_secs(900));
}

#[tokio::test]
async fn the_real_router_answers_the_localized_timeout_when_a_request_cannot_get_a_connection() {
    let Ok(url) = std::env::var(TEST_DATABASE_URL) else {
        eprintln!("skipping HTTP integration test: {TEST_DATABASE_URL} is not set");
        return;
    };
    let pool = connect(&url, 1).await.expect("test database");
    let held = pool.acquire().await;
    drop(held);
    let app = app_on_pool(
        pool.clone(),
        AppOptions::default(),
        std::sync::Arc::new(facturas_backend::infrastructure::microsoft::UnavailableMicrosoft),
    )
    .await
    .with_bounds(RequestBounds::new(Duration::from_millis(300)));
    let held = pool.acquire().await.expect("the only connection");
    let spanish = app
        .send(
            axum::http::Method::GET,
            "/setup/status",
            None,
            Some("es"),
            None,
        )
        .await;
    let english = app
        .send(
            axum::http::Method::GET,
            "/setup/status",
            None,
            Some("en"),
            None,
        )
        .await;
    drop(held);
    assert_eq!(spanish.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(spanish.code(), "request.timeout");
    assert_eq!(english.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(english.code(), "request.timeout");
    assert!(
        spanish.message().contains("tardó demasiado"),
        "{}",
        spanish.message()
    );
    assert!(
        english.message().contains("took too long"),
        "{}",
        english.message()
    );
    // The bound did not break the app: the same request works once a
    // connection is free again.
    let after = app
        .send(axum::http::Method::GET, "/setup/status", None, None, None)
        .await;
    assert_eq!(after.status, StatusCode::OK);
    app.cleanup().await;
}

/// The method each long route answers to.
fn method_of(pattern: &str) -> Method {
    let route = pattern.strip_prefix(API).unwrap_or(pattern);
    match route {
        r if r == MY_EMAIL || r == BANK_ACCOUNT_SYNC => Method::PUT,
        r if [INVOICE_PDF, EXCHANGE_RATE_SUGGESTION].contains(&r) => Method::GET,
        _ => Method::POST,
    }
}

/// A body that arrives after `delay`, so the handler is held waiting for it.
fn slow_body(delay: Duration) -> Body {
    let chunks = futures_util::stream::once(async move {
        tokio::time::sleep(delay).await;
        Ok::<_, std::io::Error>(Bytes::from_static(b"{}"))
    });
    Body::from_stream(chunks)
}

#[tokio::test]
async fn every_long_route_resolves_through_the_real_router() {
    let Some(url) = database_url() else { return };
    let pool = connect(&url, 1).await.expect("test database");
    let table = RequestBounds::production(Duration::from_millis(100), Duration::from_secs(8));
    let app = app_on_pool(
        pool.clone(),
        AppOptions::default(),
        std::sync::Arc::new(facturas_backend::infrastructure::microsoft::UnavailableMicrosoft),
    )
    .await
    .with_bounds(table.clone());
    let (_, token) = app.admin().await;
    // Held past the default for 400 ms: the pool's only connection is taken
    // (an authenticated handler waits for it) and the body arrives late (the
    // handlers that read one wait for it).
    let hold = |method: Method, path: String| {
        let pool = pool.clone();
        let router = app.router.clone();
        let token = token.clone();
        async move {
            let held = pool.acquire().await.expect("the only connection");
            let release = tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(400)).await;
                drop(held);
            });
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(slow_body(Duration::from_millis(400)))
                .unwrap();
            let started = std::time::Instant::now();
            let response = router.oneshot(request).await.unwrap();
            let took = started.elapsed();
            release.await.unwrap();
            let status = response.status();
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let code = serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .and_then(|json| json["error"]["code"].as_str().map(str::to_string));
            (status, code, took)
        }
    };
    // The control: an ordinary route held the same way is cut at the default.
    let (status, code, _) = hold(Method::GET, format!("{API}/accounts")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(code.as_deref(), Some("request.timeout"));

    let entries: Vec<(String, Duration)> = table
        .overrides()
        .map(|(pattern, bound)| (pattern.to_string(), bound))
        .collect();
    assert!(entries.len() >= 14, "the table lists its long routes");
    for (pattern, bound) in entries {
        let path = pattern.replace("{account_id}", "1").replace(['{', '}'], "");
        let path = regex_free_ids(&path);
        let (status, code, took) = hold(method_of(&pattern), path.clone()).await;
        assert!(
            took >= Duration::from_millis(300),
            "{pattern} was held ({took:?})"
        );
        assert!(bound > Duration::from_millis(100), "{pattern}");
        assert!(
            code.as_deref() != Some("request.timeout"),
            "{pattern} ({path}) was cut at the default: {status}"
        );
    }
    app.cleanup().await;
}

/// Turns the remaining `{name}` segments (braces already dropped) into ids.
fn regex_free_ids(path: &str) -> String {
    path.split('/')
        .map(|segment| match segment {
            "id" | "sender_id" | "reader_id" => "1",
            other => other,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn database_url() -> Option<String> {
    let url = std::env::var(TEST_DATABASE_URL).ok();
    if url.is_none() {
        eprintln!("skipping HTTP integration test: {TEST_DATABASE_URL} is not set");
    }
    url
}

#[tokio::test]
async fn a_statement_over_the_bound_is_cancelled_as_an_internal_error_and_the_connection_survives()
{
    let Some(url) = database_url() else { return };
    let pool = connect_with_statement_timeout(&url, 1, Duration::from_millis(200))
        .await
        .expect("bounded pool");
    let started = std::time::Instant::now();
    let error = sqlx::query("SELECT pg_sleep(5)")
        .execute(&pool)
        .await
        .expect_err("the statement outlives the bound");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "cancelled, not finished"
    );
    let failure = facturas_backend::infrastructure::postgres::errors::failure(error);
    assert_eq!(failure.code, ErrorCode::InternalUnexpected);
    // The only connection of the pool goes back usable, bound included.
    let one: i32 = sqlx::query_scalar("SELECT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(one, 1);
    let bound: String = sqlx::query_scalar("SHOW statement_timeout")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(bound, "200ms");
    pool.close().await;
}

#[tokio::test]
async fn migrations_and_the_rate_cycle_connection_run_without_the_bound() {
    let Some((scratch, pool)) = ScratchDatabase::create().await else {
        eprintln!("skipping HTTP integration test: {TEST_DATABASE_URL} is not set");
        return;
    };
    let url = scratch.url();
    // The control: on the bounded pool a migration statement is cancelled, so
    // running them there would break start-up.
    let tiny = connect_with_statement_timeout(&url, 1, Duration::from_millis(1))
        .await
        .expect("bounded pool");
    assert!(
        migrate(&tiny).await.is_err(),
        "a 1 ms bound must cancel at least one migration statement"
    );
    tiny.close().await;
    // What start-up runs: migrations on a connection that carries no bound.
    migrate_database(&url)
        .await
        .expect("migrations without the bound");
    // The rate cycle opens its own connection from the options of the pool;
    // it must not inherit the bound either (the cycle's lock session lives as
    // long as the cycle does).
    let bounded = connect_with_statement_timeout(&url, 1, Duration::from_millis(200))
        .await
        .expect("bounded pool");
    let options = bounded.connect_options();
    let mut own = PgConnection::connect_with(&options)
        .await
        .expect("own connection");
    let setting: String = sqlx::query_scalar("SHOW statement_timeout")
        .fetch_one(&mut own)
        .await
        .unwrap();
    assert_eq!(setting, "0");
    own.close().await.unwrap();
    bounded.close().await;
    scratch.drop(pool).await;
}

#[tokio::test]
async fn a_silent_mail_host_is_bounded_by_each_caller() {
    let Some(url) = database_url() else { return };
    let pool = connect(&url, 2).await.expect("test database");
    let app = app_on_pool(
        pool,
        AppOptions::default(),
        std::sync::Arc::new(facturas_backend::infrastructure::microsoft::UnavailableMicrosoft),
    )
    .await
    .with_bounds(
        RequestBounds::new(Duration::from_secs(5))
            .route(&format!("{API}{MY_EMAIL}"), Duration::from_millis(300)),
    );
    let (_, admin) = app.admin().await;
    let (_, token) = app.user(&admin, "ivy").await;
    // A code email is sent inside its request, so only the route's bound
    // stops a mail host that accepts and never answers.
    app.mailer.block();
    let started = std::time::Instant::now();
    let reply = app
        .send(
            Method::PUT,
            "/me/email",
            Some(&token),
            None,
            Some(serde_json::json!({ "email": format!("ivy{}@example.com", app.prefix) })),
        )
        .await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.code(), "request.timeout");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    app.mailer.release();
    app.cleanup().await;
}

#[tokio::test]
async fn a_reopened_connection_carries_the_statement_bound() {
    let Some(url) = database_url() else { return };
    let pool = connect_with_statement_timeout(&url, 1, Duration::from_millis(250))
        .await
        .expect("bounded pool");
    let mut first = pool.acquire().await.unwrap();
    let first_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *first)
        .await
        .unwrap();
    // Closed instead of returned: the pool must open a new one.
    first.close_on_drop();
    drop(first);
    let mut second = pool.acquire().await.unwrap();
    let second_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *second)
        .await
        .unwrap();
    assert_ne!(first_pid, second_pid, "a new connection was opened");
    let bound: String = sqlx::query_scalar("SHOW statement_timeout")
        .fetch_one(&mut *second)
        .await
        .unwrap();
    assert_eq!(bound, "250ms");
    drop(second);
    pool.close().await;
}
