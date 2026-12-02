//! Read/full grants over HTTP and Postgres: a full grantee does everything the
//! owner can, a read grantee stays read-only, levels change immediately.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::support::{TestApp, app};

fn client_body(name: &str) -> Value {
    json!({
        "name": name, "document_type": "RIF", "document_number": "J-1",
        "email": "", "phone": "", "address": "", "city": ""
    })
}

fn invoice_body(client_id: i64) -> Value {
    json!({
        "invoice_number": "G-1", "date": "2026-01-10", "client_id": client_id, "notes": "",
        "currency_code": "USD", "currency_symbol": "$", "exchange_rate": 0.025,
        "rate_currency_code": "VES", "rate_currency_symbol": "Bs",
        "items": [ { "description": "Service", "quantity": 2.0, "unit_price": 50.0 } ],
        "taxes": [ { "tax_id": null, "name": "IVA", "rate": 16.0 } ]
    })
}

fn sender_body() -> Value {
    json!({
        "name": "Main", "host": "smtp.g.test", "port": 587, "tls": "starttls",
        "username": "a@example.com", "password": "pw", "from_email": "a@example.com",
        "from_name": "A", "enabled": true
    })
}

fn settings_body(issuer: &str) -> Value {
    json!({
        "currency_code": "USD", "currency_symbol": "$", "theme": "dark", "locale": "es",
        "issuer_name": issuer, "issuer_document": "", "issuer_address": "",
        "issuer_phone": "", "issuer_email": ""
    })
}

async fn call(
    app: &TestApp,
    method: Method,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> crate::support::Reply {
    app.send(method, path, Some(token), None, body).await
}

#[tokio::test]
async fn a_full_grantee_writes_like_the_owner_and_a_read_grantee_cannot() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    let (owner_id, owner) = app.user(&admin, "owner").await;
    let (full_id, full) = app.user(&admin, "full").await;
    let (_, reader) = app.user(&admin, "reader").await;
    let (_, third) = app.user(&admin, "third").await;
    let grants = "/me/grants".to_string();

    // Default level is read, and the DTO exposes it.
    for (name, level) in [("full", None), ("reader", Some("read"))] {
        let mut body = json!({ "username": app.username(name) });
        if let Some(level) = level {
            body["level"] = json!(level);
        }
        let reply = call(&app, Method::POST, &grants, &owner, Some(body)).await;
        assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
        assert_eq!(reply.json()["level"], "read");
    }
    let accounts = call(&app, Method::GET, "/accounts", &full, None).await;
    assert_eq!(
        accounts.json()[1]["permission"],
        "read",
        "{:?}",
        accounts.json()
    );

    let clients = format!("/accounts/{owner_id}/clients");
    let denied = call(&app, Method::POST, &clients, &full, Some(client_body("X"))).await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    assert_eq!(denied.code(), "access.read_only");

    // Raising takes effect immediately.
    let raised = call(
        &app,
        Method::PUT,
        &format!("/me/grants/{full_id}"),
        &owner,
        Some(json!({ "level": "full" })),
    )
    .await;
    assert_eq!(raised.status, StatusCode::OK, "{:?}", raised.json());
    assert_eq!(raised.json()["level"], "full");
    let accounts = call(&app, Method::GET, "/accounts", &full, None).await;
    assert_eq!(accounts.json()[1]["permission"], "full");

    let created = call(
        &app,
        Method::POST,
        &clients,
        &full,
        Some(client_body("Acme")),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let client_id = created.json()["id"].as_i64().unwrap();
    let invoices = format!("/accounts/{owner_id}/invoices");
    let invoice = call(
        &app,
        Method::POST,
        &invoices,
        &full,
        Some(invoice_body(client_id)),
    )
    .await;
    assert_eq!(invoice.status, StatusCode::CREATED, "{:?}", invoice.json());
    let invoice_id = invoice.json()["id"].as_i64().unwrap();
    let updated = call(
        &app,
        Method::PUT,
        &format!("{invoices}/{invoice_id}"),
        &full,
        Some(invoice_body(client_id)),
    )
    .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    let settings = call(
        &app,
        Method::PUT,
        &format!("/accounts/{owner_id}/settings"),
        &full,
        Some(settings_body("Via full")),
    )
    .await;
    assert_eq!(settings.status, StatusCode::OK, "{:?}", settings.json());
    let sender = call(
        &app,
        Method::POST,
        &format!("/accounts/{owner_id}/mail-senders"),
        &full,
        Some(sender_body()),
    )
    .await;
    assert_eq!(sender.status, StatusCode::CREATED, "{:?}", sender.json());

    // The same writes stay refused for the read grantee.
    for (method, path, body) in [
        (Method::POST, clients.clone(), client_body("Y")),
        (
            Method::PUT,
            format!("/accounts/{owner_id}/settings"),
            settings_body("Z"),
        ),
        (
            Method::POST,
            format!("/accounts/{owner_id}/mail-senders"),
            sender_body(),
        ),
        (
            Method::PUT,
            format!("{invoices}/{invoice_id}"),
            invoice_body(client_id),
        ),
    ] {
        let reply = call(&app, method, &path, &reader, Some(body)).await;
        assert_eq!(reply.code(), "access.read_only", "{path}");
    }
    let list = call(&app, Method::GET, &clients, &reader, None).await;
    assert_eq!(list.status, StatusCode::OK);

    // A full grantee manages the shared account's grants, including levels.
    let account_grants = format!("/accounts/{owner_id}/grants");
    let listed = call(&app, Method::GET, &account_grants, &full, None).await;
    assert_eq!(listed.status, StatusCode::OK, "{:?}", listed.json());
    assert_eq!(listed.json().as_array().unwrap().len(), 2);
    let shared = call(
        &app,
        Method::POST,
        &account_grants,
        &full,
        Some(json!({ "username": app.username("third"), "level": "full" })),
    )
    .await;
    assert_eq!(shared.status, StatusCode::CREATED, "{:?}", shared.json());
    let third_accounts = call(&app, Method::GET, "/accounts", &third, None).await;
    assert_eq!(third_accounts.json()[1]["permission"], "full");
    // ...but a read grantee cannot.
    let refused = call(&app, Method::GET, &account_grants, &reader, None).await;
    assert_eq!(refused.code(), "access.read_only");

    // Lowering back to read takes effect at once.
    let lowered = call(
        &app,
        Method::PUT,
        &format!("{account_grants}/{full_id}"),
        &owner,
        Some(json!({ "level": "read" })),
    )
    .await;
    assert_eq!(lowered.json()["level"], "read");
    let again = call(&app, Method::POST, &clients, &full, Some(client_body("Q"))).await;
    assert_eq!(again.code(), "access.read_only");

    // Guards: owner cannot be granted, level validated, unknown grant, leaving.
    let to_owner = call(
        &app,
        Method::POST,
        &account_grants,
        &third,
        Some(json!({ "username": app.username("owner") })),
    )
    .await;
    assert_eq!(to_owner.code(), "grant.self");
    let bad = call(
        &app,
        Method::POST,
        &grants,
        &owner,
        Some(json!({ "username": app.username("third"), "level": "admin" })),
    )
    .await;
    assert_eq!(
        bad.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{:?}",
        bad.json()
    );
    assert_eq!(bad.code(), "grant.level_invalid");
    let bad_put = call(
        &app,
        Method::PUT,
        &format!("/me/grants/{full_id}"),
        &owner,
        Some(json!({ "level": "" })),
    )
    .await;
    assert_eq!(bad_put.code(), "grant.level_invalid");
    let missing = call(
        &app,
        Method::PUT,
        &format!("/me/grants/{owner_id}"),
        &owner,
        Some(json!({ "level": "full" })),
    )
    .await;
    assert_eq!(missing.code(), "grant.not_found");
    // A read grantee may leave the shared account.
    let leave = call(
        &app,
        Method::DELETE,
        &format!("{account_grants}/{full_id}"),
        &full,
        None,
    )
    .await;
    assert_eq!(leave.status, StatusCode::NO_CONTENT);
    let gone = call(&app, Method::GET, &clients, &full, None).await;
    assert_eq!(gone.code(), "access.denied");
}

#[tokio::test]
async fn existing_grants_default_to_read_and_pure_admin_is_still_forbidden() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    let (owner_id, owner) = app.user(&admin, "owner").await;
    let (reader_id, reader) = app.user(&admin, "reader").await;
    // A row inserted the way the pre-level schema did: no level column given.
    sqlx::query("INSERT INTO account_grants (owner_id, reader_id) VALUES ($1, $2)")
        .bind(owner_id)
        .bind(reader_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let accounts = call(&app, Method::GET, "/accounts", &reader, None).await;
    assert_eq!(accounts.json()[1]["permission"], "read");
    let listed = call(&app, Method::GET, "/me/grants", &owner, None).await;
    assert_eq!(listed.json()[0]["level"], "read");
    let denied = call(
        &app,
        Method::GET,
        &format!("/accounts/{owner_id}/grants"),
        &admin,
        None,
    )
    .await;
    assert_eq!(denied.code(), "access.business_forbidden");
}
