use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::support::{TestApp, app};
use crate::{client_body, invoice_body, owner_with_client};

struct Setup {
    admin_token: String,
    id: i64,
    token: String,
    client_id: i64,
}

async fn setup(app: &TestApp) -> Setup {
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

fn base(s: &Setup) -> String {
    format!("/accounts/{}/recurring-invoices", s.id)
}

async fn create(app: &TestApp, s: &Setup, payload: Value) -> Value {
    let reply = app
        .send(Method::POST, &base(s), Some(&s.token), None, Some(payload))
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()
}

async fn set_billing(app: &TestApp, s: &Setup, email: &str) {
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

async fn reader(app: &TestApp, s: &Setup) -> String {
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
