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

/// An owner with a client, a VES bank account and one (empty) statement
/// import that the movements of the tests hang from.
async fn owner(app: &TestApp, name: &str) -> Owner {
    let (_, admin_token) = app.admin().await;
    owner_under(app, admin_token, name).await
}

async fn owner_under(app: &TestApp, admin_token: String, name: &str) -> Owner {
    let (id, token) = app.user(&admin_token, name).await;
    let client = app
        .send(
            Method::POST,
            &format!("/accounts/{id}/clients"),
            Some(&token),
            None,
            Some(json!({
                "name": "Acme", "document_type": "RIF", "document_number": "j-123",
                "email": "", "phone": "", "address": "", "city": ""
            })),
        )
        .await;
    assert_eq!(client.status, StatusCode::CREATED, "{:?}", client.json());
    let account = app
        .send(
            Method::POST,
            &format!("/accounts/{id}/bank-accounts"),
            Some(&token),
            None,
            Some(json!({ "bank_code": "0134", "alias": "Main", "account_mask": "0134****0001" })),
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

async fn grant_reader(app: &TestApp, owner: &Owner, name: &str) -> String {
    let (_, token) = app.user(&owner.admin_token, name).await;
    let reply = app
        .send(
            Method::POST,
            "/me/grants",
            Some(&owner.token),
            None,
            Some(json!({ "username": app.username(name) })),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    token
}

/// Stores a movement of `cents` (signed) for the owner and returns its id.
async fn movement(app: &TestApp, owner: &mut Owner, cents: i64) -> i64 {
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

/// One item of `price` units VES, no taxes: the total is exactly `price`.
fn invoice_body(owner: &Owner, number: &str, direction: &str, price: f64) -> Value {
    json!({
        "direction": direction, "invoice_number": number, "supplier_reference": number,
        "date": "2026-09-01",
        "client_id": owner.client_id, "notes": "",
        "currency_code": "VES", "currency_symbol": "Bs", "exchange_rate": 40.0,
        "rate_currency_code": "USD", "rate_currency_symbol": "$",
        "items": [ { "description": "Service", "quantity": 1.0, "unit_price": price } ],
        "taxes": []
    })
}

async fn invoice_with(app: &TestApp, owner: &Owner, body: Value) -> i64 {
    let reply = app
        .send(
            Method::POST,
            &format!("/accounts/{}/invoices", owner.id),
            Some(&owner.token),
            None,
            Some(body),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()["id"].as_i64().unwrap()
}

async fn invoice(app: &TestApp, owner: &Owner, number: &str, price: f64) -> i64 {
    invoice_with(app, owner, invoice_body(owner, number, "issued", price)).await
}

fn links_path(owner: &Owner, invoice_id: i64) -> String {
    format!("/accounts/{}/invoices/{invoice_id}/bank-links", owner.id)
}

async fn link(
    app: &TestApp,
    owner: &Owner,
    invoice_id: i64,
    movement_id: i64,
    confirm: bool,
    mark_paid: bool,
) -> Reply {
    app.send(
        Method::POST,
        &links_path(owner, invoice_id),
        Some(&owner.token),
        Some("en"),
        Some(json!({
            "movement_id": movement_id,
            "confirm_amount_mismatch": confirm,
            "mark_paid": mark_paid
        })),
    )
    .await
}

async fn unlink(app: &TestApp, owner: &Owner, invoice_id: i64, movement_id: i64) -> Reply {
    app.send(
        Method::DELETE,
        &format!("{}/{movement_id}", links_path(owner, invoice_id)),
        Some(&owner.token),
        None,
        None,
    )
    .await
}

async fn set_status(app: &TestApp, owner: &Owner, invoice_id: i64, status: &str) -> Reply {
    app.send(
        Method::PUT,
        &format!("/accounts/{}/invoices/{invoice_id}/status", owner.id),
        Some(&owner.token),
        Some("en"),
        Some(json!({ "status": status })),
    )
    .await
}

async fn status_of(app: &TestApp, owner: &Owner, invoice_id: i64) -> String {
    let reply = app
        .send(
            Method::GET,
            &format!("/accounts/{}/invoices/{invoice_id}", owner.id),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    reply.json()["status"].as_str().unwrap().to_string()
}

async fn movement_row(app: &TestApp, owner: &Owner, movement_id: i64) -> Value {
    let reply = app
        .send(
            Method::GET,
            &format!("/accounts/{}/bank-movements?limit=500", owner.id),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply
        .json()
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"].as_i64() == Some(movement_id))
        .cloned()
        .expect("movement listed")
}

async fn link_count(app: &TestApp, owner: &Owner) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM invoice_bank_links WHERE owner_id = $1")
        .bind(owner.id)
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_matching_movement_is_linked_and_reported_everywhere() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "link").await;
    let invoice = invoice(&app, &owner, "F-1", 1000.0).await;
    let movement = movement(&app, &mut owner, 100_000).await;

    let reply = link(&app, &owner, invoice, movement, false, false).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    let body = reply.json();
    assert_eq!(body["currency_code"], "VES");
    assert_eq!(body["applied_cents"], 100_000);
    assert_eq!(body["amount_due_cents"], 100_000);
    assert_eq!(body["remaining_cents"], 0);
    assert_eq!(body["links"].as_array().unwrap().len(), 1);
    assert_eq!(body["links"][0]["invoice_id"], invoice);
    assert_eq!(body["links"][0]["movement_id"], movement);
    assert_eq!(
        body["links"][0]["movement"]["reconciliation_status"],
        "MATCHED"
    );
    assert!(body["links"][0]["linked_at"].as_str().is_some());

    let listed = app
        .send(
            Method::GET,
            &links_path(&owner, invoice),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(listed.json(), body);

    let row = movement_row(&app, &owner, movement).await;
    assert_eq!(row["reconciliation_status"], "MATCHED");
    assert_eq!(row["linked_invoice_id"], invoice);
    let other = self::movement(&app, &mut owner, 5_000).await;
    assert_eq!(
        movement_row(&app, &owner, other).await["linked_invoice_id"],
        Value::Null
    );
    // Linking does not touch the invoice status unless asked to.
    assert_eq!(status_of(&app, &owner, invoice).await, "PENDIENTE");
}

#[tokio::test]
async fn the_rules_reject_wrong_direction_and_double_use() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "rules").await;
    let issued = invoice(&app, &owner, "F-1", 1000.0).await;
    let issued_two = invoice(&app, &owner, "F-2", 1000.0).await;
    let received = invoice_with(
        &app,
        &owner,
        invoice_body(&owner, "P-1", "received", 1000.0),
    )
    .await;
    let credit = movement(&app, &mut owner, 100_000).await;
    let debit = movement(&app, &mut owner, -100_000).await;

    // A debit never pays an issued invoice, nor a credit a received one.
    let wrong = link(&app, &owner, issued, debit, true, false).await;
    assert_eq!(wrong.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(wrong.code(), "reconciliation.direction_mismatch");
    let wrong = link(&app, &owner, received, credit, true, false).await;
    assert_eq!(wrong.code(), "reconciliation.direction_mismatch");
    let ok = link(&app, &owner, received, debit, false, false).await;
    assert_eq!(ok.status, StatusCode::CREATED, "{:?}", ok.json());

    // A movement is used once: by the same or by another invoice.
    assert_eq!(
        link(&app, &owner, issued, credit, false, false)
            .await
            .status,
        StatusCode::CREATED
    );
    for target in [issued, issued_two] {
        let again = link(&app, &owner, target, credit, true, false).await;
        assert_eq!(again.status, StatusCode::CONFLICT);
        assert_eq!(again.code(), "reconciliation.movement_already_linked");
    }
    assert_eq!(link_count(&app, &owner).await, 2);

    // An annulled invoice takes no links.
    assert_eq!(
        set_status(&app, &owner, issued_two, "ANULADA").await.status,
        StatusCode::OK
    );
    let spare = movement(&app, &mut owner, 100_000).await;
    let annulled = link(&app, &owner, issued_two, spare, true, false).await;
    assert_eq!(annulled.status, StatusCode::CONFLICT);
    assert_eq!(annulled.code(), "reconciliation.invoice_annulled");

    // Unknown ids.
    let missing = link(&app, &owner, issued, 999_999_999, true, false).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.code(), "bank_movement.not_found");
    let missing = link(&app, &owner, 999_999_999, spare, true, false).await;
    assert_eq!(missing.code(), "invoice.not_found");
    // Nothing was left behind by the refusals.
    assert_eq!(
        movement_row(&app, &owner, spare).await["reconciliation_status"],
        "UNMATCHED"
    );
}

#[tokio::test]
async fn the_amount_tolerance_is_the_larger_of_one_unit_and_half_a_percent() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "tolerance").await;
    // 0.5 % of 1000.00 is 5.00: 1005.00 and 995.00 pass, one cent more fails.
    let big = invoice(&app, &owner, "F-1", 1000.0).await;
    for (cents, accepted) in [(100_500, true), (100_501, false)] {
        let id = movement(&app, &mut owner, cents).await;
        let target = if accepted {
            big
        } else {
            invoice(&app, &owner, "F-2", 1000.0).await
        };
        let reply = link(&app, &owner, target, id, false, false).await;
        if accepted {
            assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
        } else {
            assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(reply.code(), "reconciliation.amount_mismatch");
            let message = reply.message();
            assert!(
                message.contains("1000.00") && message.contains("1005.01"),
                "{message}"
            );
            assert_eq!(
                movement_row(&app, &owner, id).await["reconciliation_status"],
                "UNMATCHED"
            );
            let confirmed = link(&app, &owner, target, id, true, false).await;
            assert_eq!(
                confirmed.status,
                StatusCode::CREATED,
                "{:?}",
                confirmed.json()
            );
        }
    }
    // A small invoice uses the one-unit floor: 10.00 accepts 10.99, not 11.01.
    let small = invoice(&app, &owner, "F-3", 10.0).await;
    let near = movement(&app, &mut owner, 1_100).await;
    assert_eq!(
        link(&app, &owner, small, near, false, false).await.status,
        StatusCode::CREATED
    );
    let small_two = invoice(&app, &owner, "F-4", 10.0).await;
    let far = movement(&app, &mut owner, 1_101).await;
    assert_eq!(
        link(&app, &owner, small_two, far, false, false)
            .await
            .code(),
        "reconciliation.amount_mismatch"
    );
}

#[tokio::test]
async fn an_invoice_in_another_currency_is_compared_through_its_exchange_rate() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "rate").await;
    // 100 USD at 0.025 USD per VES is 4000.00 VES.
    let mut body = invoice_body(&owner, "F-1", "issued", 100.0);
    body["currency_code"] = json!("USD");
    body["currency_symbol"] = json!("$");
    body["exchange_rate"] = json!(0.025);
    body["rate_currency_code"] = json!("VES");
    body["rate_currency_symbol"] = json!("Bs");
    let id = invoice_with(&app, &owner, body).await;
    let wrong = movement(&app, &mut owner, 100_000).await;
    let reply = link(&app, &owner, id, wrong, false, false).await;
    assert_eq!(reply.code(), "reconciliation.amount_mismatch");
    let right = movement(&app, &mut owner, 400_000).await;
    let reply = link(&app, &owner, id, right, false, false).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    assert_eq!(reply.json()["amount_due_cents"], 400_000);

    // A currency the invoice does not carry cannot be compared: it needs a
    // confirmation.
    let mut euro = invoice_body(&owner, "F-2", "issued", 100.0);
    euro["currency_code"] = json!("EUR");
    euro["currency_symbol"] = json!("E");
    euro["exchange_rate"] = json!(0.9);
    euro["rate_currency_code"] = json!("USD");
    let euro = invoice_with(&app, &owner, euro).await;
    let spare = movement(&app, &mut owner, 400_000).await;
    let reply = link(&app, &owner, euro, spare, false, false).await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.code(), "reconciliation.currency_mismatch");
    assert_eq!(
        link(&app, &owner, euro, spare, true, false).await.status,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn several_movements_can_pay_one_invoice_in_parts() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "parts").await;
    let invoice = invoice(&app, &owner, "F-1", 1000.0).await;
    let first = movement(&app, &mut owner, 60_000).await;
    let second = movement(&app, &mut owner, 40_000).await;

    // 600.00 of 1000.00 is outside the tolerance: it needs a confirmation.
    let refused = link(&app, &owner, invoice, first, false, false).await;
    assert_eq!(refused.code(), "reconciliation.amount_mismatch");
    let part = link(&app, &owner, invoice, first, true, false).await;
    assert_eq!(part.status, StatusCode::CREATED, "{:?}", part.json());
    assert_eq!(part.json()["applied_cents"], 60_000);
    assert_eq!(part.json()["remaining_cents"], 40_000);
    // The rest closes the invoice with no confirmation.
    let rest = link(&app, &owner, invoice, second, false, false).await;
    assert_eq!(rest.status, StatusCode::CREATED, "{:?}", rest.json());
    assert_eq!(rest.json()["applied_cents"], 100_000);
    assert_eq!(rest.json()["remaining_cents"], 0);
    assert_eq!(rest.json()["links"].as_array().unwrap().len(), 2);

    // Overpaying needs a confirmation too.
    let extra = movement(&app, &mut owner, 50_000).await;
    assert_eq!(
        link(&app, &owner, invoice, extra, false, false)
            .await
            .code(),
        "reconciliation.amount_mismatch"
    );
}

#[tokio::test]
async fn mark_paid_moves_only_a_pending_invoice_and_only_when_the_link_succeeds() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "paid").await;
    let invoice = invoice(&app, &owner, "F-1", 1000.0).await;
    let bad = movement(&app, &mut owner, 1_000).await;
    let refused = link(&app, &owner, invoice, bad, false, true).await;
    assert_eq!(refused.code(), "reconciliation.amount_mismatch");
    assert_eq!(status_of(&app, &owner, invoice).await, "PENDIENTE");

    let good = movement(&app, &mut owner, 100_000).await;
    let reply = link(&app, &owner, invoice, good, false, true).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    assert_eq!(status_of(&app, &owner, invoice).await, "PAGADA");

    // Unlinking does not revert the status.
    assert_eq!(
        unlink(&app, &owner, invoice, good).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(status_of(&app, &owner, invoice).await, "PAGADA");

    // Back to pending by hand: mark_paid moves it again; an already paid one
    // stays as it is.
    assert_eq!(
        set_status(&app, &owner, invoice, "PENDIENTE").await.status,
        StatusCode::OK
    );
    assert_eq!(
        link(&app, &owner, invoice, good, false, true).await.status,
        StatusCode::CREATED
    );
    assert_eq!(status_of(&app, &owner, invoice).await, "PAGADA");
}

#[tokio::test]
async fn unlinking_frees_the_movement_and_a_missing_link_is_not_found() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "unlink").await;
    let first = invoice(&app, &owner, "F-1", 1000.0).await;
    let second = invoice(&app, &owner, "F-2", 1000.0).await;
    let id = movement(&app, &mut owner, 100_000).await;
    link(&app, &owner, first, id, false, false).await;

    // Unlinking through another invoice finds nothing and changes nothing.
    let wrong = unlink(&app, &owner, second, id).await;
    assert_eq!(wrong.status, StatusCode::NOT_FOUND);
    assert_eq!(wrong.code(), "reconciliation.link_not_found");
    assert_eq!(
        movement_row(&app, &owner, id).await["reconciliation_status"],
        "MATCHED"
    );
    let unknown = unlink(&app, &owner, 999_999_999, id).await;
    assert_eq!(unknown.code(), "invoice.not_found");

    assert_eq!(
        unlink(&app, &owner, first, id).await.status,
        StatusCode::NO_CONTENT
    );
    let row = movement_row(&app, &owner, id).await;
    assert_eq!(row["reconciliation_status"], "UNMATCHED");
    assert_eq!(row["linked_invoice_id"], Value::Null);
    assert_eq!(
        unlink(&app, &owner, first, id).await.code(),
        "reconciliation.link_not_found"
    );
    // Free again: another invoice can take it.
    assert_eq!(
        link(&app, &owner, second, id, false, false).await.status,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn an_invoice_with_links_cannot_be_annulled_but_the_other_transitions_still_work() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "annul").await;
    let plain = invoice(&app, &owner, "F-1", 1000.0).await;
    // Without links every transition behaves as before.
    for status in ["PAGADA", "PENDIENTE", "ANULADA", "PENDIENTE", "PAGADA"] {
        let reply = set_status(&app, &owner, plain, status).await;
        assert_eq!(reply.status, StatusCode::OK, "{status}: {:?}", reply.json());
        assert_eq!(reply.json()["status"], status);
    }

    let linked = invoice(&app, &owner, "F-2", 1000.0).await;
    let id = movement(&app, &mut owner, 100_000).await;
    link(&app, &owner, linked, id, false, false).await;
    for status in ["PAGADA", "PENDIENTE"] {
        assert_eq!(
            set_status(&app, &owner, linked, status).await.status,
            StatusCode::OK
        );
    }
    let refused = set_status(&app, &owner, linked, "ANULADA").await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.code(), "reconciliation.invoice_has_links");
    assert_eq!(status_of(&app, &owner, linked).await, "PENDIENTE");

    unlink(&app, &owner, linked, id).await;
    assert_eq!(
        set_status(&app, &owner, linked, "ANULADA").await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn deleting_an_invoice_frees_its_movements() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "delete").await;
    let invoice = invoice(&app, &owner, "F-1", 1000.0).await;
    let id = movement(&app, &mut owner, 100_000).await;
    link(&app, &owner, invoice, id, false, false).await;

    let deleted = app
        .send(
            Method::DELETE,
            &format!("/accounts/{}/invoices/{invoice}", owner.id),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(
        deleted.status,
        StatusCode::NO_CONTENT,
        "{:?}",
        deleted.json()
    );
    assert_eq!(link_count(&app, &owner).await, 0);
    let row = movement_row(&app, &owner, id).await;
    assert_eq!(row["reconciliation_status"], "UNMATCHED");
    assert_eq!(row["linked_invoice_id"], Value::Null);
}

#[tokio::test]
async fn concurrent_links_of_one_movement_leave_exactly_one_winner() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "race").await;
    for round in 0..5 {
        let first = invoice(&app, &owner, &format!("A-{round}"), 1000.0).await;
        let second = invoice(&app, &owner, &format!("B-{round}"), 1000.0).await;
        let id = movement(&app, &mut owner, 100_000).await;
        let (one, two) = tokio::join!(
            link(&app, &owner, first, id, false, false),
            link(&app, &owner, second, id, false, false)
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
        let loser = if one.status == StatusCode::CONFLICT {
            &one
        } else {
            &two
        };
        assert_eq!(loser.code(), "reconciliation.movement_already_linked");
        let links: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM invoice_bank_links WHERE bank_movement_id = $1",
        )
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
        assert_eq!(links, 1, "round {round}");
    }
    // The same movement linked twice to one invoice at once: one winner too.
    let target = invoice(&app, &owner, "C-1", 1000.0).await;
    let id = movement(&app, &mut owner, 100_000).await;
    let (one, two) = tokio::join!(
        link(&app, &owner, target, id, true, false),
        link(&app, &owner, target, id, true, false)
    );
    let mut statuses = [one.status, two.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::CONFLICT]);
}

#[tokio::test]
async fn annulling_and_linking_at_once_never_leave_a_linked_annulled_invoice() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "annulrace").await;
    for round in 0..5 {
        let target = invoice(&app, &owner, &format!("R-{round}"), 1000.0).await;
        let id = movement(&app, &mut owner, 100_000).await;
        let (linked, annulled) = tokio::join!(
            link(&app, &owner, target, id, false, false),
            set_status(&app, &owner, target, "ANULADA")
        );
        let status = status_of(&app, &owner, target).await;
        let links: i64 =
            sqlx::query_scalar("SELECT count(*) FROM invoice_bank_links WHERE invoice_id = $1")
                .bind(target)
                .fetch_one(&app.pool)
                .await
                .unwrap();
        assert!(
            !(status == "ANULADA" && links > 0),
            "round {round}: {status} with {links} links ({:?} / {:?})",
            linked.status,
            annulled.status
        );
    }
}

#[tokio::test]
async fn reconciliation_follows_the_account_grants() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "access").await;
    let reader = grant_reader(&app, &owner, "areader").await;
    let invoice = invoice(&app, &owner, "F-1", 1000.0).await;
    let id = movement(&app, &mut owner, 100_000).await;
    link(&app, &owner, invoice, id, false, false).await;

    // A reader sees the links but cannot change them.
    let path = links_path(&owner, invoice);
    let read = app
        .send(Method::GET, &path, Some(&reader), None, None)
        .await;
    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(read.json()["links"].as_array().unwrap().len(), 1);
    let write = app
        .send(
            Method::POST,
            &path,
            Some(&reader),
            None,
            Some(json!({ "movement_id": id })),
        )
        .await;
    assert_eq!(write.status, StatusCode::FORBIDDEN);
    assert_eq!(write.code(), "access.read_only");
    let remove = app
        .send(
            Method::DELETE,
            &format!("{path}/{id}"),
            Some(&reader),
            None,
            None,
        )
        .await;
    assert_eq!(remove.code(), "access.read_only");

    // Someone without a grant sees nothing.
    let (_, stranger) = app.user(&owner.admin_token, "astranger").await;
    let denied = app
        .send(Method::GET, &path, Some(&stranger), None, None)
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    assert_eq!(denied.code(), "access.denied");
    assert_eq!(link_count(&app, &owner).await, 1);

    // A movement of another owner is not found, never linked.
    let mut other = owner_under(&app, owner.admin_token.clone(), "aother").await;
    let foreign = movement(&app, &mut other, 100_000).await;
    let spare = self::invoice(&app, &owner, "F-2", 1000.0).await;
    let reply = link(&app, &owner, spare, foreign, true, false).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(reply.code(), "bank_movement.not_found");
    assert_eq!(link_count(&app, &other).await, 0);
}

#[tokio::test]
async fn the_movement_is_compared_with_the_amount_due_after_withholdings() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "due").await;
    // 1000.00 gross with a 10 % withholding on the subtotal: 900.00 reaches the bank.
    let mut body = invoice_body(&owner, "F-1", "issued", 1000.0);
    body["withholdings"] =
        json!([{ "withholding_id": null, "name": "Ret. ISLR", "rate": 10.0, "base": "subtotal" }]);
    let withheld = invoice_with(&app, &owner, body.clone()).await;

    let gross = movement(&app, &mut owner, 100_000).await;
    let refused = link(&app, &owner, withheld, gross, false, false).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.code(), "reconciliation.amount_mismatch");
    let message = refused.message();
    assert!(
        message.contains("900.00") && message.contains("1000.00"),
        "{message}"
    );

    let due = movement(&app, &mut owner, 90_000).await;
    let reply = link(&app, &owner, withheld, due, false, false).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    assert_eq!(reply.json()["amount_due_cents"], 90_000);
    assert_eq!(reply.json()["applied_cents"], 90_000);
    assert_eq!(reply.json()["remaining_cents"], 0);

    // Confirming still accepts the gross amount.
    let other = invoice_with(&app, &owner, {
        let mut again = body;
        again["invoice_number"] = json!("F-2");
        again
    })
    .await;
    let confirmed = link(&app, &owner, other, gross, true, false).await;
    assert_eq!(
        confirmed.status,
        StatusCode::CREATED,
        "{:?}",
        confirmed.json()
    );
    assert_eq!(confirmed.json()["remaining_cents"], -10_000);
}

async fn version_of(app: &TestApp, invoice_id: i64) -> i64 {
    sqlx::query_scalar::<_, i16>("SELECT amounts_version FROM invoices WHERE id = $1")
        .bind(invoice_id)
        .fetch_one(&app.pool)
        .await
        .unwrap()
        .into()
}

/// 2.90 with 5 % tax: the amount due is 3.04 with version 1 and 3.05 with
/// version 2, and a movement of 2.04 is exactly 1.00 (the floor of the
/// tolerance) from the first and 1.01 from the second.
#[tokio::test]
async fn the_amount_check_follows_the_rounding_version_of_the_invoice() {
    let Some(app) = app().await else { return };
    let mut owner = owner(&app, "versions").await;
    let mut body = invoice_body(&owner, "V-1", "issued", 2.90);
    body["taxes"] = json!([{ "tax_id": null, "name": "IVA", "rate": 5.0 }]);
    let old = invoice_with(&app, &owner, body.clone()).await;
    sqlx::query("UPDATE invoices SET amounts_version = 1 WHERE id = $1")
        .bind(old)
        .execute(&app.pool)
        .await
        .unwrap();
    body["invoice_number"] = json!("V-2");
    let new = invoice_with(&app, &owner, body.clone()).await;
    assert_eq!(version_of(&app, new).await, 2);

    // Version 1 does not change: the movement is within the tolerance, and
    // linking it leaves the version alone.
    let movement_id = movement(&app, &mut owner, 204).await;
    let linked = link(&app, &owner, old, movement_id, false, true).await;
    assert_eq!(linked.status, StatusCode::CREATED, "{:?}", linked.json());
    assert_eq!(version_of(&app, old).await, 1);

    // The same movement against a version 2 invoice is 1.01 away.
    let other = movement(&app, &mut owner, 204).await;
    let refused = link(&app, &owner, new, other, false, false).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.code(), "reconciliation.amount_mismatch");
    assert!(refused.message().contains("3.05"), "{}", refused.message());
    assert_eq!(version_of(&app, new).await, 2);

    // Editing the version 1 invoice moves it to version 2: from then on it is
    // compared with 3.05 (the link it already has is not checked again).
    assert_eq!(
        unlink(&app, &owner, old, movement_id).await.status,
        StatusCode::NO_CONTENT
    );
    body["invoice_number"] = json!("V-1");
    let edited = app
        .send(
            Method::PUT,
            &format!("/accounts/{}/invoices/{old}", owner.id),
            Some(&owner.token),
            None,
            Some(body),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{:?}", edited.json());
    assert_eq!(edited.json()["amount_due"], 3.05);
    assert_eq!(version_of(&app, old).await, 2);
    let again = link(&app, &owner, old, movement_id, false, false).await;
    assert_eq!(again.code(), "reconciliation.amount_mismatch");
}
