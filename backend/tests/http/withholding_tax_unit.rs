//! ISLR withholdings whose subtrahend is computed from the U.T.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::support::app;
use crate::{invoice_body, owner_with_client};

fn ves_invoice(date: &str, client_id: i64, withholdings: Value) -> Value {
    let mut body = invoice_body("1", date, client_id);
    body["currency_code"] = json!("VES");
    body["currency_symbol"] = json!("Bs");
    body["rate_currency_code"] = json!("USD");
    body["rate_currency_symbol"] = json!("$");
    body["exchange_rate"] = json!(36.5);
    body["taxes"] = json!([]);
    body["items"] = json!([{ "description": "Service", "quantity": 1.0, "unit_price": 10000.0 }]);
    body["withholdings"] = withholdings;
    body
}

#[tokio::test]
async fn a_tax_unit_withholding_is_stored_in_the_catalog_and_computed_on_the_issue_date() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let catalog = format!("/accounts/{owner_id}/withholdings");

    let created = app
        .send(
            Method::POST,
            &catalog,
            Some(&token),
            None,
            Some(json!({
                "name": "Ret. ISLR", "rate": 3.0,
                "subtrahend_kind": "tax_unit_factor", "subtrahend_factor": 83.3334,
                "subtrahend": 999.0, "subtrahend_currency_code": "USD", "subtrahend_currency_symbol": "$"
            })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let withholding = created.json();
    assert_eq!(withholding["subtrahend_kind"], "tax_unit_factor");
    assert_eq!(withholding["subtrahend_factor"], 83.3334);
    // The fixed amount is ignored for this kind.
    assert_eq!(withholding["subtrahend"], Value::Null);
    assert_eq!(withholding["subtrahend_currency_code"], Value::Null);
    let id = withholding["id"].as_i64().unwrap();

    for bad in [json!(0.0), json!(-1.0), Value::Null] {
        let rejected = app
            .send(
                Method::POST,
                &catalog,
                Some(&token),
                None,
                Some(json!({ "name": "Ret. Z", "rate": 3.0, "subtrahend_kind": "tax_unit_factor", "subtrahend_factor": bad })),
            )
            .await;
        assert_eq!(rejected.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(rejected.code(), "withholding.factor_invalid");
    }

    // Clients that predate the kind keep working: an amount is a fixed one.
    let legacy = app
        .send(
            Method::POST,
            &catalog,
            Some(&token),
            None,
            Some(json!({ "name": "Ret. Fija", "rate": 3.0, "subtrahend": 400.0, "subtrahend_currency_code": "VES", "subtrahend_currency_symbol": "Bs" })),
        )
        .await;
    assert_eq!(legacy.json()["subtrahend_kind"], "fixed");
    assert_eq!(legacy.json()["subtrahend_factor"], Value::Null);
    let plain = app
        .send(
            Method::POST,
            &catalog,
            Some(&token),
            None,
            Some(json!({ "name": "Ret. IVA", "rate": 75.0 })),
        )
        .await;
    assert_eq!(plain.json()["subtrahend_kind"], "none");

    let invoices = format!("/accounts/{owner_id}/invoices");
    let line = json!({
        "withholding_id": id, "name": "Ret. ISLR", "rate": 3.0, "base": "subtotal",
        "subtrahend_kind": "tax_unit_factor", "subtrahend_factor": 83.3334,
        // Neither is trusted: the server resolves the U.T. itself.
        "subtrahend": 999.0, "subtrahend_currency_code": "VES", "subtrahend_currency_symbol": "Bs",
        "tax_unit_value": 1.0
    });
    let issued = app
        .send(
            Method::POST,
            &invoices,
            Some(&token),
            None,
            Some(ves_invoice("2026-11-29", client_id, json!([line.clone()]))),
        )
        .await;
    assert_eq!(issued.status, StatusCode::CREATED, "{:?}", issued.json());
    let invoice_id = issued.json()["id"].as_i64().unwrap();
    let stored = app
        .send(
            Method::GET,
            &format!("{invoices}/{invoice_id}"),
            Some(&token),
            None,
            None,
        )
        .await
        .json();
    let row = &stored["withholdings"][0];
    assert_eq!(row["subtrahend_kind"], "tax_unit_factor");
    assert_eq!(row["subtrahend_factor"], 83.3334);
    assert_eq!(row["tax_unit_value"], 43.0);
    assert_eq!(row["subtrahend"], 107.5);
    assert_eq!(row["subtrahend_currency_code"], "VES");
    assert_eq!(row["subtrahend_currency_symbol"], "Bs");
    assert_eq!(row["subtrahend_converted"], 107.5);
    assert_eq!(row["amount"], 192.5);
    assert_eq!(stored["withholdings_total"], 192.5);

    // An earlier date takes the U.T. in force then.
    let mut older = ves_invoice("2025-06-01", client_id, json!([line.clone()]));
    older["invoice_number"] = json!("2");
    let older = app
        .send(Method::POST, &invoices, Some(&token), None, Some(older))
        .await
        .json();
    assert_eq!(older["withholdings"][0]["tax_unit_value"], 9.0);
    assert_eq!(older["withholdings"][0]["subtrahend"], 22.5);
    assert_eq!(older["withholdings"][0]["amount"], 277.5);

    // No U.T. for the date is an error, never 0.
    let unavailable = app
        .send(
            Method::POST,
            &invoices,
            Some(&token),
            Some("en"),
            Some(ves_invoice("2022-12-31", client_id, json!([line.clone()]))),
        )
        .await;
    assert_eq!(unavailable.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unavailable.code(), "tax_unit.unavailable");

    // VES must be convertible: neither the invoice nor the rate currency.
    let mut euro = ves_invoice("2026-11-29", client_id, json!([line]));
    euro["currency_code"] = json!("EUR");
    euro["currency_symbol"] = json!("E");
    let rejected = app
        .send(Method::POST, &invoices, Some(&token), None, Some(euro))
        .await;
    assert_eq!(rejected.code(), "invoice.subtrahend_currency_unavailable");
    app.cleanup().await;
}
