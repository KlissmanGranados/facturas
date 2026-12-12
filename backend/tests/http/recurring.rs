use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use std::sync::Arc;

use facturas_backend::infrastructure::microsoft::UnavailableMicrosoft;

use super::support::{AppOptions, ScratchDatabase, TestApp, app, app_on_pool};
use crate::{client_body, invoice_body, owner_with_client};

pub(super) struct Setup {
    pub(super) admin_token: String,
    pub(super) id: i64,
    pub(super) token: String,
    pub(super) client_id: i64,
}

pub(super) async fn setup(app: &TestApp) -> Setup {
    let (_, admin_token) = app.admin().await;
    let (id, token, client_id) = owner_with_client(app, &admin_token, "owner").await;
    Setup {
        admin_token,
        id,
        token,
        client_id,
    }
}

fn body(client_id: i64) -> Value {
    json!({
        "client_id": client_id, "name": "Monthly retainer", "notes": "Thanks",
        "currency_code": "USD", "currency_symbol": "$",
        "rate_currency_code": "VES", "rate_currency_symbol": "Bs",
        "items": [ { "description": "Service", "quantity": 2.0, "unit_price": 50.0 } ],
        "taxes": [ { "tax_id": null, "name": "IVA", "rate": 16.0 } ],
        "frequency": "monthly", "day_of_month": 31, "time": "08:00",
        "timezone": "America/Caracas", "start_date": "2026-01-01"
    })
}

pub(super) fn base(s: &Setup) -> String {
    format!("/accounts/{}/recurring-invoices", s.id)
}

pub(super) async fn create(app: &TestApp, s: &Setup, payload: Value) -> Value {
    let reply = app
        .send(Method::POST, &base(s), Some(&s.token), None, Some(payload))
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()
}

pub(super) async fn set_billing(app: &TestApp, s: &Setup, email: &str) {
    let mut payload = client_body("Acme", "j-123");
    payload["billing_email"] = json!(email);
    let reply = app
        .send(
            Method::PUT,
            &format!("/accounts/{}/clients/{}", s.id, s.client_id),
            Some(&s.token),
            None,
            Some(payload),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
}

pub(super) async fn reader(app: &TestApp, s: &Setup) -> String {
    let (_, token) = app.user(&s.admin_token, "reader").await;
    let grant = app
        .send(
            Method::POST,
            "/me/grants",
            Some(&s.token),
            None,
            Some(json!({ "username": app.username("reader") })),
        )
        .await;
    assert!(grant.status.is_success(), "{:?}", grant.json());
    token
}

#[tokio::test]
async fn create_defaults_to_active_without_auto_send_and_schedules_the_next_run() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let created = create(&app, &s, body(s.client_id)).await;
    assert_eq!(created["active"], true);
    assert_eq!(created["auto_send"], false);
    assert_eq!(created["frequency"], "monthly");
    assert_eq!(created["day_of_month"], 31);
    assert_eq!(created["weekday"], Value::Null);
    assert_eq!(created["time"], "08:00");
    assert_eq!(created["currency_code"], "USD");
    assert_eq!(created["items"][0]["description"], "Service");
    assert_eq!(created["end_date"], Value::Null);
    assert!(created["next_run_at"].is_string(), "{created}");
    assert_eq!(created["last_run_at"], Value::Null);
    // No exchange rate is stored with the template.
    assert!(created.get("exchange_rate").is_none());
}

#[tokio::test]
async fn crud_and_the_client_filter() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let created = create(&app, &s, body(s.client_id)).await;
    let id = created["id"].as_i64().unwrap();
    let path = format!("{}/{id}", base(&s));

    let got = app
        .send(Method::GET, &path, Some(&s.token), None, None)
        .await;
    assert_eq!(got.status, StatusCode::OK);
    assert_eq!(got.json(), created);

    let other_client = app
        .send(
            Method::POST,
            &format!("/accounts/{}/clients", s.id),
            Some(&s.token),
            None,
            Some(client_body("Other", "j-999")),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    create(&app, &s, body(other_client)).await;
    let all = app
        .send(Method::GET, &base(&s), Some(&s.token), None, None)
        .await;
    assert_eq!(all.json().as_array().unwrap().len(), 2);
    let filtered = app
        .send(
            Method::GET,
            &format!("{}?client_id={}", base(&s), s.client_id),
            Some(&s.token),
            None,
            None,
        )
        .await;
    let filtered = filtered.json();
    assert_eq!(filtered.as_array().unwrap().len(), 1);
    assert_eq!(filtered[0]["id"], id);

    let mut edited = body(s.client_id);
    edited["name"] = json!("Renamed");
    edited["weekday"] = json!("monday");
    edited["frequency"] = json!("weekly");
    let updated = app
        .send(Method::PUT, &path, Some(&s.token), None, Some(edited))
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    assert_eq!(updated.json()["name"], "Renamed");
    assert_eq!(updated.json()["frequency"], "weekly");
    assert_eq!(updated.json()["weekday"], "monday");
    assert_eq!(updated.json()["day_of_month"], Value::Null);

    let deleted = app
        .send(Method::DELETE, &path, Some(&s.token), None, None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let missing = app
        .send(Method::GET, &path, Some(&s.token), None, None)
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.code(), "recurring.not_found");
}

#[tokio::test]
async fn changing_only_the_notes_keeps_the_next_run_but_changing_the_time_moves_it() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let created = create(&app, &s, body(s.client_id)).await;
    let path = format!("{}/{}", base(&s), created["id"]);
    let mut edited = body(s.client_id);
    edited["notes"] = json!("Only the notes changed");
    let same = app
        .send(
            Method::PUT,
            &path,
            Some(&s.token),
            None,
            Some(edited.clone()),
        )
        .await;
    assert_eq!(same.json()["next_run_at"], created["next_run_at"]);
    edited["time"] = json!("09:30");
    let moved = app
        .send(Method::PUT, &path, Some(&s.token), None, Some(edited))
        .await;
    assert_ne!(moved.json()["next_run_at"], created["next_run_at"]);
}

#[tokio::test]
async fn pausing_clears_the_next_run_and_resuming_schedules_it_again() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let created = create(&app, &s, body(s.client_id)).await;
    let path = format!("{}/{}/active", base(&s), created["id"]);
    let paused = app
        .send(
            Method::PUT,
            &path,
            Some(&s.token),
            None,
            Some(json!({ "active": false })),
        )
        .await;
    assert_eq!(paused.status, StatusCode::OK, "{:?}", paused.json());
    assert_eq!(paused.json()["active"], false);
    assert_eq!(paused.json()["next_run_at"], Value::Null);
    let resumed = app
        .send(
            Method::PUT,
            &path,
            Some(&s.token),
            None,
            Some(json!({ "active": true })),
        )
        .await;
    assert_eq!(resumed.json()["active"], true);
    assert!(resumed.json()["next_run_at"].is_string());

    // Created paused: no next run either.
    let mut inactive = body(s.client_id);
    inactive["active"] = json!(false);
    let created = create(&app, &s, inactive).await;
    assert_eq!(created["active"], false);
    assert_eq!(created["next_run_at"], Value::Null);
}

#[tokio::test]
async fn a_template_that_already_ended_has_no_next_run() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let mut ended = body(s.client_id);
    ended["end_date"] = json!("2026-02-01");
    let created = create(&app, &s, ended).await;
    assert_eq!(created["end_date"], "2026-02-01");
    assert_eq!(created["next_run_at"], Value::Null);
}

#[tokio::test]
async fn auto_send_needs_the_client_billing_email() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let mut wanted = body(s.client_id);
    wanted["auto_send"] = json!(true);
    let refused = app
        .send(
            Method::POST,
            &base(&s),
            Some(&s.token),
            Some("en"),
            Some(wanted.clone()),
        )
        .await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.code(), "recurring.billing_email_missing");
    assert!(refused.message().contains("Acme"), "{}", refused.message());
    let spanish = app
        .send(
            Method::POST,
            &base(&s),
            Some(&s.token),
            Some("es"),
            Some(wanted.clone()),
        )
        .await;
    assert!(spanish.message().contains("correo de facturación"));

    // The flag endpoint holds the same rule.
    let created = create(&app, &s, body(s.client_id)).await;
    let flag = format!("{}/{}/auto-send", base(&s), created["id"]);
    let refused = app
        .send(
            Method::PUT,
            &flag,
            Some(&s.token),
            None,
            Some(json!({ "auto_send": true })),
        )
        .await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.code(), "recurring.billing_email_missing");

    set_billing(&app, &s, "billing@acme.test").await;
    let enabled = app
        .send(
            Method::PUT,
            &flag,
            Some(&s.token),
            None,
            Some(json!({ "auto_send": true })),
        )
        .await;
    assert_eq!(enabled.status, StatusCode::OK, "{:?}", enabled.json());
    assert_eq!(enabled.json()["auto_send"], true);
    let created = create(&app, &s, wanted).await;
    assert_eq!(created["auto_send"], true);
    // Turning it off needs no billing email.
    set_billing(&app, &s, "").await;
    let disabled = app
        .send(
            Method::PUT,
            &flag,
            Some(&s.token),
            None,
            Some(json!({ "auto_send": false })),
        )
        .await;
    assert_eq!(disabled.json()["auto_send"], false);
}

#[tokio::test]
async fn the_content_follows_the_invoice_rules() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let rejected = |payload: Value| {
        let app = &app;
        let s = &s;
        async move {
            let reply = app
                .send(Method::POST, &base(s), Some(&s.token), None, Some(payload))
                .await;
            assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
            reply.code()
        }
    };
    let mut empty = body(s.client_id);
    empty["items"] = json!([]);
    assert_eq!(rejected(empty).await, "invoice.items_required");
    let mut foreign = body(s.client_id + 1000);
    foreign["name"] = json!("x");
    assert_eq!(rejected(foreign).await, "invoice.client_invalid");
    let mut bad_tax = body(s.client_id);
    bad_tax["taxes"] = json!([{ "tax_id": null, "name": "IVA", "rate": 500.0 }]);
    assert_eq!(rejected(bad_tax).await, "invoice.tax_invalid");
    let mut nameless = body(s.client_id);
    nameless["name"] = json!(" ");
    assert_eq!(rejected(nameless).await, "recurring.name_required");
    let mut daily = body(s.client_id);
    daily["frequency"] = json!("daily");
    assert_eq!(rejected(daily).await, "recurring.frequency_invalid");
    let mut late = body(s.client_id);
    late["end_date"] = json!("2025-12-31");
    assert_eq!(rejected(late).await, "recurring.end_date_invalid");
}

#[tokio::test]
async fn a_reader_can_read_but_not_write() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let created = create(&app, &s, body(s.client_id)).await;
    let token = reader(&app, &s).await;
    let path = format!("{}/{}", base(&s), created["id"]);
    for (method, uri, payload) in [
        (Method::GET, base(&s), None),
        (Method::GET, path.clone(), None),
        (Method::GET, format!("{path}/runs"), None),
    ] {
        let reply = app.send(method, &uri, Some(&token), None, payload).await;
        assert_eq!(reply.status, StatusCode::OK, "{uri}");
    }
    for (method, uri, payload) in [
        (Method::POST, base(&s), Some(body(s.client_id))),
        (Method::PUT, path.clone(), Some(body(s.client_id))),
        (Method::DELETE, path.clone(), None),
        (
            Method::PUT,
            format!("{path}/active"),
            Some(json!({ "active": false })),
        ),
        (
            Method::PUT,
            format!("{path}/auto-send"),
            Some(json!({ "auto_send": false })),
        ),
    ] {
        let reply = app
            .send(method.clone(), &uri, Some(&token), None, payload)
            .await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{method} {uri}");
    }
    // Nothing changed.
    let got = app
        .send(Method::GET, &path, Some(&s.token), None, None)
        .await;
    assert_eq!(got.json(), created);
}

#[tokio::test]
async fn another_account_can_neither_see_nor_reach_a_template() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let created = create(&app, &s, body(s.client_id)).await;
    let (other_id, other_token, _) = owner_with_client(&app, &s.admin_token, "stranger").await;
    // Through the owner's account: no grant.
    let path = format!("{}/{}", base(&s), created["id"]);
    let denied = app
        .send(Method::GET, &path, Some(&other_token), None, None)
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    let denied = app
        .send(Method::GET, &base(&s), Some(&other_token), None, None)
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    // Through their own account, the id does not exist.
    let own = format!("/accounts/{other_id}/recurring-invoices/{}", created["id"]);
    for method in [Method::GET, Method::DELETE] {
        let reply = app
            .send(method.clone(), &own, Some(&other_token), None, None)
            .await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{method}");
    }
    let runs = app
        .send(
            Method::GET,
            &format!("{own}/runs"),
            Some(&other_token),
            None,
            None,
        )
        .await;
    assert_eq!(runs.status, StatusCode::NOT_FOUND);
    // A foreign client cannot be used either.
    let (_, _, foreign_client) = (0, 0, s.client_id);
    let reply = app
        .send(
            Method::POST,
            &format!("/accounts/{other_id}/recurring-invoices"),
            Some(&other_token),
            None,
            Some(body(foreign_client)),
        )
        .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.code(), "invoice.client_invalid");
}

#[tokio::test]
async fn the_run_history_lists_what_the_generator_recorded() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let created = create(&app, &s, body(s.client_id)).await;
    let id = created["id"].as_i64().unwrap();
    let path = format!("{}/{id}/runs", base(&s));
    let empty = app
        .send(Method::GET, &path, Some(&s.token), None, None)
        .await;
    assert_eq!(empty.json(), json!([]));
    sqlx::query(
        "INSERT INTO recurring_invoice_runs (recurring_id, period_key, scheduled_for, status, error) \
         VALUES ($1, '2026-12-01', '2026-12-01T12:00:00Z', 'failed', 'no rate')",
    )
    .bind(id)
    .execute(&app.pool)
    .await
    .unwrap();
    let runs = app
        .send(Method::GET, &path, Some(&s.token), None, None)
        .await;
    let runs = runs.json();
    assert_eq!(runs[0]["period_key"], "2026-12-01");
    assert_eq!(runs[0]["status"], "failed");
    assert_eq!(runs[0]["error"], "no rate");
    assert_eq!(runs[0]["invoice_id"], Value::Null);
    assert_eq!(runs[0]["scheduled_for"], "2026-12-01T12:00:00Z");
}

#[tokio::test]
async fn existing_invoice_endpoints_behave_as_before_with_a_null_recurring_id() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let invoices = format!("/accounts/{}/invoices", s.id);
    let created = app
        .send(
            Method::POST,
            &invoices,
            Some(&s.token),
            None,
            Some(invoice_body("000001", "2026-11-20", s.client_id)),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let created = created.json();
    assert_eq!(created["recurring_invoice_id"], Value::Null);
    assert_eq!(created["status"], "PENDIENTE");
    assert_eq!(created["total"], 116.0);
    let one = app
        .send(
            Method::GET,
            &format!("{invoices}/{}", created["id"]),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(one.json(), created);
    let list = app
        .send(Method::GET, &invoices, Some(&s.token), None, None)
        .await;
    assert_eq!(list.json()[0], created);
}

/// An app on a database of its own. A worker cycle claims due templates of
/// every account (`claim_due` is not scoped to an owner), so a test that
/// asserts on leases, claims or run and invoice counts must not share the
/// database with other tests' (or earlier runs') templates.
async fn scratch_app() -> Option<(ScratchDatabase, TestApp)> {
    let (scratch, pool) = ScratchDatabase::create().await?;
    let app = app_on_pool(pool, AppOptions::default(), Arc::new(UnavailableMicrosoft)).await;
    Some((scratch, app))
}

async fn finish_scratch(scratch: ScratchDatabase, app: TestApp) {
    let pool = app.pool.clone();
    app.cleanup().await;
    scratch.drop(pool).await;
}

// ---- generator and "generate now" -------------------------------------

use facturas_backend::domain::exchange_rate::RateError;

/// The worker claims templates of every account, so tests that make a
/// template due run one at a time.
pub(super) static GENERATOR: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A template whose rate pair is private to the test (`code` against VES), so
/// the shared rate history of other tests cannot answer for it.
pub(super) fn generated_body(client_id: i64, code: &str) -> Value {
    let mut payload = body(client_id);
    payload["currency_code"] = json!(code);
    payload["frequency"] = json!("weekly");
    payload["weekday"] = json!("monday");
    payload["day_of_month"] = Value::Null;
    payload
}

pub(super) async fn make_due(app: &TestApp, id: i64) {
    sqlx::query(
        "UPDATE recurring_invoices SET next_run_at = now() - interval '2 hours' WHERE id = $1",
    )
    .bind(id)
    .execute(&app.pool)
    .await
    .unwrap();
}

pub(super) async fn drain(app: &TestApp) {
    while app
        .services
        .recurring_generator
        .run_once(chrono::Utc::now())
        .await
        .unwrap()
    {}
}

pub(super) async fn runs_of(app: &TestApp, s: &Setup, id: i64) -> Vec<Value> {
    let reply = app
        .send(
            Method::GET,
            &format!("{}/{id}/runs", base(s)),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    reply.json().as_array().unwrap().clone()
}

pub(super) async fn invoices_of(app: &TestApp, s: &Setup) -> Vec<Value> {
    let reply = app
        .send(
            Method::GET,
            &format!("/accounts/{}/invoices", s.id),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    reply.json().as_array().unwrap().clone()
}

#[tokio::test]
async fn the_worker_generates_a_pending_invoice_with_the_rate_and_advances() {
    let Some((scratch, app)) = scratch_app().await else {
        return;
    };
    let s = setup(&app).await;
    app.bcv.answer(Ok(42.0));
    let created = create(&app, &s, generated_body(s.client_id, "QQA")).await;
    let id = created["id"].as_i64().unwrap();
    make_due(&app, id).await;
    drain(&app).await;

    let runs = runs_of(&app, &s, id).await;
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0]["status"], "created");
    assert_eq!(runs[0]["email_status"], Value::Null);
    let invoices = invoices_of(&app, &s).await;
    assert_eq!(invoices.len(), 1);
    let invoice = &invoices[0];
    assert_eq!(invoice["id"], runs[0]["invoice_id"]);
    assert_eq!(invoice["status"], "PENDIENTE");
    assert_eq!(invoice["recurring_invoice_id"], id);
    assert_eq!(invoice["exchange_rate"], 42.0);
    // The rate is "invoice-currency units per 1 rate-currency unit": the
    // source is asked for VES -> QQA, never the inverse. (A reused database
    // may already hold the pair, in which case no source is asked.)
    if app.bcv.calls() > 0 {
        assert!(
            app.bcv
                .pairs
                .lock()
                .unwrap()
                .contains(&("VES".to_string(), "QQA".to_string())),
            "{:?}",
            app.bcv.pairs.lock().unwrap()
        );
    }
    assert_eq!(invoice["direction"], "issued");
    assert_eq!(invoice["invoice_number"], "000001");

    let template = app
        .send(
            Method::GET,
            &format!("{}/{id}", base(&s)),
            Some(&s.token),
            None,
            None,
        )
        .await
        .json();
    assert!(template["last_run_at"].is_string());
    let next: chrono::DateTime<chrono::Utc> =
        template["next_run_at"].as_str().unwrap().parse().unwrap();
    assert!(next > chrono::Utc::now());
    // Nothing is due any more.
    drain(&app).await;
    assert_eq!(invoices_of(&app, &s).await.len(), 1);
    finish_scratch(scratch, app).await;
}

#[tokio::test]
async fn two_workers_on_the_same_due_template_produce_one_invoice() {
    let Some((scratch, app)) = scratch_app().await else {
        return;
    };
    let s = setup(&app).await;
    app.bcv.answer(Ok(43.0));
    let created = create(&app, &s, generated_body(s.client_id, "QQB")).await;
    let id = created["id"].as_i64().unwrap();
    make_due(&app, id).await;
    tokio::join!(drain(&app), drain(&app), drain(&app));
    assert_eq!(invoices_of(&app, &s).await.len(), 1);
    assert_eq!(runs_of(&app, &s, id).await.len(), 1);
    finish_scratch(scratch, app).await;
}

async fn next_run_of(app: &TestApp, s: &Setup, id: i64) -> String {
    let template = app
        .send(
            Method::GET,
            &format!("{}/{id}", base(s)),
            Some(&s.token),
            None,
            None,
        )
        .await
        .json();
    template["next_run_at"].as_str().unwrap().to_string()
}

/// Three letters no earlier run is likely to have stored a rate for.
fn unused_currency_code() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos() as usize
        ^ std::process::id() as usize;
    let mut value = nanos % (26 * 26 * 26);
    let mut code = String::new();
    for _ in 0..3 {
        code.push(char::from(b'A' + (value % 26) as u8));
        value /= 26;
    }
    code
}

/// Ends the template's lease, as if it had lapsed.
async fn lapse_lease(app: &TestApp, id: i64) {
    sqlx::query(
        "UPDATE recurring_invoices SET lease_until = now() - interval '1 second' WHERE id = $1",
    )
    .bind(id)
    .execute(&app.pool)
    .await
    .unwrap();
}

async fn lease_of(app: &TestApp, id: i64) -> Option<chrono::DateTime<chrono::Utc>> {
    sqlx::query_scalar("SELECT lease_until FROM recurring_invoices WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_missing_rate_fails_the_run_keeps_the_schedule_and_the_period_is_generated_later() {
    let Some((scratch, app)) = scratch_app().await else {
        return;
    };
    let s = setup(&app).await;
    // Nobody answers this fresh pair: the BCV fake is unavailable by default.
    // (The code is random because the rate stored later outlives the run.)
    let code = unused_currency_code();
    let created = create(&app, &s, generated_body(s.client_id, &code)).await;
    let id = created["id"].as_i64().unwrap();
    make_due(&app, id).await;
    let due = next_run_of(&app, &s, id).await;
    drain(&app).await;
    let runs = runs_of(&app, &s, id).await;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["status"], "failed");
    assert_eq!(runs[0]["error"], "recurring.rate_unavailable");
    assert_eq!(runs[0]["invoice_id"], Value::Null);
    assert!(invoices_of(&app, &s).await.is_empty());
    assert_eq!(next_run_of(&app, &s, id).await, due);

    // The rate comes back; once the lease lapses the same period is made
    // and the failed run is taken over: one run, one invoice.
    app.bcv.answer(Ok(45.0));
    lapse_lease(&app, id).await;
    drain(&app).await;
    let after = runs_of(&app, &s, id).await;
    assert_eq!(after.len(), 1, "{after:?}");
    assert_eq!(after[0]["id"], runs[0]["id"]);
    assert_eq!(after[0]["period_key"], runs[0]["period_key"]);
    assert_eq!(after[0]["status"], "created");
    assert_eq!(after[0]["error"], Value::Null);
    assert_eq!(after[0]["rate"], 45.0);
    let invoices = invoices_of(&app, &s).await;
    assert_eq!(invoices.len(), 1);
    assert_eq!(invoices[0]["id"], after[0]["invoice_id"]);
    assert!(next_run_of(&app, &s, id).await > due);
    finish_scratch(scratch, app).await;
}

#[tokio::test]
async fn a_permanently_failing_template_shows_a_failed_run_and_is_left_alone_for_a_while() {
    let Some((scratch, app)) = scratch_app().await else {
        return;
    };
    let s = setup(&app).await;
    app.bcv.answer(Ok(46.0));
    // A hand-made note takes the number the generator would use next.
    let manual = app
        .send(
            Method::POST,
            &format!("/accounts/{}/invoices", s.id),
            Some(&s.token),
            None,
            Some(crate::invoice_body("000001", "2026-01-05", s.client_id)),
        )
        .await;
    assert_eq!(manual.status, StatusCode::CREATED, "{:?}", manual.json());
    let manual_id = manual.json()["id"].as_i64().unwrap();
    sqlx::query("UPDATE invoices SET invoice_number = '000002' WHERE id = $1")
        .bind(manual_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let created = create(&app, &s, generated_body(s.client_id, "QQP")).await;
    let id = created["id"].as_i64().unwrap();
    make_due(&app, id).await;
    let due = next_run_of(&app, &s, id).await;
    drain(&app).await;

    let runs = runs_of(&app, &s, id).await;
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0]["status"], "failed");
    assert_eq!(runs[0]["error"], "invoice.number_duplicated");
    assert_eq!(runs[0]["invoice_id"], Value::Null);
    assert_eq!(invoices_of(&app, &s).await.len(), 1);
    assert_eq!(next_run_of(&app, &s, id).await, due);
    let lease = lease_of(&app, id).await.expect("the lease is postponed");
    assert!(
        lease > chrono::Utc::now() + chrono::Duration::minutes(50),
        "{lease}"
    );
    // Inside the postponement the template is not claimed again.
    assert!(
        !app.services
            .recurring_generator
            .run_once(chrono::Utc::now() + chrono::Duration::minutes(10))
            .await
            .unwrap()
    );
    assert_eq!(runs_of(&app, &s, id).await.len(), 1);

    // The clash is cured; after the postponement the period is generated.
    sqlx::query("UPDATE invoices SET invoice_number = '000001' WHERE id = $1")
        .bind(manual_id)
        .execute(&app.pool)
        .await
        .unwrap();
    lapse_lease(&app, id).await;
    drain(&app).await;
    let after = runs_of(&app, &s, id).await;
    assert_eq!(after.len(), 1);
    assert_eq!(after[0]["id"], runs[0]["id"]);
    assert_eq!(after[0]["status"], "created");
    assert_eq!(after[0]["error"], Value::Null);
    assert_eq!(invoices_of(&app, &s).await.len(), 2);
    assert!(next_run_of(&app, &s, id).await > due);
    finish_scratch(scratch, app).await;
}

#[tokio::test]
async fn reaching_a_period_that_already_has_its_invoice_creates_no_second_one() {
    let Some((scratch, app)) = scratch_app().await else {
        return;
    };
    let s = setup(&app).await;
    app.bcv.answer(Ok(47.0));
    let created = create(&app, &s, generated_body(s.client_id, "QQR")).await;
    let id = created["id"].as_i64().unwrap();
    make_due(&app, id).await;
    drain(&app).await;
    assert_eq!(invoices_of(&app, &s).await.len(), 1);
    // Make the same period due again (a worker that lost the lease race).
    sqlx::query(
        "UPDATE recurring_invoices SET lease_until = NULL, next_run_at = \
         (SELECT scheduled_for FROM recurring_invoice_runs WHERE recurring_id = $1) WHERE id = $1",
    )
    .bind(id)
    .execute(&app.pool)
    .await
    .unwrap();
    drain(&app).await;
    let runs = runs_of(&app, &s, id).await;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["status"], "created");
    assert_eq!(invoices_of(&app, &s).await.len(), 1);
    finish_scratch(scratch, app).await;
}

// ---- the repository's guarded statements, against PostgreSQL -----------

mod sql {
    use super::*;
    use chrono::{Duration, NaiveDate, TimeZone, Utc};
    use facturas_backend::application::ports::RecurringInvoiceRepository;
    use facturas_backend::domain::recurring::{NewRun, RunStatus};
    use facturas_backend::infrastructure::postgres::recurring::PgRecurringInvoiceRepository;

    fn period_run(recurring_id: i64, status: RunStatus, error: Option<&str>) -> NewRun {
        NewRun {
            recurring_id,
            period_key: "2026-12-07".into(),
            scheduled_for: Utc.with_ymd_and_hms(2026, 12, 7, 8, 0, 0).unwrap(),
            status,
            invoice_id: None,
            error: error.map(str::to_string),
            email_status: None,
            rate: None,
        }
    }

    async fn setup_template(app: &TestApp, code: &str) -> (Setup, i64) {
        let s = setup(app).await;
        let created = create(app, &s, generated_body(s.client_id, code)).await;
        let id = created["id"].as_i64().unwrap();
        (s, id)
    }

    async fn draft(
        repo: &PgRecurringInvoiceRepository,
        s: &Setup,
        id: i64,
    ) -> facturas_backend::domain::invoice::InvoiceDraft {
        let template = repo.find(s.id, id).await.unwrap().unwrap();
        let mut draft = template
            .template
            .to_input(
                String::new(),
                NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(),
                template.client_id,
                1.0,
            )
            .prepare(true)
            .unwrap();
        draft.recurring_invoice_id = Some(id);
        draft
    }

    #[tokio::test]
    async fn postpone_after_advance_does_not_delay_the_next_run() {
        let Some((scratch, app)) = scratch_app().await else {
            return;
        };
        let (_, id) = setup_template(&app, "QQS").await;
        let repo = PgRecurringInvoiceRepository::new(app.pool.clone());
        make_due(&app, id).await;
        let now = Utc::now();
        let held = now + Duration::seconds(300);
        let claimed = repo.claim_due(now, held).await.unwrap().expect("claimed");
        assert_eq!(claimed.id, id);
        // The claim lapsed and another worker advanced the template.
        repo.advance(id, Some(now + Duration::days(7)), Some(now))
            .await
            .unwrap();
        assert!(
            !repo
                .postpone(id, held, now + Duration::hours(1))
                .await
                .unwrap()
        );
        assert_eq!(lease_of(&app, id).await, None);
        // While the claim is still the owner's, it does move the lease.
        make_due(&app, id).await;
        repo.claim_due(now, held).await.unwrap().expect("claimed");
        let until = now + Duration::hours(1);
        assert!(repo.postpone(id, held, until).await.unwrap());
        assert_eq!(
            lease_of(&app, id).await.unwrap().timestamp_micros(),
            until.timestamp_micros()
        );
        finish_scratch(scratch, app).await;
    }

    #[tokio::test]
    async fn takeover_never_overwrites_a_created_run() {
        let Some((scratch, app)) = scratch_app().await else {
            return;
        };
        let (s, id) = setup_template(&app, "QQT").await;
        let repo = PgRecurringInvoiceRepository::new(app.pool.clone());
        let run = period_run(id, RunStatus::Created, None);
        let first = repo
            .record_run_with_invoice(s.id, &draft(&repo, &s, id).await, &run)
            .await
            .unwrap()
            .expect("first generation");
        let second = repo
            .record_run_with_invoice(s.id, &draft(&repo, &s, id).await, &run)
            .await
            .unwrap();
        assert!(second.is_none());
        assert_eq!(
            repo.find_run(id, "2026-12-07").await.unwrap().unwrap(),
            first
        );
        assert_eq!(invoices_of(&app, &s).await.len(), 1);
        finish_scratch(scratch, app).await;
    }

    #[tokio::test]
    async fn takeover_skips_a_failed_run_that_has_an_invoice() {
        let Some((scratch, app)) = scratch_app().await else {
            return;
        };
        let (s, id) = setup_template(&app, "QQU").await;
        let repo = PgRecurringInvoiceRepository::new(app.pool.clone());
        let run = period_run(id, RunStatus::Created, None);
        repo.record_run_with_invoice(s.id, &draft(&repo, &s, id).await, &run)
            .await
            .unwrap()
            .unwrap();
        sqlx::query("UPDATE recurring_invoice_runs SET status = 'failed' WHERE recurring_id = $1")
            .bind(id)
            .execute(&app.pool)
            .await
            .unwrap();
        let again = repo
            .record_run_with_invoice(s.id, &draft(&repo, &s, id).await, &run)
            .await
            .unwrap();
        assert!(again.is_none());
        assert_eq!(invoices_of(&app, &s).await.len(), 1);
        let stored = repo.find_run(id, "2026-12-07").await.unwrap().unwrap();
        assert_eq!(stored.status, RunStatus::Failed);
        // Its error is not rewritten either.
        assert!(
            !repo
                .update_failed_run_error(id, "2026-12-07", "x")
                .await
                .unwrap()
        );
        finish_scratch(scratch, app).await;
    }

    #[tokio::test]
    async fn concurrent_takeover_creates_one_invoice() {
        let Some((scratch, app)) = scratch_app().await else {
            return;
        };
        let (s, id) = setup_template(&app, "QQV").await;
        let repo = PgRecurringInvoiceRepository::new(app.pool.clone());
        repo.record_run(&period_run(
            id,
            RunStatus::Failed,
            Some("recurring.rate_unavailable"),
        ))
        .await
        .unwrap()
        .expect("failed run");
        let run = period_run(id, RunStatus::Created, None);
        let (first, second) = tokio::join!(
            async {
                repo.record_run_with_invoice(s.id, &draft(&repo, &s, id).await, &run)
                    .await
            },
            async {
                repo.record_run_with_invoice(s.id, &draft(&repo, &s, id).await, &run)
                    .await
            },
        );
        let results = [first.unwrap(), second.unwrap()];
        assert_eq!(results.iter().filter(|r| r.is_some()).count(), 1);
        assert_eq!(invoices_of(&app, &s).await.len(), 1);
        let stored = repo.find_run(id, "2026-12-07").await.unwrap().unwrap();
        assert_eq!(stored.status, RunStatus::Created);
        assert!(stored.invoice_id.is_some());
        finish_scratch(scratch, app).await;
    }
}

#[tokio::test]
async fn auto_send_emails_the_generated_invoice() {
    let Some((scratch, app)) = scratch_app().await else {
        return;
    };
    let s = setup(&app).await;
    set_billing(&app, &s, "billing@acme.test").await;
    app.bcv.answer(Ok(44.0));
    let mut payload = generated_body(s.client_id, "QQC");
    payload["auto_send"] = json!(true);
    let created = create(&app, &s, payload).await;
    let id = created["id"].as_i64().unwrap();
    make_due(&app, id).await;
    drain(&app).await;
    let runs = runs_of(&app, &s, id).await;
    assert_eq!(runs[0]["email_status"], "sent", "{runs:?}");
    let sent: Vec<_> = app
        .mailer
        .messages()
        .into_iter()
        .filter(|m| m.to == "billing@acme.test")
        .collect();
    assert_eq!(sent.len(), 1);
    let invoices = invoices_of(&app, &s).await;
    assert_eq!(invoices[0]["email_mode"], "automatic");
    finish_scratch(scratch, app).await;
}

#[tokio::test]
async fn generate_now_returns_the_run_and_the_invoice_without_moving_the_schedule() {
    let Some(app) = app().await else { return };
    let _guard = GENERATOR.lock().await;
    let s = setup(&app).await;
    app.bcv.answer(Ok(45.0));
    let created = create(&app, &s, generated_body(s.client_id, "QQD")).await;
    let id = created["id"].as_i64().unwrap();
    // A paused template can still be generated by hand.
    let paused = app
        .send(
            Method::PUT,
            &format!("{}/{id}/active", base(&s)),
            Some(&s.token),
            None,
            Some(json!({ "active": false })),
        )
        .await;
    assert_eq!(paused.status, StatusCode::OK);
    let path = format!("{}/{id}/generate", base(&s));
    let reply = app
        .send(Method::POST, &path, Some(&s.token), None, None)
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    let json = reply.json();
    assert_eq!(json["run"]["status"], "created");
    assert!(
        json["run"]["period_key"]
            .as_str()
            .unwrap()
            .starts_with("manual-"),
        "{json}"
    );
    assert_eq!(json["invoice"]["id"], json["run"]["invoice_id"]);
    assert_eq!(json["invoice"]["status"], "PENDIENTE");
    assert_eq!(json["invoice"]["recurring_invoice_id"], id);
    assert_eq!(json["invoice"]["exchange_rate"], 45.0);
    let after = app
        .send(
            Method::GET,
            &format!("{}/{id}", base(&s)),
            Some(&s.token),
            None,
            None,
        )
        .await
        .json();
    assert_eq!(after["next_run_at"], Value::Null);

    // Readers cannot generate; a stranger's template does not exist.
    let reader = reader(&app, &s).await;
    let denied = app
        .send(Method::POST, &path, Some(&reader), None, None)
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    let missing = app
        .send(
            Method::POST,
            &format!("{}/999999/generate", base(&s)),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_generated_invoice_is_version_2_and_the_template_has_no_version() {
    let Some(app) = app().await else { return };
    let _guard = GENERATOR.lock().await;
    let s = setup(&app).await;
    app.bcv.answer(Ok(45.0));
    // 2.90 at 5 %: a half cent in the tax, which version 2 rounds up.
    let mut payload = generated_body(s.client_id, "QQH");
    payload["items"] = json!([{ "description": "Service", "quantity": 1.0, "unit_price": 2.90 }]);
    payload["taxes"] = json!([{ "tax_id": null, "name": "IVA", "rate": 5.0 }]);
    let created = create(&app, &s, payload).await;
    assert!(created.get("amounts_version").is_none(), "{created}");
    let id = created["id"].as_i64().unwrap();
    let reply = app
        .send(
            Method::POST,
            &format!("{}/{id}/generate", base(&s)),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    let invoice = &reply.json()["invoice"];
    assert_eq!(invoice["amounts_version"], 2, "{invoice}");
    assert_eq!(invoice["taxes"][0]["amount"], 0.15);
    assert_eq!(invoice["total"], 3.05);
}

#[tokio::test]
async fn generate_now_without_a_rate_is_a_422_and_creates_nothing() {
    let Some(app) = app().await else { return };
    let _guard = GENERATOR.lock().await;
    let s = setup(&app).await;
    app.bcv.answer(Err(RateError::SourceUnavailable));
    let created = create(&app, &s, generated_body(s.client_id, "QQY")).await;
    let id = created["id"].as_i64().unwrap();
    let reply = app
        .send(
            Method::POST,
            &format!("{}/{id}/generate", base(&s)),
            Some(&s.token),
            Some("es"),
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.code(), "recurring.rate_unavailable");
    assert!(reply.message().contains("VES/QQY"), "{}", reply.message());
    assert!(invoices_of(&app, &s).await.is_empty());
    assert!(runs_of(&app, &s, id).await.is_empty());
}

fn with_recipients(mut payload: Value, cc: &[&str], bcc: &[&str]) -> Value {
    payload["cc"] = json!(cc);
    payload["bcc"] = json!(bcc);
    payload
}

#[tokio::test]
async fn cc_and_bcc_default_to_empty_round_trip_and_are_validated() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let plain = create(&app, &s, body(s.client_id)).await;
    assert_eq!(plain["cc"], json!([]));
    assert_eq!(plain["bcc"], json!([]));

    let created = create(
        &app,
        &s,
        with_recipients(body(s.client_id), &[" A@x.co ", "a@X.co", ""], &["b@y.co"]),
    )
    .await;
    assert_eq!(created["cc"], json!(["A@x.co"]));
    assert_eq!(created["bcc"], json!(["b@y.co"]));
    let id = created["id"].as_i64().unwrap();
    let path = format!("{}/{id}", base(&s));
    let got = app
        .send(Method::GET, &path, Some(&s.token), None, None)
        .await
        .json();
    assert_eq!(got["cc"], json!(["A@x.co"]));
    assert_eq!(got["bcc"], json!(["b@y.co"]));
    let listed = app
        .send(Method::GET, &base(&s), Some(&s.token), None, None)
        .await
        .json();
    assert!(
        listed
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == id && t["bcc"] == json!(["b@y.co"]))
    );

    let updated = app
        .send(
            Method::PUT,
            &path,
            Some(&s.token),
            None,
            Some(with_recipients(body(s.client_id), &[], &["c@z.co"])),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    assert_eq!(updated.json()["cc"], json!([]));
    assert_eq!(updated.json()["bcc"], json!(["c@z.co"]));
    // Other updates (the flags) keep the recipients.
    let flag = app
        .send(
            Method::PUT,
            &format!("{path}/active"),
            Some(&s.token),
            None,
            Some(json!({ "active": false })),
        )
        .await;
    assert_eq!(flag.json()["bcc"], json!(["c@z.co"]));

    let invalid = app
        .send(
            Method::POST,
            &base(&s),
            Some(&s.token),
            Some("en"),
            Some(with_recipients(body(s.client_id), &["nope"], &[])),
        )
        .await;
    assert_eq!(invalid.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(invalid.code(), "email.recipient_invalid");
    assert!(invalid.message().contains("nope"), "{}", invalid.message());
    let many: Vec<String> = (0..11).map(|n| format!("u{n}@x.co")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let too_many = app
        .send(
            Method::PUT,
            &path,
            Some(&s.token),
            Some("en"),
            Some(with_recipients(body(s.client_id), &[], &many)),
        )
        .await;
    assert_eq!(too_many.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(too_many.code(), "email.too_many_recipients");
    assert!(too_many.message().contains("10"), "{}", too_many.message());
}

pub(super) async fn invoice_view(app: &TestApp, s: &Setup, id: i64) -> Value {
    app.send(
        Method::GET,
        &format!("/accounts/{}/invoices/{id}", s.id),
        Some(&s.token),
        None,
        None,
    )
    .await
    .json()
}

#[tokio::test]
async fn the_manual_send_of_a_generated_invoice_carries_the_template_cc_and_bcc() {
    let Some(app) = app().await else { return };
    let _guard = GENERATOR.lock().await;
    let s = setup(&app).await;
    set_billing(&app, &s, "billing@acme.test").await;
    app.bcv.answer(Ok(46.0));
    // The billing address among the CC is the To, so it is not repeated.
    let payload = with_recipients(
        generated_body(s.client_id, "QQE"),
        &["Boss@acme.test", "billing@ACME.test"],
        &["audit@acme.test"],
    );
    let created = create(&app, &s, payload).await;
    let id = created["id"].as_i64().unwrap();
    let generated = app
        .send(
            Method::POST,
            &format!("{}/{id}/generate", base(&s)),
            Some(&s.token),
            None,
            None,
        )
        .await
        .json();
    let invoice_id = generated["invoice"]["id"].as_i64().unwrap();
    // The invoice view announces who its next email goes to.
    assert_eq!(
        generated["invoice"]["email_cc"],
        json!(["Boss@acme.test", "billing@ACME.test"])
    );
    assert_eq!(
        generated["invoice"]["email_bcc"],
        json!(["audit@acme.test"])
    );
    let sent = app
        .send(
            Method::POST,
            &format!("/accounts/{}/invoices/{invoice_id}/email", s.id),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    let mail = app.mailer.last();
    assert_eq!(mail.to, "billing@acme.test");
    assert_eq!(mail.cc, ["Boss@acme.test"]);
    assert_eq!(mail.bcc, ["audit@acme.test"]);

    // A deleted template leaves the invoice without recipients to add.
    let deleted = app
        .send(
            Method::DELETE,
            &format!("{}/{id}", base(&s)),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert!(deleted.status.is_success());
    let view = invoice_view(&app, &s, invoice_id).await;
    assert_eq!(view["email_cc"], json!([]));
    assert_eq!(view["email_bcc"], json!([]));
}

#[tokio::test]
async fn a_deleted_template_or_a_hand_made_invoice_is_emailed_without_cc_or_bcc() {
    let Some(app) = app().await else { return };
    let _guard = GENERATOR.lock().await;
    let s = setup(&app).await;
    set_billing(&app, &s, "billing@acme.test").await;
    app.bcv.answer(Ok(47.0));
    let created = create(
        &app,
        &s,
        with_recipients(
            generated_body(s.client_id, "QQF"),
            &["boss@acme.test"],
            &["audit@acme.test"],
        ),
    )
    .await;
    let id = created["id"].as_i64().unwrap();
    let generated = app
        .send(
            Method::POST,
            &format!("{}/{id}/generate", base(&s)),
            Some(&s.token),
            None,
            None,
        )
        .await
        .json();
    let invoice_id = generated["invoice"]["id"].as_i64().unwrap();
    app.send(
        Method::DELETE,
        &format!("{}/{id}", base(&s)),
        Some(&s.token),
        None,
        None,
    )
    .await;
    let sent = app
        .send(
            Method::POST,
            &format!("/accounts/{}/invoices/{invoice_id}/email", s.id),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    let mail = app.mailer.last();
    assert!(mail.cc.is_empty() && mail.bcc.is_empty(), "{mail:?}");
}

#[tokio::test]
async fn auto_send_carries_the_template_cc_and_bcc() {
    let Some((scratch, app)) = scratch_app().await else {
        return;
    };
    let s = setup(&app).await;
    set_billing(&app, &s, "billing@acme.test").await;
    app.bcv.answer(Ok(48.0));
    let mut payload = with_recipients(
        generated_body(s.client_id, "QQG"),
        &["boss@acme.test"],
        &["audit@acme.test"],
    );
    payload["auto_send"] = json!(true);
    let created = create(&app, &s, payload).await;
    let id = created["id"].as_i64().unwrap();
    make_due(&app, id).await;
    drain(&app).await;
    let sent: Vec<_> = app
        .mailer
        .messages()
        .into_iter()
        .filter(|m| m.to == "billing@acme.test" && m.bcc == ["audit@acme.test"])
        .collect();
    assert_eq!(sent.len(), 1, "{:?}", app.mailer.messages());
    assert_eq!(sent[0].cc, ["boss@acme.test"]);
    // The invoice list carries them too (no per-row lookups).
    let listed = invoices_of(&app, &s).await;
    assert_eq!(listed[0]["email_cc"], json!(["boss@acme.test"]));
    finish_scratch(scratch, app).await;
}

#[tokio::test]
async fn amounts_in_defaults_to_invoice_round_trips_and_base_needs_two_currencies() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let created = create(&app, &s, body(s.client_id)).await;
    assert_eq!(created["amounts_in"], "invoice");

    let mut base_body = body(s.client_id);
    base_body["currency_code"] = json!("VES");
    base_body["currency_symbol"] = json!("Bs");
    base_body["rate_currency_code"] = json!("USD");
    base_body["rate_currency_symbol"] = json!("$");
    base_body["amounts_in"] = json!("base");
    let base_created = create(&app, &s, base_body.clone()).await;
    assert_eq!(base_created["amounts_in"], "base");
    let id = base_created["id"].as_i64().unwrap();
    let got = app
        .send(
            Method::GET,
            &format!("{}/{id}", base(&s)),
            Some(&s.token),
            None,
            None,
        )
        .await
        .json();
    assert_eq!(got["amounts_in"], "base");

    // The same currency on both sides is rejected in base mode (any case),
    // on create and on update, in both languages.
    let mut same = base_body.clone();
    same["rate_currency_code"] = json!("ves");
    for (lang, text) in [("en", "base currency"), ("es", "divisa base")] {
        let reply = app
            .send(
                Method::POST,
                &base(&s),
                Some(&s.token),
                Some(lang),
                Some(same.clone()),
            )
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(reply.code(), "recurring.base_currency_same");
        assert!(reply.message().contains(text), "{}", reply.message());
    }
    let update = app
        .send(
            Method::PUT,
            &format!("{}/{id}", base(&s)),
            Some(&s.token),
            None,
            Some(same),
        )
        .await;
    assert_eq!(update.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(update.code(), "recurring.base_currency_same");

    // An unknown value is rejected.
    let mut unknown = base_body;
    unknown["amounts_in"] = json!("other");
    let reply = app
        .send(Method::POST, &base(&s), Some(&s.token), None, Some(unknown))
        .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.code(), "recurring.amounts_in_invalid");
}

fn base_generated_body(client_id: i64, code: &str) -> Value {
    let mut payload = generated_body(client_id, code);
    payload["rate_currency_code"] = json!("USD");
    payload["rate_currency_symbol"] = json!("$");
    payload["amounts_in"] = json!("base");
    payload["taxes"] = json!([]);
    payload["items"] =
        json!([ { "description": "Servicio mensual", "quantity": 1.0, "unit_price": 1200.0 } ]);
    payload
}

#[tokio::test]
async fn the_worker_converts_base_amounts_and_the_run_exposes_the_rate() {
    let Some((scratch, app)) = scratch_app().await else {
        return;
    };
    let s = setup(&app).await;
    app.frankfurter.answer(Ok(40.0));
    let created = create(&app, &s, base_generated_body(s.client_id, "QQB")).await;
    let id = created["id"].as_i64().unwrap();
    make_due(&app, id).await;
    drain(&app).await;

    let runs = runs_of(&app, &s, id).await;
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0]["status"], "created");
    assert_eq!(runs[0]["rate"], 40.0);
    let invoices = invoices_of(&app, &s).await;
    assert_eq!(invoices.len(), 1);
    let invoice = &invoices[0];
    assert_eq!(invoice["currency_code"], "QQB");
    assert_eq!(invoice["rate_currency_code"], "USD");
    assert_eq!(invoice["exchange_rate"], 40.0);
    assert_eq!(invoice["items"][0]["unit_price"], 48000.0);
    finish_scratch(scratch, app).await;
}

#[tokio::test]
async fn generate_now_converts_base_amounts_and_a_missing_rate_creates_nothing() {
    let Some(app) = app().await else { return };
    let _guard = GENERATOR.lock().await;
    let s = setup(&app).await;
    app.frankfurter.answer(Ok(40.0));
    let created = create(&app, &s, base_generated_body(s.client_id, "QQC")).await;
    let id = created["id"].as_i64().unwrap();
    let reply = app
        .send(
            Method::POST,
            &format!("{}/{id}/generate", base(&s)),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    let json = reply.json();
    assert_eq!(json["run"]["rate"], 40.0);
    assert_eq!(json["invoice"]["items"][0]["unit_price"], 48000.0);
    assert_eq!(json["invoice"]["exchange_rate"], 40.0);

    app.frankfurter.answer(Err(RateError::SourceUnavailable));
    let other = create(&app, &s, base_generated_body(s.client_id, "QQE")).await;
    let other_id = other["id"].as_i64().unwrap();
    let failed = app
        .send(
            Method::POST,
            &format!("{}/{other_id}/generate", base(&s)),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(failed.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(failed.code(), "recurring.rate_unavailable");
    assert_eq!(invoices_of(&app, &s).await.len(), 1);
}

#[tokio::test]
async fn a_run_without_a_rate_serializes_null() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let created = create(&app, &s, body(s.client_id)).await;
    let id = created["id"].as_i64().unwrap();
    sqlx::query(
        "INSERT INTO recurring_invoice_runs (recurring_id, period_key, scheduled_for, status, error) \
         VALUES ($1, '2026-12-01', '2026-12-01T12:00:00Z', 'failed', 'no rate')",
    )
    .bind(id)
    .execute(&app.pool)
    .await
    .unwrap();
    let runs = runs_of(&app, &s, id).await;
    assert_eq!(runs[0]["rate"], Value::Null);
}

#[tokio::test]
async fn fiscal_defaults_to_true_round_trips_and_is_editable() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let created = create(&app, &s, body(s.client_id)).await;
    assert_eq!(created["fiscal"], true);

    let mut non_fiscal = body(s.client_id);
    non_fiscal["fiscal"] = json!(false);
    let created = create(&app, &s, non_fiscal.clone()).await;
    assert_eq!(created["fiscal"], false);
    let id = created["id"].as_i64().unwrap();
    let got = app
        .send(
            Method::GET,
            &format!("{}/{id}", base(&s)),
            Some(&s.token),
            None,
            None,
        )
        .await
        .json();
    assert_eq!(got["fiscal"], false);
    let listed = app
        .send(Method::GET, &base(&s), Some(&s.token), None, None)
        .await
        .json();
    let in_list = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap();
    assert_eq!(in_list["fiscal"], false);

    // Omitting it on update means fiscal; sending it changes it back.
    let updated = app
        .send(
            Method::PUT,
            &format!("{}/{id}", base(&s)),
            Some(&s.token),
            None,
            Some(body(s.client_id)),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    assert_eq!(updated.json()["fiscal"], true);
    let updated = app
        .send(
            Method::PUT,
            &format!("{}/{id}", base(&s)),
            Some(&s.token),
            None,
            Some(non_fiscal),
        )
        .await;
    assert_eq!(updated.json()["fiscal"], false);
    app.cleanup().await;
}

#[tokio::test]
async fn generate_now_numbers_each_template_from_its_own_sequence() {
    let Some(app) = app().await else { return };
    let _guard = GENERATOR.lock().await;
    let s = setup(&app).await;
    app.bcv.answer(Ok(45.0));
    app.bcv.answer(Ok(45.0));
    app.bcv.answer(Ok(45.0));
    let mut non_fiscal = generated_body(s.client_id, "QQN");
    non_fiscal["fiscal"] = json!(false);
    let fiscal = create(&app, &s, generated_body(s.client_id, "QQN")).await;
    let non_fiscal = create(&app, &s, non_fiscal).await;
    let mut numbers = Vec::new();
    for template in [&fiscal, &non_fiscal, &non_fiscal, &fiscal] {
        let reply = app
            .send(
                Method::POST,
                &format!("{}/{}/generate", base(&s), template["id"]),
                Some(&s.token),
                None,
                None,
            )
            .await;
        assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
        let invoice = reply.json()["invoice"].clone();
        assert_eq!(invoice["fiscal"], template["fiscal"]);
        numbers.push(invoice["invoice_number"].as_str().unwrap().to_string());
    }
    assert_eq!(numbers, ["000001", "NF-000001", "NF-000002", "000002"]);
    app.cleanup().await;
}

#[tokio::test]
async fn a_template_carries_attach_pdf_defaulting_to_true() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let created = create(&app, &s, body(s.client_id)).await;
    assert_eq!(created["attach_pdf"], true);
    let mut wanted = body(s.client_id);
    wanted["attach_pdf"] = json!(false);
    let created = create(&app, &s, wanted).await;
    assert_eq!(created["attach_pdf"], false);
    let read = app
        .send(
            Method::GET,
            &format!("/accounts/{}/recurring-invoices/{}", s.id, created["id"]),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(read.status, StatusCode::OK, "{:?}", read.json());
    assert_eq!(read.json()["attach_pdf"], false);
}
