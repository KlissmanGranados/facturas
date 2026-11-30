use axum::http::{Method, StatusCode};
use serde_json::json;

use crate::support::{TestApp, app};

const TAX_UNITS: &str = "/tax-units";
/// Far in the future, so these rows never collide with real or seeded ones.
const OWN_DATE: &str = "2999-01-01";

async fn clear(app: &TestApp) {
    sqlx::query("DELETE FROM tax_units WHERE valid_from >= '2900-01-01'")
        .execute(&app.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_list_holds_both_seeded_values_newest_first_for_any_user() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    let (_, user) = app.user(&admin, "plain").await;
    let reply = app
        .send(Method::GET, TAX_UNITS, Some(&user), None, None)
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    let list = reply.json();
    let list = list.as_array().unwrap();
    let find = |date: &str| {
        list.iter()
            .position(|unit| unit["valid_from"] == date)
            .unwrap_or_else(|| panic!("{date} missing"))
    };
    let (older, newer) = (find("2023-01-01"), find("2025-06-02"));
    assert!(newer < older);
    assert_eq!(list[older]["value"], 9.0);
    assert_eq!(list[older]["source"], "seed");
    assert_eq!(list[newer]["value"], 43.0);
    assert_eq!(
        list[newer]["gazette_ref"],
        "Gaceta Oficial 43.140, Providencia SNAT/2025/000048"
    );
    let unauthenticated = app.send(Method::GET, TAX_UNITS, None, None, None).await;
    assert_eq!(unauthenticated.status, StatusCode::UNAUTHORIZED);
    app.cleanup().await;
}

#[tokio::test]
async fn the_value_on_a_date_follows_the_history() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    for (date, value) in [("2025-06-01", 9.0), ("2025-06-02", 43.0)] {
        let reply = app
            .send(
                Method::GET,
                &format!("{TAX_UNITS}/on/{date}"),
                Some(&admin),
                None,
                None,
            )
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{date}");
        assert_eq!(reply.json()["value"], value, "{date}");
    }
    let before = app
        .send(
            Method::GET,
            &format!("{TAX_UNITS}/on/2022-12-31"),
            Some(&admin),
            Some("en"),
            None,
        )
        .await;
    assert_eq!(before.code(), "tax_unit.unavailable");
    assert!(before.message().contains("2022-12-31"));
    let malformed = app
        .send(
            Method::GET,
            &format!("{TAX_UNITS}/on/not-a-date"),
            Some(&admin),
            None,
            None,
        )
        .await;
    assert_eq!(malformed.code(), "tax_unit.date_invalid");
    app.cleanup().await;
}

#[tokio::test]
async fn an_admin_registers_a_value_that_then_applies_and_others_cannot() {
    let Some(app) = app().await else { return };
    clear(&app).await;
    let (_, admin) = app.admin().await;
    let (_, user) = app.user(&admin, "plain").await;
    let body = json!({"valid_from": OWN_DATE, "value": 77.5, "gazette_ref": "Gaceta X"});

    let forbidden = app
        .send(
            Method::POST,
            TAX_UNITS,
            Some(&user),
            None,
            Some(body.clone()),
        )
        .await;
    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);
    assert_eq!(forbidden.code(), "access.admin_required");

    let created = app
        .send(
            Method::POST,
            TAX_UNITS,
            Some(&admin),
            None,
            Some(body.clone()),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let unit = created.json();
    assert_eq!(unit["valid_from"], OWN_DATE);
    assert_eq!(unit["value"], 77.5);
    assert_eq!(unit["source"], "manual");
    let id = unit["id"].as_i64().unwrap();

    let on = app
        .send(
            Method::GET,
            &format!("{TAX_UNITS}/on/2999-06-01"),
            Some(&user),
            None,
            None,
        )
        .await;
    assert_eq!(on.json()["value"], 77.5);

    let duplicate = app
        .send(Method::POST, TAX_UNITS, Some(&admin), None, Some(body))
        .await;
    assert_eq!(duplicate.status, StatusCode::CONFLICT);
    assert_eq!(duplicate.code(), "tax_unit.date_duplicated");

    let invalid = app
        .send(
            Method::POST,
            TAX_UNITS,
            Some(&admin),
            None,
            Some(json!({"valid_from": "2999-02-01", "value": 0})),
        )
        .await;
    assert_eq!(invalid.code(), "tax_unit.value_invalid");

    let url = format!("{TAX_UNITS}/{id}");
    let denied = app
        .send(Method::DELETE, &url, Some(&user), None, None)
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    let deleted = app
        .send(Method::DELETE, &url, Some(&admin), None, None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let again = app
        .send(Method::DELETE, &url, Some(&admin), None, None)
        .await;
    assert_eq!(again.code(), "tax_unit.not_found");
    clear(&app).await;
    app.cleanup().await;
}
