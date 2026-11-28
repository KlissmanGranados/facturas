//! Server-assigned numbering of collection notes (issued invoices): fiscal
//! and non-fiscal sequences are independent and seeded from legacy data.

use axum::http::{Method, StatusCode};
use futures_util::future::join_all;
use serde_json::{Value, json};

use super::support::{TestApp, app};
use crate::{invoice_body, owner_with_client};

struct Account {
    id: i64,
    token: String,
    client_id: i64,
}

async fn account(app: &TestApp, name: &str) -> Account {
    let (_, admin_token) = app.admin().await;
    let (id, token, client_id) = owner_with_client(app, &admin_token, name).await;
    Account {
        id,
        token,
        client_id,
    }
}

fn path(account: &Account) -> String {
    format!("/accounts/{}/invoices", account.id)
}

async fn create(app: &TestApp, account: &Account, extra: Value) -> Value {
    let mut body = invoice_body("CLIENT-SENT", "2026-11-20", account.client_id);
    for (key, value) in extra.as_object().unwrap() {
        body[key] = value.clone();
    }
    let reply = app
        .send(
            Method::POST,
            &path(account),
            Some(&account.token),
            None,
            Some(body),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()
}

async fn preview(app: &TestApp, account: &Account, query: &str) -> String {
    let reply = app
        .send(
            Method::GET,
            &format!("{}/next-number{query}", path(account)),
            Some(&account.token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()["invoice_number"].as_str().unwrap().to_string()
}

/// Makes the account look like it had `numbers` before the counters existed:
/// stored issued invoices, no counter rows.
async fn legacy(app: &TestApp, account: &Account, numbers: &[&str]) {
    for number in numbers {
        let created = create(app, account, json!({})).await;
        sqlx::query("UPDATE invoices SET invoice_number = $2 WHERE id = $1")
            .bind(created["id"].as_i64().unwrap())
            .bind(number)
            .execute(&app.pool)
            .await
            .unwrap();
    }
    sqlx::query("DELETE FROM invoice_number_sequences WHERE owner_id = $1")
        .bind(account.id)
        .execute(&app.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn fiscal_and_non_fiscal_sequences_are_independent_and_continue_legacy_numbers() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    legacy(&app, &a, &["000042"]).await;
    let mut numbers = Vec::new();
    for fiscal in [true, false, true, false] {
        let note = create(&app, &a, json!({ "fiscal": fiscal })).await;
        assert_eq!(note["fiscal"], fiscal);
        numbers.push(note["invoice_number"].as_str().unwrap().to_string());
    }
    assert_eq!(numbers, ["000043", "NF-000001", "000044", "NF-000002"]);
    app.cleanup().await;
}

#[tokio::test]
async fn the_fiscal_sequence_is_seeded_from_the_highest_trailing_number() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    legacy(&app, &a, &["000042", "F-000050"]).await;
    let note = create(&app, &a, json!({})).await;
    assert_eq!(note["invoice_number"], "000051");
    assert_eq!(note["fiscal"], true);
    app.cleanup().await;
}

#[tokio::test]
async fn a_number_sent_for_a_collection_note_is_ignored_and_fiscal_defaults_to_true() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    let note = create(&app, &a, json!({ "invoice_number": "HAND-9" })).await;
    assert_eq!(note["invoice_number"], "000001");
    assert_eq!(note["fiscal"], true);
    let blank = create(&app, &a, json!({ "invoice_number": "" })).await;
    assert_eq!(blank["invoice_number"], "000002");
    app.cleanup().await;
}

#[tokio::test]
async fn updating_never_changes_the_number_or_the_fiscal_flag() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    let note = create(&app, &a, json!({ "fiscal": false })).await;
    let id = note["id"].as_i64().unwrap();
    assert_eq!(note["invoice_number"], "NF-000001");
    let mut body = invoice_body("OTHER-1", "2026-11-21", a.client_id);
    body["fiscal"] = json!(true);
    body["notes"] = json!("edited");
    let updated = app
        .send(
            Method::PUT,
            &format!("{}/{id}", path(&a)),
            Some(&a.token),
            None,
            Some(body),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    let updated = updated.json();
    assert_eq!(updated["invoice_number"], "NF-000001");
    assert_eq!(updated["fiscal"], false);
    assert_eq!(updated["notes"], "edited");
    let listed = app
        .send(Method::GET, &path(&a), Some(&a.token), None, None)
        .await
        .json();
    assert_eq!(listed[0]["fiscal"], false);
    app.cleanup().await;
}

#[tokio::test]
async fn the_next_number_previews_each_sequence_without_consuming_it() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    legacy(&app, &a, &["000007"]).await;
    for _ in 0..2 {
        assert_eq!(preview(&app, &a, "").await, "000008");
        assert_eq!(preview(&app, &a, "?fiscal=true").await, "000008");
        assert_eq!(preview(&app, &a, "?fiscal=false").await, "NF-000001");
    }
    assert_eq!(
        create(&app, &a, json!({ "fiscal": false })).await["invoice_number"],
        "NF-000001"
    );
    assert_eq!(preview(&app, &a, "?fiscal=false").await, "NF-000002");
    assert_eq!(preview(&app, &a, "?fiscal=true").await, "000008");
    assert_eq!(
        create(&app, &a, json!({})).await["invoice_number"],
        "000008"
    );
    assert_eq!(preview(&app, &a, "").await, "000009");
    app.cleanup().await;
}

#[tokio::test]
async fn payment_notes_keep_their_hand_typed_number_and_are_always_fiscal() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    let mut body = invoice_body("SUP-77", "2026-11-20", a.client_id);
    body["direction"] = json!("received");
    body["fiscal"] = json!(false);
    let url = path(&a);
    let send = |body: Value| app.send(Method::POST, &url, Some(&a.token), None, Some(body));
    let created = send(body.clone()).await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    assert_eq!(created.json()["invoice_number"], "SUP-77");
    assert_eq!(created.json()["fiscal"], true);
    let duplicate = send(body.clone()).await;
    assert_eq!(duplicate.code(), "invoice.number_duplicated");
    body["invoice_number"] = json!("  ");
    assert_eq!(send(body).await.code(), "invoice.number_required");
    // Payment notes never consume the collection note sequence.
    assert_eq!(preview(&app, &a, "").await, "000001");
    app.cleanup().await;
}

#[tokio::test]
async fn concurrent_creations_get_distinct_numbers() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    let url = path(&a);
    let replies = join_all((0..10).map(|_| {
        app.send(
            Method::POST,
            &url,
            Some(&a.token),
            None,
            Some(invoice_body("", "2026-11-20", a.client_id)),
        )
    }))
    .await;
    let mut numbers: Vec<String> = replies
        .iter()
        .map(|reply| {
            assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
            reply.json()["invoice_number"].as_str().unwrap().to_string()
        })
        .collect();
    numbers.sort();
    let expected: Vec<String> = (1..=10).map(|n| format!("{n:06}")).collect();
    assert_eq!(numbers, expected);
    app.cleanup().await;
}

#[tokio::test]
async fn mixed_concurrent_creations_keep_both_sequences_gapless_and_never_reuse_numbers() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    legacy(&app, &a, &["000042"]).await;
    let url = path(&a);
    let replies = join_all((0..24).map(|n| {
        let mut body = invoice_body("", "2026-11-20", a.client_id);
        body["fiscal"] = json!(n % 2 == 0);
        let (app, url, token) = (&app, &url, &a.token);
        async move {
            app.send(Method::POST, url, Some(token), None, Some(body))
                .await
        }
    }))
    .await;
    let mut fiscal = Vec::new();
    let mut non_fiscal = Vec::new();
    for reply in &replies {
        assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
        let note = reply.json();
        let number = note["invoice_number"].as_str().unwrap().to_string();
        if note["fiscal"] == true {
            fiscal.push(number);
        } else {
            non_fiscal.push(number);
        }
    }
    fiscal.sort();
    non_fiscal.sort();
    let expected_fiscal: Vec<String> = (43..=54).map(|n| format!("{n:06}")).collect();
    let expected_non_fiscal: Vec<String> = (1..=12).map(|n| format!("NF-{n:06}")).collect();
    assert_eq!(fiscal, expected_fiscal);
    assert_eq!(non_fiscal, expected_non_fiscal);

    // Deleting the latest note never rewinds the counter.
    let last = create(&app, &a, json!({ "fiscal": true })).await;
    assert_eq!(last["invoice_number"], "000055");
    let deleted = app
        .send(
            Method::DELETE,
            &format!("{url}/{}", last["id"]),
            Some(&a.token),
            None,
            None,
        )
        .await;
    assert!(deleted.status.is_success(), "{:?}", deleted.json());
    let next = create(&app, &a, json!({ "fiscal": true })).await;
    assert_eq!(next["invoice_number"], "000056");
    app.cleanup().await;
}
