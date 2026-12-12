//! The rounding version of an invoice (`invoices.amounts_version`): which
//! rule computes every amount it shows. A new or edited invoice is version 2
//! (an exact half cent rounds up); an invoice that exists as the previous
//! release left it is version 1 and keeps showing what it always showed.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use facturas_backend::application::ports::InvoiceRepository;
use facturas_backend::domain::money::AmountsVersion;
use facturas_backend::infrastructure::postgres::MIGRATOR;
use facturas_backend::infrastructure::postgres::invoices::PgInvoiceRepository;

use crate::support::{ScratchDatabase, TestApp, app};
use crate::{client_body, owner_with_client};

struct Owner {
    id: i64,
    token: String,
    client_id: i64,
}

async fn owner(app: &TestApp) -> Owner {
    let (_, admin_token) = app.admin().await;
    let (id, token, client_id) = owner_with_client(app, &admin_token, "owner").await;
    Owner {
        id,
        token,
        client_id,
    }
}

/// One item of 2.90 and 5 % of tax: the tax is the exact half cent 0.145,
/// 0.15 with version 2 and 0.14 with version 1.
fn half_cent(client_id: i64) -> Value {
    json!({
        "invoice_number": "1", "date": "2026-11-20", "client_id": client_id, "notes": "",
        "currency_code": "USD", "currency_symbol": "$", "exchange_rate": 1.0,
        "rate_currency_code": "USD", "rate_currency_symbol": "$",
        "items": [ { "description": "Service", "quantity": 1.0, "unit_price": 2.90 } ],
        "taxes": [ { "tax_id": null, "name": "IVA", "rate": 5.0 } ]
    })
}

fn path(owner: &Owner) -> String {
    format!("/accounts/{}/invoices", owner.id)
}

async fn create(app: &TestApp, owner: &Owner, body: Value) -> Value {
    let reply = app
        .send(
            Method::POST,
            &path(owner),
            Some(&owner.token),
            None,
            Some(body),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()
}

async fn update(app: &TestApp, owner: &Owner, id: i64, body: Value) -> Value {
    let reply = app
        .send(
            Method::PUT,
            &format!("{}/{id}", path(owner)),
            Some(&owner.token),
            None,
            Some(body),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

async fn read(app: &TestApp, owner: &Owner, id: i64) -> Value {
    let reply = app
        .send(
            Method::GET,
            &format!("{}/{id}", path(owner)),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

/// The invoice as the previous release left it: its inputs, version 1.
async fn make_version_1(app: &TestApp, id: i64) {
    sqlx::query("UPDATE invoices SET amounts_version = 1 WHERE id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .unwrap();
}

async fn stored_version(app: &TestApp, id: i64) -> i16 {
    sqlx::query_scalar("SELECT amounts_version FROM invoices WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

fn assert_figures(invoice: &Value, version: i64, tax: f64, total: f64) {
    assert_eq!(invoice["amounts_version"], version, "{invoice}");
    assert_eq!(invoice["items"][0]["subtotal"], 2.9, "{invoice}");
    assert_eq!(invoice["taxes"][0]["amount"], tax, "{invoice}");
    assert_eq!(invoice["subtotal"], 2.9, "{invoice}");
    assert_eq!(invoice["taxes_total"], tax, "{invoice}");
    assert_eq!(invoice["total"], total, "{invoice}");
    assert_eq!(invoice["amount_due"], total, "{invoice}");
    assert_eq!(invoice["total_in_rate_currency"], total, "{invoice}");
    assert_eq!(invoice["amount_due_in_rate_currency"], total, "{invoice}");
}

#[tokio::test]
async fn a_new_invoice_is_version_2_and_rounds_the_half_cent_up() {
    let Some(app) = app().await else { return };
    let owner = owner(&app).await;
    let created = create(&app, &owner, half_cent(owner.client_id)).await;
    assert_figures(&created, 2, 0.15, 3.05);
    let id = created["id"].as_i64().unwrap();
    assert_eq!(stored_version(&app, id).await, 2);
    assert_figures(&read(&app, &owner, id).await, 2, 0.15, 3.05);
    let list = app
        .send(Method::GET, &path(&owner), Some(&owner.token), None, None)
        .await
        .json();
    assert_figures(&list[0], 2, 0.15, 3.05);
}

#[tokio::test]
async fn an_invoice_left_at_version_1_keeps_the_figures_it_always_showed() {
    let Some(app) = app().await else { return };
    let owner = owner(&app).await;
    let id = create(&app, &owner, half_cent(owner.client_id)).await["id"]
        .as_i64()
        .unwrap();
    make_version_1(&app, id).await;
    assert_figures(&read(&app, &owner, id).await, 1, 0.14, 3.04);
    let list = app
        .send(Method::GET, &path(&owner), Some(&owner.token), None, None)
        .await
        .json();
    assert_figures(&list[0], 1, 0.14, 3.04);

    // The PDF totals follow the stored version too.
    let pdf = |id: i64| {
        let (app, owner) = (&app, &owner);
        async move {
            let reply = app
                .send(
                    Method::GET,
                    &format!("{}/{id}/pdf", path(owner)),
                    Some(&owner.token),
                    None,
                    None,
                )
                .await;
            assert_eq!(reply.status, StatusCode::OK);
            reply
                .bytes
                .iter()
                .map(|byte| char::from(*byte))
                .collect::<String>()
        }
    };
    let old = pdf(id).await;
    assert!(old.contains("3,04") && !old.contains("3,05"), "{old}");
    let other = create(&app, &owner, half_cent(owner.client_id)).await["id"]
        .as_i64()
        .unwrap();
    let new = pdf(other).await;
    assert!(new.contains("3,05") && !new.contains("3,04"), "{new}");
}

#[tokio::test]
async fn editing_an_invoice_moves_it_to_version_2() {
    let Some(app) = app().await else { return };
    let owner = owner(&app).await;
    let id = create(&app, &owner, half_cent(owner.client_id)).await["id"]
        .as_i64()
        .unwrap();
    make_version_1(&app, id).await;
    // The same document sent back: its amounts move by the half cent.
    let edited = update(&app, &owner, id, half_cent(owner.client_id)).await;
    assert_figures(&edited, 2, 0.15, 3.05);
    assert_eq!(stored_version(&app, id).await, 2);
    assert_figures(&read(&app, &owner, id).await, 2, 0.15, 3.05);
}

#[tokio::test]
async fn a_status_change_an_attachment_and_an_email_leave_the_version_alone() {
    let Some(app) = app().await else { return };
    let owner = owner(&app).await;
    let mut client = client_body("Acme", "j-123");
    client["billing_email"] = json!("billing@acme.test");
    let reply = app
        .send(
            Method::PUT,
            &format!("/accounts/{}/clients/{}", owner.id, owner.client_id),
            Some(&owner.token),
            None,
            Some(client),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let id = create(&app, &owner, half_cent(owner.client_id)).await["id"]
        .as_i64()
        .unwrap();
    make_version_1(&app, id).await;
    let base = format!("{}/{id}", path(&owner));

    let uploaded = app
        .upload(
            &format!("{base}/attachments"),
            &owner.token,
            &[("file", "a.txt", b"hello")],
        )
        .await;
    assert_eq!(
        uploaded.status,
        StatusCode::CREATED,
        "{:?}",
        uploaded.json()
    );
    assert_figures(&read(&app, &owner, id).await, 1, 0.14, 3.04);

    let sent = app
        .send(
            Method::POST,
            &format!("{base}/email"),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    assert_eq!(stored_version(&app, id).await, 1);
    assert_figures(&read(&app, &owner, id).await, 1, 0.14, 3.04);

    for status in ["PAGADA", "ANULADA", "PENDIENTE"] {
        let reply = app
            .send(
                Method::PUT,
                &format!("{base}/status"),
                Some(&owner.token),
                None,
                Some(json!({ "status": status })),
            )
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        assert_eq!(stored_version(&app, id).await, 1, "{status}");
    }
    assert_figures(&read(&app, &owner, id).await, 1, 0.14, 3.04);
}

#[tokio::test]
async fn a_version_sent_by_the_client_is_ignored() {
    let Some(app) = app().await else { return };
    let owner = owner(&app).await;
    for sent in [json!(1), json!(2), json!(99), json!("1"), json!(null)] {
        let mut body = half_cent(owner.client_id);
        body["amounts_version"] = sent.clone();
        let created = create(&app, &owner, body).await;
        assert_figures(&created, 2, 0.15, 3.05);
        let id = created["id"].as_i64().unwrap();
        make_version_1(&app, id).await;
        let mut body = half_cent(owner.client_id);
        body["amounts_version"] = sent;
        assert_figures(&update(&app, &owner, id, body).await, 2, 0.15, 3.05);
        assert_eq!(stored_version(&app, id).await, 2);
    }
}

#[tokio::test]
async fn a_row_the_previous_release_inserts_gets_the_default_version_1() {
    let Some(app) = app().await else { return };
    let owner = owner(&app).await;
    let id = create(&app, &owner, half_cent(owner.client_id)).await["id"]
        .as_i64()
        .unwrap();
    // The previous release does not name the column: an INSERT without it.
    let old: i64 = sqlx::query_scalar(
        "INSERT INTO invoices (owner_id, invoice_number, date, client_id, currency_code, currency_symbol, \
         exchange_rate, rate_currency_code, rate_currency_symbol) \
         SELECT owner_id, 'OLD', date, client_id, currency_code, currency_symbol, exchange_rate, \
         rate_currency_code, rate_currency_symbol FROM invoices WHERE id = $1 RETURNING id",
    )
    .bind(id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO invoice_items (owner_id, invoice_id, description, quantity, unit_price) \
         VALUES ($1, $2, 'Service', 1, 2.90)",
    )
    .bind(owner.id)
    .bind(old)
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO invoice_taxes (owner_id, invoice_id, key, name, rate) VALUES ($1, $2, 't1', 'IVA', 5)",
    )
    .bind(owner.id)
    .bind(old)
    .execute(&app.pool)
    .await
    .unwrap();
    assert_eq!(stored_version(&app, old).await, 1);
    assert_figures(&read(&app, &owner, old).await, 1, 0.14, 3.04);
    // The previous release's UPDATE does not name it either: it stays what it was.
    sqlx::query("UPDATE invoices SET notes = 'edited by the old release' WHERE id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .unwrap();
    assert_eq!(stored_version(&app, id).await, 2);
    // Only 1 and 2 are accepted.
    for bad in [0i16, 3, -1] {
        let refused = sqlx::query("UPDATE invoices SET amounts_version = $2 WHERE id = $1")
            .bind(id)
            .bind(bad)
            .execute(&app.pool)
            .await;
        assert!(refused.is_err(), "{bad}");
    }
}

#[tokio::test]
async fn the_migration_applies_over_existing_invoices_without_rewriting_the_table() {
    let Some((scratch, pool)) = ScratchDatabase::create().await else {
        return;
    };
    // Everything before 0050, with an invoice the previous release wrote.
    MIGRATOR
        .run_to(49, &pool)
        .await
        .expect("migrations up to 0049");
    let owner: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, display_name, password_hash, role) \
         VALUES ('legacy', 'legacy', 'x', 'user') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let client: i64 = sqlx::query_scalar(
        "INSERT INTO clients (owner_id, name, document_type, document_number) \
         VALUES ($1, 'Acme', 'RIF', 'J-1') RETURNING id",
    )
    .bind(owner)
    .fetch_one(&pool)
    .await
    .unwrap();
    let invoice: i64 = sqlx::query_scalar(
        "INSERT INTO invoices (owner_id, invoice_number, date, client_id, currency_code, currency_symbol, \
         exchange_rate, rate_currency_code, rate_currency_symbol) \
         VALUES ($1, '1', '2026-11-20', $2, 'USD', '$', 1, 'USD', '$') RETURNING id",
    )
    .bind(owner)
    .bind(client)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO invoice_items (owner_id, invoice_id, description, quantity, unit_price) \
         VALUES ($1, $2, 'Service', 1, 2.90)",
    )
    .bind(owner)
    .bind(invoice)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO invoice_taxes (owner_id, invoice_id, key, name, rate) VALUES ($1, $2, 't1', 'IVA', 5)",
    )
    .bind(owner)
    .bind(invoice)
    .execute(&pool)
    .await
    .unwrap();
    let file_before: i64 = sqlx::query_scalar(
        "SELECT relfilenode::bigint FROM pg_class WHERE oid = 'invoices'::regclass",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    MIGRATOR.run(&pool).await.expect("migration 0050");

    // A constant default is added from the catalog: the table is not rewritten.
    let file_after: i64 = sqlx::query_scalar(
        "SELECT relfilenode::bigint FROM pg_class WHERE oid = 'invoices'::regclass",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(file_before, file_after, "the migration rewrote the table");
    // The check was added without scanning, so it is not yet validated.
    let validated: bool = sqlx::query_scalar(
        "SELECT convalidated FROM pg_constraint WHERE conname = 'invoices_amounts_version_check'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!validated);
    let stored: i16 = sqlx::query_scalar("SELECT amounts_version FROM invoices WHERE id = $1")
        .bind(invoice)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, 1);

    // It reads as version 1 and shows the old rounding.
    let view = PgInvoiceRepository::new(pool.clone())
        .find(owner, invoice)
        .await
        .unwrap()
        .expect("the invoice");
    assert_eq!(view.invoice.amounts_version, AmountsVersion::V1);
    assert_eq!(view.invoice.totals().taxes_total, 0.14);
    assert_eq!(view.invoice.totals().total, 3.04);
    scratch.drop(pool).await;
}

#[tokio::test]
async fn a_version_1_invoice_with_a_stored_tax_unit_subtrahend_keeps_it_on_read() {
    let Some(app) = app().await else { return };
    let owner = owner(&app).await;
    let catalog = app
        .send(
            Method::POST,
            &format!("/accounts/{}/withholdings", owner.id),
            Some(&owner.token),
            None,
            Some(json!({
                "name": "Ret. ISLR", "rate": 3.0,
                "subtrahend_kind": "tax_unit_factor", "subtrahend_factor": 83.3334
            })),
        )
        .await;
    assert_eq!(catalog.status, StatusCode::CREATED, "{:?}", catalog.json());
    let body = json!({
        "invoice_number": "1", "date": "2026-11-29", "client_id": owner.client_id, "notes": "",
        "currency_code": "VES", "currency_symbol": "Bs", "exchange_rate": 1.0,
        "rate_currency_code": "USD", "rate_currency_symbol": "$",
        "amounts_in": "base",
        "items": [
            { "description": "Big", "quantity": 1.0, "unit_price": 0.0, "base_unit_price": 10000.0 },
            { "description": "Half", "quantity": 1.0, "unit_price": 0.0, "base_unit_price": 1.005 }
        ],
        "taxes": [],
        "withholdings": [{
            "withholding_id": catalog.json()["id"], "name": "Ret. ISLR", "rate": 3.0,
            "base": "subtotal", "subtrahend_kind": "tax_unit_factor", "subtrahend_factor": 83.3334
        }]
    });
    let created = create(&app, &owner, body).await;
    let id = created["id"].as_i64().unwrap();
    // Saved now (version 2): the base price of a half cent converts up.
    assert_eq!(created["items"][1]["unit_price"], 1.01);
    assert_eq!(created["withholdings"][0]["subtrahend"], 107.5);

    // The invoice as the previous release left it, with the values that
    // release stored (neither version would produce these two by recomputing).
    make_version_1(&app, id).await;
    sqlx::query(
        "UPDATE invoice_items SET unit_price = 1.0 WHERE invoice_id = $1 AND description = 'Half'",
    )
    .bind(id)
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE invoice_withholdings SET subtrahend = 107.49 WHERE invoice_id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .unwrap();
    let read = read(&app, &owner, id).await;
    assert_eq!(read["amounts_version"], 1);
    assert_eq!(read["items"][1]["unit_price"], 1.0);
    assert_eq!(read["items"][1]["base_unit_price"], 1.005);
    assert_eq!(read["withholdings"][0]["subtrahend"], 107.49);
    assert_eq!(read["withholdings"][0]["subtrahend_converted"], 107.49);
    assert_eq!(read["withholdings"][0]["tax_unit_value"], 43.0);
    assert_eq!(read["subtotal"], 10001.0);
    // 3 % of 10001.00 is 300.03; less the stored 107.49.
    assert_eq!(read["withholdings"][0]["amount"], 192.54);
}

#[tokio::test]
async fn the_email_total_follows_the_rounding_version_of_the_invoice() {
    let Some(app) = app().await else { return };
    let owner = owner(&app).await;
    let mut client = client_body("Acme", "j-123");
    client["billing_email"] = json!("billing@acme.test");
    let reply = app
        .send(
            Method::PUT,
            &format!("/accounts/{}/clients/{}", owner.id, owner.client_id),
            Some(&owner.token),
            None,
            Some(client),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let template = app
        .send(
            Method::POST,
            &format!("/accounts/{}/mail-templates", owner.id),
            Some(&owner.token),
            None,
            Some(json!({ "name": "Total", "subject": "Total {{invoice_total}}", "body": "Total {{invoice_total}}" })),
        )
        .await;
    assert_eq!(
        template.status,
        StatusCode::CREATED,
        "{:?}",
        template.json()
    );
    for (version, total) in [(1, "$3,04"), (2, "$3,05")] {
        let id = create(&app, &owner, half_cent(owner.client_id)).await["id"]
            .as_i64()
            .unwrap();
        if version == 1 {
            make_version_1(&app, id).await;
        }
        let sent = app
            .send(
                Method::POST,
                &format!("{}/{id}/email", path(&owner)),
                Some(&owner.token),
                None,
                Some(json!({ "mail_template_id": template.json()["id"] })),
            )
            .await;
        assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
        let mail = app.mailer.last();
        assert_eq!(mail.body, format!("Total {total}"), "version {version}");
        assert_eq!(mail.subject, format!("Total {total}"), "version {version}");
    }
}
