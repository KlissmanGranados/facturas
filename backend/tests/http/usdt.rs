//! USDT as a currency: 4-letter codes, the Binance P2P rate and the rate
//! source snapshot on invoices.

use axum::http::{Method, StatusCode};
use chrono::Utc;
use facturas_backend::application::ports::ExchangeRateRepository;
use facturas_backend::domain::exchange_rate::{CurrencyPair, RateQuote, RateSource};
use facturas_backend::infrastructure::postgres::exchange_rates::PgExchangeRateRepository;
use serde_json::{Value, json};

use crate::support::{EXCHANGE_RATES, app};
use crate::{invoice_body, owner_with_client};

fn usdt_invoice(client_id: i64) -> Value {
    let mut body = invoice_body("1", "2026-03-10", client_id);
    body["currency_code"] = json!("USDT");
    body["currency_symbol"] = json!("₮");
    body["rate_currency_code"] = json!("VES");
    body["rate_currency_symbol"] = json!("Bs");
    // USDT per... the rate is units of the note's currency per 1 unit of the
    // reference currency (here 1 VES). Full precision is kept as sent; only
    // amounts round to 2 decimals.
    body["exchange_rate"] = json!(1.0 / 1084.4995);
    body["exchange_rate_source"] = json!("binance_p2p");
    body
}

#[tokio::test]
async fn an_invoice_in_usdt_referenced_to_ves_stores_and_returns_the_rate_source() {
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
            Some(usdt_invoice(client_id)),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let id = created.json()["id"].as_i64().unwrap();

    let fetched = app
        .send(
            Method::GET,
            &format!("{path}/{id}"),
            Some(&token),
            None,
            None,
        )
        .await;
    assert_eq!(fetched.status, StatusCode::OK);
    let body = fetched.json();
    assert_eq!(body["currency_code"], "USDT");
    assert_eq!(body["rate_currency_code"], "VES");
    assert_eq!(body["exchange_rate"], json!(1.0 / 1084.4995));
    assert_eq!(body["exchange_rate_source"], "binance_p2p");
    // 2 x 50 = 100 USDT, + 16% IVA, rounded to 2 decimals.
    assert_eq!(body["total"], json!(116.0));
    assert_eq!(body["total_in_rate_currency"], json!(125_801.94));

    // The source is optional: a hand-typed rate stores none.
    let mut manual = usdt_invoice(client_id);
    manual["invoice_number"] = json!("2");
    manual
        .as_object_mut()
        .unwrap()
        .remove("exchange_rate_source");
    let created = app
        .send(Method::POST, &path, Some(&token), None, Some(manual))
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    assert_eq!(created.json()["exchange_rate_source"], Value::Null);

    // A VES note referenced to USDT carries the P2P rate as VES per 1 USDT.
    let mut in_ves = usdt_invoice(client_id);
    in_ves["invoice_number"] = json!("3");
    in_ves["currency_code"] = json!("VES");
    in_ves["currency_symbol"] = json!("Bs");
    in_ves["rate_currency_code"] = json!("USDT");
    in_ves["rate_currency_symbol"] = json!("₮");
    in_ves["exchange_rate"] = json!(1084.4995);
    let created = app
        .send(Method::POST, &path, Some(&token), None, Some(in_ves))
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    assert_eq!(created.json()["exchange_rate"], json!(1084.4995));
    assert_eq!(created.json()["exchange_rate_source"], "binance_p2p");
    assert_eq!(created.json()["total_in_rate_currency"], json!(0.11));

    // Editing replaces the snapshot.
    let mut edited = usdt_invoice(client_id);
    edited["exchange_rate_source"] = json!("bcv");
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
    assert_eq!(updated.json()["exchange_rate_source"], "bcv");
    app.cleanup().await;
}

#[tokio::test]
async fn an_unknown_rate_source_is_rejected_and_a_same_currency_note_keeps_none() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let path = format!("/accounts/{owner_id}/invoices");

    let mut bad = usdt_invoice(client_id);
    bad["exchange_rate_source"] = json!("coinbase");
    let rejected = app
        .send(Method::POST, &path, Some(&token), None, Some(bad))
        .await;
    assert_eq!(rejected.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(rejected.code(), "invoice.exchange_rate_invalid");

    let mut same = usdt_invoice(client_id);
    same["currency_code"] = json!("USDT");
    same["rate_currency_code"] = json!("USDT");
    same["rate_currency_symbol"] = json!("₮");
    let created = app
        .send(Method::POST, &path, Some(&token), None, Some(same))
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    assert_eq!(created.json()["exchange_rate_source"], Value::Null);
    app.cleanup().await;
}

#[tokio::test]
async fn four_letter_codes_are_stored_in_every_currency_column() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, token, _) = owner_with_client(&app, &admin_token, "owner").await;

    // settings.currency_code
    let settings = app
        .send(
            Method::PUT,
            &format!("/accounts/{owner_id}/settings"),
            Some(&token),
            None,
            Some(
                json!({ "currency_code": "usdt", "currency_symbol": "₮", "theme": "dark", "locale": "es" }),
            ),
        )
        .await;
    assert_eq!(settings.status, StatusCode::OK, "{:?}", settings.json());
    assert_eq!(settings.json()["currency_code"], "USDT");

    // bank_accounts.currency_code
    let account = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/bank-accounts"),
            Some(&token),
            None,
            Some(json!({ "bank_code": "0134", "alias": "Binance", "currency_code": "usdt" })),
        )
        .await;
    assert_eq!(account.status, StatusCode::CREATED, "{:?}", account.json());
    assert_eq!(account.json()["currency_code"], "USDT");
    let too_long = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/bank-accounts"),
            Some(&token),
            None,
            Some(json!({ "bank_code": "0134", "alias": "X", "currency_code": "USDTX" })),
        )
        .await;
    assert_eq!(too_long.status, StatusCode::UNPROCESSABLE_ENTITY);

    // withholdings.subtrahend_currency_code
    let withholding = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/withholdings"),
            Some(&token),
            None,
            Some(json!({
                "name": "Ret. USDT", "rate": 3.0, "subtrahend": 5.0,
                "subtrahend_currency_code": "usdt", "subtrahend_currency_symbol": "₮"
            })),
        )
        .await;
    assert_eq!(
        withholding.status,
        StatusCode::CREATED,
        "{:?}",
        withholding.json()
    );
    assert_eq!(withholding.json()["subtrahend_currency_code"], "USDT");
    app.cleanup().await;
}

#[tokio::test]
async fn usdt_ves_is_suggested_from_binance_p2p_and_stored_with_its_source() {
    let Some(app) = app().await else { return };
    let _guard = EXCHANGE_RATES.lock().await;
    sqlx::query(
        "DELETE FROM exchange_rates WHERE (from_currency, to_currency) IN (('USDT','VES'),('USD','VES'))",
    )
    .execute(&app.pool)
    .await
    .unwrap();
    let (_, admin) = app.admin().await;
    app.binance_p2p.answer(Ok(1084.4995));
    let reply = app
        .send(
            Method::GET,
            "/exchange-rates/suggestion?from=usdt&to=ves",
            Some(&admin),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["rate"], json!(1084.4995));
    assert_eq!(reply.json()["from"], "USDT");
    assert_eq!((app.binance_p2p.calls(), app.bcv.calls()), (1, 0));

    let source: String = sqlx::query_scalar(
        "SELECT source FROM exchange_rates WHERE from_currency = 'USDT' AND to_currency = 'VES'",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(source, "BINANCE_P2P");

    // USD/VES still goes to the BCV.
    app.bcv.answer(Ok(36.5));
    let usd = app
        .send(
            Method::GET,
            "/exchange-rates/suggestion?from=USD&to=VES",
            Some(&admin),
            None,
            None,
        )
        .await;
    assert_eq!(usd.json()["rate"], json!(36.5));
    assert_eq!((app.binance_p2p.calls(), app.bcv.calls()), (1, 1));

    // The repository accepts the new source directly as well.
    let repository = PgExchangeRateRepository::new(app.pool.clone());
    let pair = CurrencyPair::parse("USDT", "VES").unwrap();
    repository
        .insert(
            RateSource::BinanceP2p,
            &RateQuote {
                from: "USDT".into(),
                to: "VES".into(),
                rate: 1090.0,
                source: "x".into(),
                source_url: "https://p2p.example/".into(),
                fetched_at: Utc::now() + chrono::Duration::seconds(5),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        repository.latest(&pair).await.unwrap().unwrap().rate,
        1090.0
    );
    sqlx::query("DELETE FROM exchange_rates WHERE from_currency = 'USDT'")
        .execute(&app.pool)
        .await
        .unwrap();
    app.cleanup().await;
}
