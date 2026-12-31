use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::support::{Reply, TestApp, app};

struct Owner {
    id: i64,
    token: String,
    admin_token: String,
    client_id: i64,
    bank_account_id: i64,
    import_id: i64,
    next_line: i32,
}

async fn call(
    app: &TestApp,
    token: &str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Reply {
    app.send(method, path, Some(token), Some("en"), body).await
}

/// An owner with a client, a VES bank account and an empty statement import.
async fn owner(app: &TestApp, name: &str) -> Owner {
    let (_, admin_token) = app.admin().await;
    owner_under(app, admin_token, name).await
}

async fn owner_under(app: &TestApp, admin_token: String, name: &str) -> Owner {
    let (id, token) = app.user(&admin_token, name).await;
    let client = call(
        app,
        &token,
        Method::POST,
        &format!("/accounts/{id}/clients"),
        Some(json!({
            "name": "Acme", "document_type": "RIF", "document_number": "j-123",
            "email": "", "phone": "", "address": "", "city": ""
        })),
    )
    .await;
    assert_eq!(client.status, StatusCode::CREATED, "{:?}", client.json());
    let account = call(
        app,
        &token,
        Method::POST,
        &format!("/accounts/{id}/bank-accounts"),
        Some(json!({ "bank_code": "0134", "alias": "Main" })),
    )
    .await;
    assert_eq!(account.status, StatusCode::CREATED, "{:?}", account.json());
    let bank_account_id = account.json()["id"].as_i64().unwrap();
    let import_id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO statement_imports (owner_id, bank_account_id, format, file_name, file_sha256, \
         status) VALUES ($1, $2, 'BANESCO_TXT', 'a.txt', $3, 'COMPLETED') RETURNING id",
    )
    .bind(id)
    .bind(bank_account_id)
    .bind(format!("sha-{id}"))
    .fetch_one(&app.pool)
    .await
    .unwrap();
    Owner {
        id,
        token,
        admin_token,
        client_id: client.json()["id"].as_i64().unwrap(),
        bank_account_id,
        import_id,
        next_line: 1,
    }
}

async fn bank_movement(app: &TestApp, owner: &mut Owner, cents: i64) -> i64 {
    let line = owner.next_line;
    owner.next_line += 1;
    let reference = format!("{}{line:04}", owner.id);
    sqlx::query_scalar::<_, i64>(
        "INSERT INTO bank_movements (owner_id, bank_account_id, import_id, booked_on, reference, \
         amount_cents, line_no, fingerprint) \
         VALUES ($1, $2, $3, '2026-09-01', $4, $5, $6, $7) RETURNING id",
    )
    .bind(owner.id)
    .bind(owner.bank_account_id)
    .bind(owner.import_id)
    .bind(&reference)
    .bind(cents)
    .bind(line)
    .bind(format!("fp-{reference}"))
    .fetch_one(&app.pool)
    .await
    .unwrap()
}

async fn invoice(app: &TestApp, owner: &Owner, number: &str) -> i64 {
    let reply = call(
        app,
        &owner.token,
        Method::POST,
        &format!("/accounts/{}/invoices", owner.id),
        Some(json!({
            "direction": "issued", "invoice_number": number, "date": "2026-09-01",
            "client_id": owner.client_id, "notes": "",
            "currency_code": "VES", "currency_symbol": "Bs", "exchange_rate": 40.0,
            "rate_currency_code": "USD", "rate_currency_symbol": "$",
            "items": [ { "description": "Service", "quantity": 1.0, "unit_price": 1000.0 } ],
            "taxes": []
        })),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()["id"].as_i64().unwrap()
}

async fn link_invoice(app: &TestApp, owner: &Owner, invoice_id: i64, bank_id: i64) -> Reply {
    call(
        app,
        &owner.token,
        Method::POST,
        &format!("/accounts/{}/invoices/{invoice_id}/bank-links", owner.id),
        Some(json!({ "movement_id": bank_id })),
    )
    .await
}

async fn pocket(app: &TestApp, owner: &Owner, currency: &str) -> i64 {
    let reply = call(
        app,
        &owner.token,
        Method::POST,
        &format!("/accounts/{}/pockets", owner.id),
        Some(json!({ "name": "Trip", "description": "", "currency_code": currency })),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()["id"].as_i64().unwrap()
}

fn pocket_path(owner: &Owner, pocket_id: i64) -> String {
    format!("/accounts/{}/pockets/{pocket_id}", owner.id)
}

fn movement_path(owner: &Owner, pocket_id: i64, id: i64) -> String {
    format!("{}/movements/{id}", pocket_path(owner, pocket_id))
}

fn body(kind: &str, amount: f64, bank: Option<i64>, confirm: bool) -> Value {
    json!({
        "kind": kind, "booked_on": "2026-12-01", "amount": amount, "description": "Saving",
        "bank_movement_id": bank, "confirm_amount_mismatch": confirm
    })
}

async fn add(app: &TestApp, owner: &Owner, pocket_id: i64, body: Value) -> Reply {
    let path = format!("{}/movements", pocket_path(owner, pocket_id));
    call(app, &owner.token, Method::POST, &path, Some(body)).await
}

async fn added(app: &TestApp, owner: &Owner, pocket_id: i64, body: Value) -> i64 {
    let reply = add(app, owner, pocket_id, body).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()["id"].as_i64().unwrap()
}

async fn edit(app: &TestApp, owner: &Owner, pocket_id: i64, id: i64, body: Value) -> Reply {
    let path = movement_path(owner, pocket_id, id);
    call(app, &owner.token, Method::PUT, &path, Some(body)).await
}

async fn remove(app: &TestApp, owner: &Owner, pocket_id: i64, id: i64) -> Reply {
    let path = movement_path(owner, pocket_id, id);
    call(app, &owner.token, Method::DELETE, &path, None).await
}

async fn balance(app: &TestApp, owner: &Owner, pocket_id: i64) -> i64 {
    let path = pocket_path(owner, pocket_id);
    let reply = call(app, &owner.token, Method::GET, &path, None).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()["balance_cents"].as_i64().unwrap()
}

/// Status, linked invoice and linked pocket of a bank movement as listed.
async fn bank_state(app: &TestApp, owner: &Owner, id: i64) -> (String, Value, Value) {
    let path = format!("/accounts/{}/bank-movements?limit=500", owner.id);
    let reply = call(app, &owner.token, Method::GET, &path, None).await;
    let rows = reply.json();
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"].as_i64() == Some(id))
        .expect("bank movement listed")
        .clone();
    (
        row["reconciliation_status"].as_str().unwrap().to_string(),
        row["linked_invoice_id"].clone(),
        row["linked_pocket_id"].clone(),
    )
}

#[tokio::test]
async fn deposits_and_withdrawals_make_the_balance() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "pkt-balance").await;
    let id = pocket(&app, &owner, "usd").await;
    assert_eq!(balance(&app, &owner, id).await, 0);

    added(&app, &owner, id, body("deposit", 100.5, None, false)).await;
    let taken = add(&app, &owner, id, body("withdrawal", 40.25, None, false)).await;
    assert_eq!(taken.status, StatusCode::CREATED);
    assert_eq!(taken.json()["amount_cents"], -4_025);
    assert_eq!(taken.json()["kind"], "withdrawal");
    assert_eq!(taken.json()["bank_movement"], Value::Null);

    let shown = call(
        &app,
        &owner.token,
        Method::GET,
        &pocket_path(&owner, id),
        None,
    )
    .await;
    let shown = shown.json();
    assert_eq!(shown["currency_code"], "USD");
    assert_eq!(shown["balance"], 60.25);
    assert_eq!(shown["balance_cents"], 6_025);
    assert_eq!(shown["deposited_cents"], 10_050);
    assert_eq!(shown["withdrawn_cents"], 4_025);
    assert_eq!(shown["movement_count"], 2);

    let list = format!("/accounts/{}/pockets", owner.id);
    let listed = call(&app, &owner.token, Method::GET, &list, None).await;
    assert_eq!(listed.json(), json!([shown]));

    let first = format!("{}/movements?limit=1", pocket_path(&owner, id));
    let page = call(&app, &owner.token, Method::GET, &first, None).await;
    assert_eq!(page.json(), json!([taken.json()]));
    let next = call(
        &app,
        &owner.token,
        Method::GET,
        &format!("{first}&offset=1"),
        None,
    )
    .await;
    assert_eq!(next.json()[0]["amount_cents"], 10_050);
}

#[tokio::test]
async fn the_balance_never_goes_below_zero() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "pkt-negative").await;
    let id = pocket(&app, &owner, "USD").await;
    let deposit = added(&app, &owner, id, body("deposit", 100.0, None, false)).await;

    let over = add(&app, &owner, id, body("withdrawal", 100.01, None, false)).await;
    assert_eq!(over.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(over.code(), "pocket.insufficient_funds");
    let taken = added(&app, &owner, id, body("withdrawal", 60.0, None, false)).await;

    let shrunk = edit(
        &app,
        &owner,
        id,
        deposit,
        body("deposit", 59.99, None, false),
    )
    .await;
    assert_eq!(shrunk.code(), "pocket.insufficient_funds");
    let grown = edit(
        &app,
        &owner,
        id,
        taken,
        body("withdrawal", 100.01, None, false),
    )
    .await;
    assert_eq!(grown.code(), "pocket.insufficient_funds");
    let dropped = remove(&app, &owner, id, deposit).await;
    assert_eq!(dropped.code(), "pocket.insufficient_funds");
    assert_eq!(balance(&app, &owner, id).await, 4_000);

    // Exactly zero is fine, and so is deleting once nothing depends on it.
    let all = edit(
        &app,
        &owner,
        id,
        taken,
        body("withdrawal", 100.0, None, false),
    )
    .await;
    assert_eq!(all.status, StatusCode::OK, "{:?}", all.json());
    assert_eq!(balance(&app, &owner, id).await, 0);
    for movement in [taken, deposit] {
        assert_eq!(
            remove(&app, &owner, id, movement).await.status,
            StatusCode::NO_CONTENT
        );
    }
}

fn with_fee(mut body: Value, fee: f64) -> Value {
    body["fee"] = json!(fee);
    body
}

#[tokio::test]
async fn a_fee_reduces_what_a_deposit_adds_but_not_what_a_withdrawal_takes() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "pkt-fee").await;
    let id = pocket(&app, &owner, "USDT").await;

    let saved = add(
        &app,
        &owner,
        id,
        with_fee(body("deposit", 100.0, None, false), 0.5),
    )
    .await;
    assert_eq!(saved.status, StatusCode::CREATED, "{:?}", saved.json());
    let saved = saved.json();
    assert_eq!(saved["amount_cents"], 10_000);
    assert_eq!(saved["fee"], 0.5);
    assert_eq!(saved["fee_cents"], 50);
    assert_eq!(saved["received_cents"], 9_950);
    assert_eq!(saved["balance_change_cents"], 9_950);
    assert_eq!(balance(&app, &owner, id).await, 9_950);

    // What never arrived cannot be withdrawn.
    let over = add(&app, &owner, id, body("withdrawal", 99.51, None, false)).await;
    assert_eq!(over.code(), "pocket.insufficient_funds");
    let taken = add(
        &app,
        &owner,
        id,
        with_fee(body("withdrawal", 99.5, None, false), 1.0),
    )
    .await;
    assert_eq!(taken.status, StatusCode::CREATED, "{:?}", taken.json());
    assert_eq!(taken.json()["amount_cents"], -9_950);
    assert_eq!(taken.json()["received_cents"], 9_850);
    assert_eq!(taken.json()["balance_change_cents"], -9_950);

    let shown = call(
        &app,
        &owner.token,
        Method::GET,
        &pocket_path(&owner, id),
        None,
    )
    .await
    .json();
    assert_eq!(shown["balance_cents"], 0);
    assert_eq!(shown["deposited_cents"], 9_950);
    assert_eq!(shown["withdrawn_cents"], 9_950);
    assert_eq!(shown["fees_cents"], 150);
    assert_eq!(shown["fees"], 1.5);
}

#[tokio::test]
async fn a_fee_can_be_added_later_and_keeps_the_balance_rule() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "pkt-fee-edit").await;
    let id = pocket(&app, &owner, "USDT").await;
    let deposit = added(&app, &owner, id, body("deposit", 100.0, None, false)).await;
    assert_eq!(balance(&app, &owner, id).await, 10_000);

    let edited = edit(
        &app,
        &owner,
        id,
        deposit,
        with_fee(body("deposit", 100.0, None, false), 0.5),
    )
    .await;
    assert_eq!(edited.status, StatusCode::OK, "{:?}", edited.json());
    assert_eq!(balance(&app, &owner, id).await, 9_950);

    added(&app, &owner, id, body("withdrawal", 99.5, None, false)).await;
    let costlier = edit(
        &app,
        &owner,
        id,
        deposit,
        with_fee(body("deposit", 100.0, None, false), 0.51),
    )
    .await;
    assert_eq!(costlier.code(), "pocket.insufficient_funds");

    for fee in [-0.01, 100.0, 150.0] {
        let refused = add(
            &app,
            &owner,
            id,
            with_fee(body("deposit", 100.0, None, false), fee),
        )
        .await;
        assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY, "{fee}");
        assert_eq!(refused.code(), "pocket.movement_fee_invalid", "{fee}");
    }
    assert_eq!(balance(&app, &owner, id).await, 0);
}

#[tokio::test]
async fn a_bank_movement_may_match_what_was_sent_or_what_arrived() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "pkt-fee-bank").await;
    let id = pocket(&app, &owner, "VES").await;
    let sent = bank_movement(&app, &mut owner, -100_000).await;
    let received = bank_movement(&app, &mut owner, 90_000).await;
    let neither = bank_movement(&app, &mut owner, 95_000).await;

    // Without the fee the received amount does not match.
    let refused = add(
        &app,
        &owner,
        id,
        body("deposit", 1000.0, Some(received), false),
    )
    .await;
    assert_eq!(refused.code(), "pocket.bank_amount_mismatch");
    for bank in [sent, received] {
        added(
            &app,
            &owner,
            id,
            with_fee(body("deposit", 1000.0, Some(bank), false), 100.0),
        )
        .await;
    }
    let refused = add(
        &app,
        &owner,
        id,
        with_fee(body("deposit", 1000.0, Some(neither), false), 100.0),
    )
    .await;
    assert_eq!(refused.code(), "pocket.bank_amount_mismatch");

    // Changing only the fee checks the link again.
    let arrived = bank_movement(&app, &mut owner, 45_000).await;
    let movement = added(
        &app,
        &owner,
        id,
        with_fee(body("deposit", 500.0, Some(arrived), false), 50.0),
    )
    .await;
    let dropped = edit(
        &app,
        &owner,
        id,
        movement,
        body("deposit", 500.0, Some(arrived), false),
    )
    .await;
    assert_eq!(dropped.code(), "pocket.bank_amount_mismatch");
}

#[tokio::test]
async fn concurrent_withdrawals_cannot_overdraw() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "pkt-overdraw").await;
    let id = pocket(&app, &owner, "USD").await;
    added(&app, &owner, id, body("deposit", 100.0, None, false)).await;
    let (one, two) = tokio::join!(
        add(&app, &owner, id, body("withdrawal", 80.0, None, false)),
        add(&app, &owner, id, body("withdrawal", 80.0, None, false))
    );
    let mut statuses = [one.status, two.status];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::CREATED, StatusCode::UNPROCESSABLE_ENTITY]
    );
    assert_eq!(balance(&app, &owner, id).await, 2_000);
}

#[tokio::test]
async fn a_bank_movement_backs_an_invoice_or_a_pocket_never_both() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "pkt-exclusive").await;
    let id = pocket(&app, &owner, "VES").await;
    let note = invoice(&app, &owner, "F-1").await;
    let saved = bank_movement(&app, &mut owner, 100_000).await;
    let paid = bank_movement(&app, &mut owner, 100_000).await;

    // Pocket first: the invoice cannot take it, nor another pocket movement.
    let movement = add(
        &app,
        &owner,
        id,
        body("deposit", 1000.0, Some(saved), false),
    )
    .await;
    assert_eq!(
        movement.status,
        StatusCode::CREATED,
        "{:?}",
        movement.json()
    );
    assert_eq!(movement.json()["bank_movement"]["id"], saved);
    assert_eq!(movement.json()["bank_movement"]["account_alias"], "Main");
    assert_eq!(
        bank_state(&app, &owner, saved).await,
        ("MATCHED".into(), Value::Null, json!(id))
    );
    let refused = link_invoice(&app, &owner, note, saved).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.code(), "reconciliation.movement_already_linked");
    let again = add(&app, &owner, id, body("deposit", 1000.0, Some(saved), true)).await;
    assert_eq!(again.status, StatusCode::CONFLICT);

    // Invoice first: the pocket cannot take it, and nothing is written.
    assert_eq!(
        link_invoice(&app, &owner, note, paid).await.status,
        StatusCode::CREATED
    );
    let refused = add(&app, &owner, id, body("deposit", 1000.0, Some(paid), true)).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.code(), "reconciliation.movement_already_linked");
    assert_eq!(
        bank_state(&app, &owner, paid).await,
        ("MATCHED".into(), json!(note), Value::Null)
    );
    assert_eq!(balance(&app, &owner, id).await, 100_000);
}

#[tokio::test]
async fn an_invoice_and_a_pocket_racing_for_a_movement_leave_one_winner() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "pkt-race").await;
    let id = pocket(&app, &owner, "VES").await;
    for round in 0..8 {
        let note = invoice(&app, &owner, &format!("R-{round}")).await;
        let bank = bank_movement(&app, &mut owner, 100_000).await;
        let (one, two) = tokio::join!(
            link_invoice(&app, &owner, note, bank),
            add(&app, &owner, id, body("deposit", 1000.0, Some(bank), false))
        );
        let mut statuses = [one.status, two.status];
        statuses.sort();
        assert_eq!(
            statuses,
            [StatusCode::CREATED, StatusCode::CONFLICT],
            "round {round}: {:?} / {:?}",
            one.json(),
            two.json()
        );
        let (status, by_invoice, by_pocket) = bank_state(&app, &owner, bank).await;
        assert_eq!(status, "MATCHED");
        assert!(by_invoice.is_null() != by_pocket.is_null(), "round {round}");
    }
}

#[tokio::test]
async fn unlinking_relinking_and_deleting_free_the_bank_movement() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "pkt-unlink").await;
    let id = pocket(&app, &owner, "VES").await;
    let first = bank_movement(&app, &mut owner, -100_000).await;
    let second = bank_movement(&app, &mut owner, 100_000).await;
    let free = ("UNMATCHED".to_string(), Value::Null, Value::Null);

    // Either bank direction backs a deposit.
    let movement = added(
        &app,
        &owner,
        id,
        body("deposit", 1000.0, Some(first), false),
    )
    .await;
    let moved = edit(
        &app,
        &owner,
        id,
        movement,
        body("deposit", 1000.0, Some(second), false),
    )
    .await;
    assert_eq!(moved.status, StatusCode::OK, "{:?}", moved.json());
    assert_eq!(bank_state(&app, &owner, first).await, free);
    assert_eq!(bank_state(&app, &owner, second).await.0, "MATCHED");

    let cleared = edit(
        &app,
        &owner,
        id,
        movement,
        body("deposit", 1000.0, None, false),
    )
    .await;
    assert_eq!(cleared.json()["bank_movement"], Value::Null);
    assert_eq!(bank_state(&app, &owner, second).await, free);

    edit(
        &app,
        &owner,
        id,
        movement,
        body("deposit", 1000.0, Some(second), false),
    )
    .await;
    assert_eq!(bank_state(&app, &owner, second).await.0, "MATCHED");
    assert_eq!(
        remove(&app, &owner, id, movement).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(bank_state(&app, &owner, second).await, free);
}

#[tokio::test]
async fn swapping_bank_movements_at_once_does_not_deadlock() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "pkt-swap").await;
    let (left, right) = (
        pocket(&app, &owner, "VES").await,
        pocket(&app, &owner, "VES").await,
    );
    let one = bank_movement(&app, &mut owner, 100_000).await;
    let two = bank_movement(&app, &mut owner, 100_000).await;
    let a = added(
        &app,
        &owner,
        left,
        body("deposit", 1000.0, Some(one), false),
    )
    .await;
    let b = added(
        &app,
        &owner,
        right,
        body("deposit", 1000.0, Some(two), false),
    )
    .await;
    for _ in 0..8 {
        let (x, y) = tokio::join!(
            edit(
                &app,
                &owner,
                left,
                a,
                body("deposit", 1000.0, Some(two), false)
            ),
            edit(
                &app,
                &owner,
                right,
                b,
                body("deposit", 1000.0, Some(one), false)
            )
        );
        // Each wants what the other holds: both are refused, none times out.
        assert_eq!([x.status, y.status], [StatusCode::CONFLICT; 2]);
    }
}

#[tokio::test]
async fn a_different_amount_or_currency_needs_confirmation() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "pkt-confirm").await;
    let bolivars = pocket(&app, &owner, "VES").await;
    let dollars = pocket(&app, &owner, "USD").await;
    let bank = bank_movement(&app, &mut owner, 100_000).await;

    let short = add(
        &app,
        &owner,
        bolivars,
        body("deposit", 500.0, Some(bank), false),
    )
    .await;
    assert_eq!(short.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(short.code(), "pocket.bank_amount_mismatch");
    let foreign = add(
        &app,
        &owner,
        dollars,
        body("deposit", 25.0, Some(bank), false),
    )
    .await;
    assert_eq!(foreign.code(), "pocket.bank_currency_mismatch");
    assert_eq!(bank_state(&app, &owner, bank).await.0, "UNMATCHED");
    let movement = added(
        &app,
        &owner,
        dollars,
        body("deposit", 25.0, Some(bank), true),
    )
    .await;

    // The accepted difference is not asked again for a text edit, but it is
    // for another amount.
    let mut text = body("deposit", 25.0, Some(bank), false);
    text["description"] = json!("Renamed");
    let edited = edit(&app, &owner, dollars, movement, text).await;
    assert_eq!(edited.status, StatusCode::OK, "{:?}", edited.json());
    assert_eq!(edited.json()["description"], "Renamed");
    let amount = edit(
        &app,
        &owner,
        dollars,
        movement,
        body("deposit", 26.0, Some(bank), false),
    )
    .await;
    assert_eq!(amount.code(), "pocket.bank_currency_mismatch");
}

#[tokio::test]
async fn a_pocket_with_movements_keeps_its_currency_and_cannot_be_deleted() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "pkt-locked").await;
    let id = pocket(&app, &owner, "USD").await;
    let path = pocket_path(&owner, id);
    let rename = |currency: &str| json!({ "name": "House", "description": "Roof", "currency_code": currency });

    let changed = call(&app, &owner.token, Method::PUT, &path, Some(rename("EUR"))).await;
    assert_eq!(changed.json()["currency_code"], "EUR");
    let movement = added(&app, &owner, id, body("deposit", 10.0, None, false)).await;
    let locked = call(&app, &owner.token, Method::PUT, &path, Some(rename("USD"))).await;
    assert_eq!(locked.status, StatusCode::CONFLICT);
    assert_eq!(locked.code(), "pocket.currency_locked");
    let renamed = call(&app, &owner.token, Method::PUT, &path, Some(rename("eur"))).await;
    assert_eq!(renamed.status, StatusCode::OK);
    assert_eq!(renamed.json()["balance_cents"], 1_000);

    let used = call(&app, &owner.token, Method::DELETE, &path, None).await;
    assert_eq!(used.status, StatusCode::CONFLICT);
    assert_eq!(used.code(), "pocket.in_use");
    remove(&app, &owner, id, movement).await;
    let gone = call(&app, &owner.token, Method::DELETE, &path, None).await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    let missing = call(&app, &owner.token, Method::GET, &path, None).await;
    assert_eq!(missing.code(), "pocket.not_found");
}

#[tokio::test]
async fn readers_only_read_and_accounts_are_isolated() {
    let Some(app) = app().await else { return };
    let mut mine = owner(&app, "pkt-mine").await;
    let other = owner_under(&app, mine.admin_token.clone(), "pkt-other").await;
    let id = pocket(&app, &mine, "VES").await;
    let theirs = pocket(&app, &other, "VES").await;
    let movement = added(&app, &mine, id, body("deposit", 10.0, None, false)).await;
    let bank = bank_movement(&app, &mut mine, 1_000).await;

    let (_, reader) = app.user(&mine.admin_token, "pkt-reader").await;
    let grant = json!({ "username": app.username("pkt-reader") });
    let granted = call(&app, &mine.token, Method::POST, "/me/grants", Some(grant)).await;
    assert_eq!(granted.status, StatusCode::CREATED, "{:?}", granted.json());

    let path = pocket_path(&mine, id);
    let movements = format!("{path}/movements");
    let one = movement_path(&mine, id, movement);
    for read in [&path, &movements] {
        assert_eq!(
            call(&app, &reader, Method::GET, read, None).await.status,
            StatusCode::OK
        );
        assert!(
            !call(&app, &other.token, Method::GET, read, None)
                .await
                .status
                .is_success()
        );
    }
    let deposit = body("deposit", 1.0, None, false);
    for (method, path, body) in [
        (Method::POST, &movements, Some(deposit.clone())),
        (Method::PUT, &one, Some(deposit)),
        (Method::DELETE, &one, None),
        (Method::DELETE, &path, None),
    ] {
        for token in [&reader, &other.token] {
            let reply = call(&app, token, method.clone(), path, body.clone()).await;
            assert_eq!(reply.status, StatusCode::FORBIDDEN, "{method} {path}");
        }
    }

    // Ids of another account do not resolve inside one's own.
    let crossed = add(&app, &other, id, body("deposit", 1.0, None, false)).await;
    assert_eq!(crossed.code(), "pocket.not_found");
    let crossed = add(
        &app,
        &other,
        theirs,
        body("deposit", 10.0, Some(bank), true),
    )
    .await;
    assert_eq!(crossed.code(), "bank_movement.not_found");
    let crossed = remove(&app, &other, theirs, movement).await;
    assert_eq!(crossed.code(), "pocket.movement_not_found");
}

#[tokio::test]
async fn receipts_are_optional_private_to_the_movement_and_deleted_with_it() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "pkt-files").await;
    let id = pocket(&app, &owner, "USD").await;
    let movement = added(&app, &owner, id, body("deposit", 10.0, None, false)).await;
    let sibling = added(&app, &owner, id, body("deposit", 10.0, None, false)).await;
    let path = format!("{}/attachments", movement_path(&owner, id, movement));

    let empty = call(&app, &owner.token, Method::GET, &path, None).await;
    assert_eq!(empty.json(), json!([]));
    let none = app.upload(&path, &owner.token, &[]).await;
    assert_eq!(none.code(), "attachment.file_missing");
    let parts: &[(&str, &str, &[u8])] = &[("file", "slip.txt", b"hello"), ("file", "b.txt", b"b")];
    let uploaded = app.upload(&path, &owner.token, parts).await;
    assert_eq!(
        uploaded.status,
        StatusCode::CREATED,
        "{:?}",
        uploaded.json()
    );
    assert_eq!(uploaded.json()[0]["file_name"], "slip.txt");
    assert_eq!(uploaded.json()[0]["movement_id"], movement);
    assert_eq!(uploaded.json()[0]["size_bytes"], 5);
    let listed = call(&app, &owner.token, Method::GET, &path, None).await;
    assert_eq!(listed.json(), uploaded.json());
    assert_eq!(app.stored_files(), 2);
    let movements = format!("{}/movements", pocket_path(&owner, id));
    let rows = call(&app, &owner.token, Method::GET, &movements, None).await;
    assert_eq!(rows.json()[0]["attachment_count"], 0);
    assert_eq!(rows.json()[1]["attachment_count"], 2);

    // A reader downloads but does not change anything.
    let (_, reader) = app.user(&owner.admin_token, "pkt-files-reader").await;
    let grant = json!({ "username": app.username("pkt-files-reader") });
    call(&app, &owner.token, Method::POST, "/me/grants", Some(grant)).await;
    let first = format!("{path}/{}", uploaded.json()[0]["id"]);
    let download = call(&app, &reader, Method::GET, &first, None).await;
    assert_eq!(download.status, StatusCode::OK);
    assert_eq!(download.bytes, b"hello");
    assert_eq!(download.headers["x-content-type-options"], "nosniff");
    assert_eq!(
        download.headers["content-disposition"],
        "attachment; filename=\"slip.txt\""
    );
    assert_eq!(
        app.upload(&path, &reader, parts).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&app, &reader, Method::DELETE, &first, None)
            .await
            .status,
        StatusCode::FORBIDDEN
    );

    // The file is reached only through its own movement.
    let crossed = format!(
        "{}/attachments/{}",
        movement_path(&owner, id, sibling),
        uploaded.json()[0]["id"]
    );
    for method in [Method::GET, Method::DELETE] {
        let reply = call(&app, &owner.token, method, &crossed, None).await;
        assert_eq!(reply.code(), "attachment.not_found");
    }
    let unknown = format!("{}/attachments", movement_path(&owner, id, 999_999_999));
    let refused = app.upload(&unknown, &owner.token, parts).await;
    assert_eq!(refused.code(), "pocket.movement_not_found");

    let deleted = call(&app, &owner.token, Method::DELETE, &first, None).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert_eq!(app.stored_files(), 1);
    remove(&app, &owner, id, movement).await;
    assert_eq!(app.stored_files(), 0);
}

#[tokio::test]
async fn an_upload_with_a_refused_file_stores_none() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "pkt-rollback").await;
    let id = pocket(&app, &owner, "USD").await;
    let movement = added(&app, &owner, id, body("deposit", 10.0, None, false)).await;
    let path = format!("{}/attachments", movement_path(&owner, id, movement));
    let big = vec![b'x'; crate::support::MAX_UPLOAD_BYTES + 1];
    let refused = app
        .upload(
            &path,
            &owner.token,
            &[("file", "ok.txt", b"ok"), ("file", "big.bin", &big)],
        )
        .await;
    assert!(!refused.status.is_success());
    let listed = call(&app, &owner.token, Method::GET, &path, None).await;
    assert_eq!(listed.json(), json!([]));
    assert_eq!(app.stored_files(), 0);
}

/// Bank movements of the owner whose status disagrees with what references them, or that have two destinations.
async fn inconsistent_movements(app: &TestApp, owner_id: i64) -> Vec<(i64, String, i64, i64)> {
    sqlx::query_as(
        "SELECT * FROM (SELECT m.id, m.reconciliation_status AS status, \
           (SELECT count(*) FROM invoice_bank_links l WHERE l.bank_movement_id = m.id) AS invoices, \
           (SELECT count(*) FROM pocket_movements p WHERE p.bank_movement_id = m.id) AS pockets \
         FROM bank_movements m WHERE m.owner_id = $1) AS movements \
         WHERE invoices + pockets > 1 OR (status = 'MATCHED') <> (invoices + pockets > 0)",
    )
    .bind(owner_id)
    .fetch_all(&app.pool)
    .await
    .unwrap()
}

/// Deleting an invoice must release only the movements it still held: one that was unlinked and taken by a pocket or
/// by another invoice while the deletion waited keeps its new destination.
#[tokio::test]
async fn deleting_an_invoice_keeps_a_movement_that_was_relinked_meanwhile() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "relinked-meanwhile").await;
    let pocket_id = pocket(&app, &owner, "VES").await;
    let step = std::time::Duration::from_millis(300);
    for to_pocket in [true, false] {
        let deleted = invoice(&app, &owner, &format!("DEL-{to_pocket}")).await;
        let other = invoice(&app, &owner, &format!("OTHER-{to_pocket}")).await;
        let movement = bank_movement(&app, &mut owner, 100_000).await;
        let linked = link_invoice(&app, &owner, deleted, movement).await;
        assert!(linked.status.is_success(), "{}", linked.text());

        // Holding the bank row queues the unlink, the new link and the deletion in that order.
        let mut gate = app.pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM bank_movements WHERE id = $1 FOR UPDATE")
            .bind(movement)
            .execute(&mut *gate)
            .await
            .unwrap();
        let invoice_path = format!("/accounts/{}/invoices/{deleted}", owner.id);
        let link_path = format!("{invoice_path}/bank-links/{movement}");
        let (unlinked, relinked, removed, ()) = tokio::join!(
            call(&app, &owner.token, Method::DELETE, &link_path, None),
            async {
                tokio::time::sleep(step).await;
                if to_pocket {
                    let deposit = body("deposit", 1000.0, Some(movement), false);
                    add(&app, &owner, pocket_id, deposit).await
                } else {
                    link_invoice(&app, &owner, other, movement).await
                }
            },
            async {
                tokio::time::sleep(step * 2).await;
                call(&app, &owner.token, Method::DELETE, &invoice_path, None).await
            },
            async {
                tokio::time::sleep(step * 4).await;
                gate.commit().await.unwrap();
            }
        );
        for reply in [unlinked, relinked, removed] {
            assert!(
                reply.status.is_success(),
                "{} {}",
                reply.status,
                reply.text()
            );
        }
        assert_eq!(inconsistent_movements(&app, owner.id).await, vec![]);
    }
}
