//! Server-assigned numbering of collection notes (issued invoices): fiscal
//! and non-fiscal sequences are independent and seeded from legacy data.

use axum::http::{Method, StatusCode};
use futures_util::future::join_all;
use serde_json::{Value, json};

use super::support::{Reply, TestApp, app};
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

async fn create_received(
    app: &TestApp,
    account: &Account,
    client_id: i64,
    reference: &str,
) -> Reply {
    let mut body = invoice_body("CLIENT-SENT", "2026-11-20", client_id);
    body["direction"] = json!("received");
    body["fiscal"] = json!(false);
    body["supplier_reference"] = json!(reference);
    app.send(
        Method::POST,
        &path(account),
        Some(&account.token),
        None,
        Some(body),
    )
    .await
}

async fn second_client(app: &TestApp, account: &Account) -> i64 {
    let reply = app
        .send(
            Method::POST,
            &format!("/accounts/{}/clients", account.id),
            Some(&account.token),
            None,
            Some(crate::client_body("Other", "j-999")),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()["id"].as_i64().unwrap()
}

#[tokio::test]
async fn payment_notes_have_their_own_sequence_and_ignore_the_number_sent() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    let mut numbers = Vec::new();
    for received in [false, true, true, false, true] {
        if received {
            let reply =
                create_received(&app, &a, a.client_id, &format!("F-{}", numbers.len())).await;
            assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
            let note = reply.json();
            assert_eq!(note["fiscal"], true);
            assert_eq!(note["direction"], "received");
            numbers.push(note["invoice_number"].as_str().unwrap().to_string());
        } else {
            let note = create(&app, &a, json!({})).await;
            numbers.push(note["invoice_number"].as_str().unwrap().to_string());
        }
    }
    assert_eq!(numbers, ["000001", "000001", "000002", "000002", "000003"]);
    // The collection sequences were not touched by the payment notes.
    assert_eq!(preview(&app, &a, "").await, "000003");
    assert_eq!(preview(&app, &a, "?fiscal=false").await, "NF-000001");
    app.cleanup().await;
}

#[tokio::test]
async fn the_payment_note_sequence_is_seeded_per_direction_and_never_from_collection_notes() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    legacy(&app, &a, &["000042"]).await;
    let note = create_received(&app, &a, a.client_id, "F-1").await.json();
    assert_eq!(note["invoice_number"], "000001");
    app.cleanup().await;
}

#[tokio::test]
async fn the_supplier_reference_is_required_unique_per_supplier_and_editable() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    let other = second_client(&app, &a).await;
    let first = create_received(&app, &a, a.client_id, "  SUP-77 ").await;
    assert_eq!(first.status, StatusCode::CREATED, "{:?}", first.json());
    assert_eq!(first.json()["supplier_reference"], "SUP-77");
    assert_eq!(
        create_received(&app, &a, a.client_id, "SUP-77")
            .await
            .code(),
        "invoice.supplier_reference_duplicated"
    );
    // The same reference of another supplier is fine.
    let same = create_received(&app, &a, other, "SUP-77").await;
    assert_eq!(same.status, StatusCode::CREATED, "{:?}", same.json());
    assert_eq!(
        create_received(&app, &a, a.client_id, "  ").await.code(),
        "invoice.supplier_reference_required"
    );
    // Editing changes the reference, never the number; a clash is refused.
    let id = first.json()["id"].as_i64().unwrap();
    let url = format!("{}/{id}", path(&a));
    let mut body = invoice_body("IGNORED", "2026-11-21", a.client_id);
    body["direction"] = json!("received");
    body["supplier_reference"] = json!("SUP-78");
    let edited = app
        .send(Method::PUT, &url, Some(&a.token), None, Some(body.clone()))
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{:?}", edited.json());
    assert_eq!(edited.json()["supplier_reference"], "SUP-78");
    assert_eq!(edited.json()["invoice_number"], "000001");
    let again = create_received(&app, &a, a.client_id, "SUP-79").await;
    let clash_url = format!("{}/{}", path(&a), again.json()["id"]);
    body["supplier_reference"] = json!("SUP-78");
    let clash = app
        .send(Method::PUT, &clash_url, Some(&a.token), None, Some(body))
        .await;
    assert_eq!(clash.code(), "invoice.supplier_reference_duplicated");
    // Collection notes carry no supplier reference.
    let mut issued = invoice_body("X", "2026-11-20", a.client_id);
    issued["supplier_reference"] = json!("SUP-1");
    let note = app
        .send(Method::POST, &path(&a), Some(&a.token), None, Some(issued))
        .await;
    assert_eq!(note.json()["supplier_reference"], Value::Null);
    app.cleanup().await;
}

#[tokio::test]
async fn the_next_number_previews_the_payment_sequence_without_consuming_it() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    for _ in 0..2 {
        assert_eq!(preview(&app, &a, "?direction=received").await, "000001");
        assert_eq!(
            preview(&app, &a, "?direction=received&fiscal=false").await,
            "000001"
        );
        assert_eq!(preview(&app, &a, "?direction=issued").await, "000001");
    }
    create_received(&app, &a, a.client_id, "F-1").await;
    assert_eq!(preview(&app, &a, "?direction=received").await, "000002");
    assert_eq!(preview(&app, &a, "").await, "000001");
    app.cleanup().await;
}

#[tokio::test]
async fn the_number_filter_also_matches_the_supplier_reference() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    create_received(&app, &a, a.client_id, "ABC-555").await;
    create_received(&app, &a, a.client_id, "XYZ-1").await;
    let listed = app
        .send(
            Method::GET,
            &format!("{}?direction=received&number=ABC", path(&a)),
            Some(&a.token),
            None,
            None,
        )
        .await
        .json();
    let listed = listed.as_array().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["supplier_reference"], "ABC-555");
    let by_number = app
        .send(
            Method::GET,
            &format!("{}?direction=received&number=000002", path(&a)),
            Some(&a.token),
            None,
            None,
        )
        .await
        .json();
    assert_eq!(by_number.as_array().unwrap().len(), 1);
    app.cleanup().await;
}

#[tokio::test]
async fn the_payment_is_the_latest_linked_movement_or_null() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    let note = create(&app, &a, json!({})).await;
    let id = note["id"].as_i64().unwrap();
    let get = |id: i64| {
        let url = format!("{}/{id}", path(&a));
        let (app, token) = (&app, a.token.clone());
        async move {
            app.send(Method::GET, &url, Some(&token), None, None)
                .await
                .json()
        }
    };
    assert_eq!(get(id).await["payment"], Value::Null);

    let bank = app
        .send(
            Method::POST,
            &format!("/accounts/{}/bank-accounts", a.id),
            Some(&a.token),
            None,
            Some(json!({ "bank_code": "0134", "alias": "Main", "account_mask": "0134****0001" })),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let import: i64 = sqlx::query_scalar(
        "INSERT INTO statement_imports (owner_id, bank_account_id, format, file_name, file_sha256, \
         status) VALUES ($1, $2, 'BANESCO_TXT', 'a.txt', 'sha', 'COMPLETED') RETURNING id",
    )
    .bind(a.id)
    .bind(bank)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    for (line, booked, reference) in [(1, "2026-11-18", "REF-NEW"), (2, "2026-11-10", "REF-OLD")] {
        let movement: i64 = sqlx::query_scalar(
            "INSERT INTO bank_movements (owner_id, bank_account_id, import_id, booked_on, reference, \
             amount_cents, line_no, fingerprint) VALUES ($1, $2, $3, $4::date, $5, 100, $6, $5) RETURNING id",
        )
        .bind(a.id)
        .bind(bank)
        .bind(import)
        .bind(booked)
        .bind(reference)
        .bind(line)
        .fetch_one(&app.pool)
        .await
        .unwrap();
        // The older movement has the higher id, so the id is not the answer.
        sqlx::query(
            "INSERT INTO invoice_bank_links (owner_id, invoice_id, bank_movement_id) VALUES ($1, $2, $3)",
        )
        .bind(a.id)
        .bind(id)
        .bind(movement)
        .execute(&app.pool)
        .await
        .unwrap();
    }
    let expected = json!({ "date": "2026-11-18", "reference": "REF-NEW" });
    assert_eq!(get(id).await["payment"], expected);
    let listed = app
        .send(Method::GET, &path(&a), Some(&a.token), None, None)
        .await
        .json();
    assert_eq!(listed[0]["payment"], expected);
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

#[tokio::test]
async fn existing_payment_notes_move_their_number_to_the_supplier_reference_and_are_renumbered() {
    use facturas_backend::infrastructure::postgres::{MIGRATOR, connect, migrate};
    let Ok(url) = std::env::var(super::support::TEST_DATABASE_URL) else {
        eprintln!("skipping Postgres migration test: TEST_DATABASE_URL is not set");
        return;
    };
    let admin = connect(&url, 2).await.expect("test database");
    let name = format!("payment_numbering_{}", uuid::Uuid::new_v4().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&admin)
        .await
        .expect("create database");
    let (base, _) = url.rsplit_once('/').expect("database url");
    let pool = connect(&format!("{base}/{name}"), 4)
        .await
        .expect("fresh database");
    MIGRATOR
        .run_to(32, &pool)
        .await
        .expect("migrations up to 0032");

    let mut owners = Vec::new();
    for username in ["legacy-a", "legacy-b"] {
        let owner: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, display_name, password_hash, role) \
             VALUES ($1, $1, 'x', 'user') RETURNING id",
        )
        .bind(username)
        .fetch_one(&pool)
        .await
        .unwrap();
        let mut clients = Vec::new();
        for document in ["J-1", "J-2"] {
            clients.push(
                sqlx::query_scalar::<_, i64>(
                    "INSERT INTO clients (owner_id, name, document_type, document_number) \
                     VALUES ($1, 'Acme', 'RIF', $2) RETURNING id",
                )
                .bind(owner)
                .bind(document)
                .fetch_one(&pool)
                .await
                .unwrap(),
            );
        }
        owners.push((owner, clients));
    }
    let insert = |owner: i64, client: i64, number: &str, date: &str, direction: &'static str| {
        let (pool, number, date) = (pool.clone(), number.to_string(), date.to_string());
        async move {
            sqlx::query_scalar::<_, i64>(
                "INSERT INTO invoices (owner_id, invoice_number, date, client_id, currency_code, \
                 currency_symbol, exchange_rate, rate_currency_code, rate_currency_symbol, direction) \
                 VALUES ($1, $2, $3::date, $4, 'USD', '$', 1, 'VES', 'Bs', $5) RETURNING id",
            )
            .bind(owner)
            .bind(number)
            .bind(date)
            .bind(client)
            .bind(direction)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let (a, a_clients) = (&owners[0].0, &owners[0].1);
    let (b, b_clients) = (&owners[1].0, &owners[1].1);
    // Same hand-typed number for two suppliers is legal before the migration.
    let late = insert(*a, a_clients[0], "F-9", "2026-03-01", "received").await;
    let early = insert(*a, a_clients[0], "F-2", "2026-01-01", "received").await;
    let twin = insert(*a, a_clients[1], "F-9", "2026-02-01", "received").await;
    let other_owner = insert(*b, b_clients[0], "F-9", "2026-01-01", "received").await;
    let issued = insert(*a, a_clients[0], "000007", "2026-01-01", "issued").await;

    migrate(&pool).await.expect("migrations 0033+");

    let row = |id: i64| {
        let pool = pool.clone();
        async move {
            sqlx::query_as::<_, (String, Option<String>)>(
                "SELECT invoice_number, supplier_reference FROM invoices WHERE id = $1",
            )
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(row(early).await, ("000001".into(), Some("F-2".into())));
    assert_eq!(row(twin).await, ("000002".into(), Some("F-9".into())));
    assert_eq!(row(late).await, ("000003".into(), Some("F-9".into())));
    assert_eq!(
        row(other_owner).await,
        ("000001".into(), Some("F-9".into()))
    );
    assert_eq!(row(issued).await, ("000007".into(), None));
    // The payment sequence continues after the renumbered notes.
    let next: i64 = sqlx::query_scalar(
        "INSERT INTO invoice_number_sequences (owner_id, direction, fiscal, last_value) \
         VALUES ($1, 'received', true, 0) ON CONFLICT (owner_id, direction, fiscal) \
         DO UPDATE SET last_value = invoice_number_sequences.last_value + 1 RETURNING last_value",
    )
    .bind(*a)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(next, 4);

    pool.close().await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {name} WITH (FORCE)"
    )))
    .execute(&admin)
    .await
    .expect("drop database");
}

#[tokio::test]
async fn supplier_reference_updates_are_validated_and_numbers_never_change() {
    let Some(app) = app().await else { return };
    let a = account(&app, "owner").await;
    let other = second_client(&app, &a).await;
    let n = create_received(&app, &a, a.client_id, "R-1").await.json();
    let id = n["id"].as_i64().unwrap();
    let url = format!("{}/{id}", path(&a));
    // same reference on own row OK
    let mut body = invoice_body("IGN", "2026-11-21", a.client_id);
    body["direction"] = json!("received");
    body["supplier_reference"] = json!("R-1");
    let r = app
        .send(Method::PUT, &url, Some(&a.token), None, Some(body.clone()))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.json());
    // other supplier has R-1 -> moving client must clash
    let o = create_received(&app, &a, other, "R-1").await;
    assert_eq!(o.status, StatusCode::CREATED);
    body["client_id"] = json!(other);
    let r = app
        .send(Method::PUT, &url, Some(&a.token), None, Some(body.clone()))
        .await;
    assert_eq!(r.code(), "invoice.supplier_reference_duplicated");
    // blank reference on update
    body["client_id"] = json!(a.client_id);
    body["supplier_reference"] = json!("  ");
    let r = app
        .send(Method::PUT, &url, Some(&a.token), None, Some(body))
        .await;
    assert_eq!(r.code(), "invoice.supplier_reference_required");
    // issued update with supplier_reference stays null, number kept
    let iss = create(&app, &a, json!({})).await;
    let iurl = format!("{}/{}", path(&a), iss["id"]);
    let mut ib = invoice_body("IGN", "2026-11-21", a.client_id);
    ib["supplier_reference"] = json!("Z");
    let r = app
        .send(Method::PUT, &iurl, Some(&a.token), None, Some(ib))
        .await;
    assert_eq!(r.json()["supplier_reference"], Value::Null);
    assert_eq!(r.json()["invoice_number"], iss["invoice_number"]);
    // received exports / pdf
    let r = app
        .send(
            Method::GET,
            &format!("{url}/pdf"),
            Some(&a.token),
            None,
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    // blank movement reference -> null
    let bank = app
        .send(
            Method::POST,
            &format!("/accounts/{}/bank-accounts", a.id),
            Some(&a.token),
            None,
            Some(json!({ "bank_code": "0134", "alias": "Main", "account_mask": "0134****0001" })),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let import: i64 = sqlx::query_scalar("INSERT INTO statement_imports (owner_id, bank_account_id, format, file_name, file_sha256, status) VALUES ($1,$2,'BANESCO_TXT','a.txt','sha','COMPLETED') RETURNING id")
        .bind(a.id).bind(bank).fetch_one(&app.pool).await.unwrap();
    let m: i64 = sqlx::query_scalar("INSERT INTO bank_movements (owner_id, bank_account_id, import_id, booked_on, reference, amount_cents, line_no, fingerprint) VALUES ($1,$2,$3,'2026-11-18','   ',100,1,'f') RETURNING id")
        .bind(a.id).bind(bank).bind(import).fetch_one(&app.pool).await.unwrap();
    sqlx::query(
        "INSERT INTO invoice_bank_links (owner_id, invoice_id, bank_movement_id) VALUES ($1,$2,$3)",
    )
    .bind(a.id)
    .bind(id)
    .bind(m)
    .execute(&app.pool)
    .await
    .unwrap();
    let g = app
        .send(Method::GET, &url, Some(&a.token), None, None)
        .await
        .json();
    assert_eq!(g["payment"], json!({"date":"2026-11-18","reference":null}));
    app.cleanup().await;
}
