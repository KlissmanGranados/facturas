//! Notes that fix their item prices in the base currency.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::support::app;
use crate::{invoice_body, owner_with_client};

fn base_note(client_id: i64) -> Value {
    let mut body = invoice_body("1", "2026-11-20", client_id);
    body["currency_code"] = json!("VES");
    body["currency_symbol"] = json!("Bs");
    body["rate_currency_code"] = json!("USD");
    body["rate_currency_symbol"] = json!("$");
    body["exchange_rate"] = json!(40.0);
    body["taxes"] = json!([]);
    body["amounts_in"] = json!("base");
    body["items"] = json!([{
        "description": "Service", "quantity": 2.0,
        "unit_price": 1.0, "base_unit_price": 10.0
    }]);
    body
}

#[tokio::test]
async fn a_base_note_is_converted_stored_and_read_back_and_edits_recompute_from_base() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let path = format!("/accounts/{owner_id}/invoices");

    let created = app
        .send(
            Method::POST,
            &path,
            Some(&token),
            None,
            Some(base_note(client_id)),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let id = created.json()["id"].as_i64().unwrap();

    let read = app
        .send(
            Method::GET,
            &format!("{path}/{id}"),
            Some(&token),
            None,
            None,
        )
        .await
        .json();
    assert_eq!(read["amounts_in"], "base");
    assert_eq!(read["items"][0]["base_unit_price"], 10.0);
    // The client-sent unit_price (1.0) is ignored: 10 USD at 40 VES per USD.
    assert_eq!(read["items"][0]["unit_price"], 400.0);
    assert_eq!(read["items"][0]["subtotal"], 800.0);
    assert_eq!(read["subtotal"], 800.0);
    assert_eq!(read["total"], 800.0);

    // A new rate recomputes from the stored base price, not the converted one.
    let mut edited = base_note(client_id);
    edited["exchange_rate"] = json!(50.0);
    edited["items"][0]["unit_price"] = json!(400.0);
    let updated = app
        .send(
            Method::PUT,
            &format!("{path}/{id}"),
            Some(&token),
            None,
            Some(edited),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    let updated = updated.json();
    assert_eq!(updated["items"][0]["base_unit_price"], 10.0);
    assert_eq!(updated["items"][0]["unit_price"], 500.0);
    assert_eq!(updated["total"], 1000.0);

    // Back to invoice mode: the base price is cleared and unit_price is taken as sent.
    let mut plain = base_note(client_id);
    plain["amounts_in"] = json!("invoice");
    plain["items"][0]["unit_price"] = json!(123.0);
    let plain = app
        .send(
            Method::PUT,
            &format!("{path}/{id}"),
            Some(&token),
            None,
            Some(plain),
        )
        .await
        .json();
    assert_eq!(plain["amounts_in"], "invoice");
    assert!(plain["items"][0]["base_unit_price"].is_null());
    assert_eq!(plain["items"][0]["unit_price"], 123.0);
}

#[tokio::test]
async fn a_base_note_needs_base_prices_and_two_different_currencies() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let path = format!("/accounts/{owner_id}/invoices");

    let mut missing = base_note(client_id);
    missing["items"][0]["base_unit_price"] = Value::Null;
    let reply = app
        .send(Method::POST, &path, Some(&token), None, Some(missing))
        .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.code(), "invoice.base_price_required");

    let mut negative = base_note(client_id);
    negative["items"][0]["base_unit_price"] = json!(-1.0);
    let reply = app
        .send(Method::POST, &path, Some(&token), None, Some(negative))
        .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.code(), "invoice.unit_price_invalid");

    let mut same = base_note(client_id);
    same["rate_currency_code"] = json!("ves");
    let reply = app
        .send(Method::POST, &path, Some(&token), Some("en"), Some(same))
        .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.code(), "invoice.base_currency_same");
}

#[tokio::test]
async fn an_invoice_mode_note_and_legacy_rows_behave_as_before() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let path = format!("/accounts/{owner_id}/invoices");

    // No amounts_in sent: invoice mode; a stray base price is dropped.
    let mut body = invoice_body("1", "2026-11-20", client_id);
    body["items"][0]["base_unit_price"] = json!(9.0);
    let created = app
        .send(Method::POST, &path, Some(&token), None, Some(body))
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let created = created.json();
    assert_eq!(created["amounts_in"], "invoice");
    assert!(created["items"][0]["base_unit_price"].is_null());
    assert_eq!(created["items"][0]["unit_price"], 50.0);
    assert_eq!(created["subtotal"], 100.0);

    // A row written without the new columns (as before migration 0040) reads as invoice.
    let id = created["id"].as_i64().unwrap();
    sqlx::query("UPDATE invoice_items SET base_unit_price = NULL WHERE invoice_id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .unwrap();
    let legacy: i64 = sqlx::query_scalar(
        "INSERT INTO invoices (owner_id, invoice_number, date, client_id, currency_code, currency_symbol, \
         exchange_rate, rate_currency_code, rate_currency_symbol) \
         SELECT owner_id, 'LEGACY', date, client_id, currency_code, currency_symbol, exchange_rate, \
         rate_currency_code, rate_currency_symbol FROM invoices WHERE id = $1 RETURNING id",
    )
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let read = app
        .send(
            Method::GET,
            &format!("{path}/{legacy}"),
            Some(&token),
            None,
            None,
        )
        .await;
    assert_eq!(read.status, StatusCode::OK, "{:?}", read.json());
    assert_eq!(read.json()["amounts_in"], "invoice");
}

#[tokio::test]
async fn an_unknown_amounts_in_is_rejected() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let mut body = base_note(client_id);
    body["amounts_in"] = json!("bogus");
    let reply = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/invoices"),
            Some(&token),
            None,
            Some(body),
        )
        .await;
    assert!(reply.status.is_client_error(), "{:?}", reply.json());
}
