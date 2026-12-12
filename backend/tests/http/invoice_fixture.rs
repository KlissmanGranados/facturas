//! A fixed set of notes for the invoice list tests: both directions, lines,
//! taxes, withholdings, three currencies, both rounding versions and all
//! three statuses. Built in a scratch database in a fixed order, so every id
//! and number is the same on every run.

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use facturas_backend::infrastructure::microsoft::UnavailableMicrosoft;

use crate::support::{AppOptions, ScratchDatabase, TestApp, app_on_pool};
use crate::{client_body, owner_with_client};

pub struct Seeded {
    pub app: TestApp,
    scratch: ScratchDatabase,
    pub owner_id: i64,
    pub token: String,
    /// The token of the administrator who created the owner.
    pub admin_token: String,
    pub acme: i64,
    pub beta: i64,
    pub supplier: i64,
    /// The issued notes, in creation order.
    pub issued: Vec<i64>,
    /// The received notes, in creation order.
    pub received: Vec<i64>,
}

impl Seeded {
    pub fn path(&self, tail: &str) -> String {
        format!("/accounts/{}/invoices{tail}", self.owner_id)
    }

    pub async fn get(&self, tail: &str) -> crate::support::Reply {
        self.app
            .send(Method::GET, &self.path(tail), Some(&self.token), None, None)
            .await
    }

    pub async fn get_ok(&self, tail: &str) -> Value {
        let reply = self.get(tail).await;
        assert_eq!(reply.status, StatusCode::OK, "{tail}: {:?}", reply.json());
        reply.json()
    }

    pub async fn post(&self, body: Value) -> Value {
        let reply = self
            .app
            .send(
                Method::POST,
                &self.path(""),
                Some(&self.token),
                None,
                Some(body),
            )
            .await;
        assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
        reply.json()
    }

    pub async fn set_status(&self, id: i64, status: &str) {
        let reply = self
            .app
            .send(
                Method::PUT,
                &self.path(&format!("/{id}/status")),
                Some(&self.token),
                None,
                Some(json!({ "status": status })),
            )
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    }

    pub async fn version_1(&self, ids: &[i64]) {
        sqlx::query("UPDATE invoices SET amounts_version = 1 WHERE id = ANY($1)")
            .bind(ids)
            .execute(&self.app.pool)
            .await
            .unwrap();
    }

    pub async fn finish(self) {
        let pool = self.app.pool.clone();
        self.app.cleanup().await;
        self.scratch.drop(pool).await;
    }
}

/// A note body; `rate_code` is the currency the rate converts to.
#[allow(clippy::too_many_arguments)]
pub fn note(
    date: &str,
    client_id: i64,
    code: &str,
    symbol: &str,
    rate: f64,
    rate_code: &str,
    items: Value,
    taxes: Value,
    withholdings: Value,
) -> Value {
    json!({
        "invoice_number": "", "date": date, "client_id": client_id, "notes": "",
        "currency_code": code, "currency_symbol": symbol, "exchange_rate": rate,
        "rate_currency_code": rate_code,
        "rate_currency_symbol": if rate_code == "USD" { "$" } else if rate_code == "VES" { "Bs" } else { "€" },
        "items": items, "taxes": taxes, "withholdings": withholdings
    })
}

pub fn line(description: &str, quantity: f64, unit_price: f64) -> Value {
    json!({ "description": description, "quantity": quantity, "unit_price": unit_price })
}

pub fn tax(name: &str, rate: f64) -> Value {
    json!({ "tax_id": null, "name": name, "rate": rate })
}

pub fn withholding(name: &str, rate: f64) -> Value {
    json!({ "withholding_id": null, "name": name, "rate": rate, "base": "subtotal" })
}

/// The fixture in a scratch database of its own.
pub async fn seed() -> Option<Seeded> {
    let (scratch, pool) = ScratchDatabase::create().await?;
    Some(seed_on(scratch, pool).await)
}

async fn seed_on(scratch: ScratchDatabase, pool: sqlx::PgPool) -> Seeded {
    let app = app_on_pool(pool, AppOptions::default(), Arc::new(UnavailableMicrosoft)).await;
    let (_, admin_token) = app.admin().await;
    let (owner_id, token, acme) = owner_with_client(&app, &admin_token, "owner").await;
    let mut seeded = Seeded {
        app,
        scratch,
        owner_id,
        token,
        admin_token,
        acme,
        beta: 0,
        supplier: 0,
        issued: Vec::new(),
        received: Vec::new(),
    };
    let clients = |name: &str, document: &str| client_body(name, document);
    let beta = seeded
        .app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/clients"),
            Some(&seeded.token),
            None,
            Some(clients("Beta Corp", "V-98.765.432")),
        )
        .await;
    seeded.beta = beta.json()["id"].as_i64().unwrap();
    let supplier = seeded
        .app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/clients"),
            Some(&seeded.token),
            None,
            Some(clients("Zeta Supplies", "J-555")),
        )
        .await;
    seeded.supplier = supplier.json()["id"].as_i64().unwrap();
    let (acme, beta, supplier) = (seeded.acme, seeded.beta, seeded.supplier);

    let issued = [
        // 0: two taxes, a half cent in the second line's tax.
        note(
            "2026-01-15",
            acme,
            "USD",
            "$",
            36.5,
            "VES",
            json!([line("Service", 2.0, 50.0), line("Extra", 1.0, 2.90)]),
            json!([tax("IVA", 16.0), tax("Extra", 5.0)]),
            json!([]),
        ),
        // 1: a withholding.
        note(
            "2026-02-10",
            beta,
            "USD",
            "$",
            36.5,
            "VES",
            json!([line("Consulting", 1.0, 100.0)]),
            json!([]),
            json!([withholding("ISLR", 3.0)]),
        ),
        // 2: same date as the previous one, another currency.
        note(
            "2026-02-10",
            acme,
            "EUR",
            "€",
            1.08,
            "USD",
            json!([line("Licence", 10.0, 9.99)]),
            json!([tax("IVA", 16.0)]),
            json!([]),
        ),
        // 3: the exact half cent (2.90 at 5 %), later voided.
        note(
            "2026-03-31",
            beta,
            "USD",
            "$",
            1.0,
            "USD",
            json!([line("Half", 1.0, 2.90)]),
            json!([tax("IVA", 5.0)]),
            json!([]),
        ),
        // 4: bolivares converted to dollars.
        note(
            "2026-11-30",
            acme,
            "VES",
            "Bs",
            0.0275,
            "USD",
            json!([line("Local", 3.0, 1000.50)]),
            json!([tax("IVA", 16.0)]),
            json!([withholding("IVA", 75.0)]),
        ),
        // 5: the newest.
        note(
            "2026-12-01",
            beta,
            "USD",
            "$",
            36.5,
            "VES",
            json!([line("Monthly", 1.0, 1234.56)]),
            json!([tax("IVA", 16.0)]),
            json!([]),
        ),
    ];
    for body in issued {
        let created = seeded.post(body).await;
        seeded.issued.push(created["id"].as_i64().unwrap());
    }
    let mut non_fiscal = note(
        "2026-12-01",
        acme,
        "USD",
        "$",
        36.5,
        "VES",
        json!([line("Informal", 1.0, 10.0)]),
        json!([]),
        json!([]),
    );
    non_fiscal["fiscal"] = json!(false);
    let created = seeded.post(non_fiscal).await;
    seeded.issued.push(created["id"].as_i64().unwrap());

    let received = [
        ("2026-01-20", "A-100", "USD", "$", 36.5, "VES", 40.0),
        ("2026-12-01", "B-200", "USD", "$", 36.5, "VES", 15.5),
        ("2026-12-01", "C-300", "VES", "Bs", 0.0275, "USD", 400.0),
    ];
    for (date, reference, code, symbol, rate, rate_code, price) in received {
        let mut body = note(
            date,
            supplier,
            code,
            symbol,
            rate,
            rate_code,
            json!([line("Goods", 1.0, price)]),
            json!([tax("IVA", 16.0)]),
            json!([]),
        );
        body["direction"] = json!("received");
        body["supplier_reference"] = json!(reference);
        let created = seeded.post(body).await;
        seeded.received.push(created["id"].as_i64().unwrap());
    }

    // The notes the previous release left are version 1; the half cent one
    // shows it. Notes 1, 3 (issued) and the first received one.
    let (i, r) = (&seeded.issued, &seeded.received);
    let old = [i[1], i[3], i[5], r[0]];
    seeded.version_1(&old).await;
    seeded.set_status(seeded.issued[2], "PAGADA").await;
    seeded.set_status(seeded.issued[3], "ANULADA").await;
    seeded.set_status(seeded.received[1], "PAGADA").await;
    seeded.set_status(seeded.received[2], "ANULADA").await;
    seeded
}
