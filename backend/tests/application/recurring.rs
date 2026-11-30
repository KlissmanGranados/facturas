//! Recurring invoice templates against Postgres: the claim, the run history
//! and its uniqueness, and the link from generated invoices.

use std::sync::Arc;

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use facturas_backend::application::ports::{InvoiceRepository, RecurringInvoiceRepository};
use facturas_backend::domain::error::DomainResult;
use facturas_backend::domain::invoice::{InvoiceInput, InvoiceItemInput};
use facturas_backend::domain::recurring::{
    AmountsIn, NewRun, RecurringInput, RecurringInvoice, RunStatus,
};
use facturas_backend::infrastructure::postgres::invoices::PgInvoiceRepository;
use facturas_backend::infrastructure::postgres::recurring::PgRecurringInvoiceRepository;
use facturas_backend::infrastructure::postgres::{MIGRATOR, connect, migrate};
use sqlx::PgPool;

const TEST_DATABASE_URL: &str = "TEST_DATABASE_URL";

/// A fresh, migrated database so the claim never meets another test's rows.
async fn fresh_database() -> Option<(PgPool, PgPool, String)> {
    let Ok(url) = std::env::var(TEST_DATABASE_URL) else {
        eprintln!("skipping Postgres recurring test: {TEST_DATABASE_URL} is not set");
        return None;
    };
    let admin = connect(&url, 2).await.expect("test database");
    let name = format!("recurring_{}", uuid::Uuid::new_v4().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&admin)
        .await
        .expect("create database");
    let (base, _) = url.rsplit_once('/').expect("database url");
    let pool = connect(&format!("{base}/{name}"), 4)
        .await
        .expect("fresh database");
    migrate(&pool).await.expect("migrations");
    Some((admin, pool, name))
}

async fn drop_database(admin: PgPool, pool: PgPool, name: &str) {
    pool.close().await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {name} WITH (FORCE)"
    )))
    .execute(&admin)
    .await
    .expect("drop database");
}

fn at(day: u32, hour: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, day, hour, 0, 0).unwrap()
}

async fn user_with_client(pool: &PgPool, username: &str) -> (i64, i64) {
    let user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, display_name, password_hash, role) \
         VALUES ($1, $1, 'x', 'user') RETURNING id",
    )
    .bind(username)
    .fetch_one(pool)
    .await
    .unwrap();
    let client_id: i64 = sqlx::query_scalar(
        "INSERT INTO clients (owner_id, name, document_type, document_number) \
         VALUES ($1, 'Acme', 'RIF', 'J-1') RETURNING id",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap();
    (user_id, client_id)
}

fn input(client_id: i64) -> RecurringInput {
    RecurringInput {
        client_id,
        name: "Retainer".into(),
        currency_code: "USD".into(),
        currency_symbol: "$".into(),
        rate_currency_code: "VES".into(),
        rate_currency_symbol: "Bs".into(),
        items: vec![InvoiceItemInput {
            description: "Service".into(),
            quantity: 1.0,
            unit_price: 100.0,
            base_unit_price: None,
        }],
        frequency: "monthly".into(),
        day_of_month: Some(1),
        time: "08:00".into(),
        timezone: "UTC".into(),
        start_date: "2026-01-01".into(),
        active: true,
        ..RecurringInput::default()
    }
}

async fn create(
    repo: &PgRecurringInvoiceRepository,
    owner: i64,
    client: i64,
    active: bool,
    next: Option<DateTime<Utc>>,
) -> RecurringInvoice {
    let mut value = input(client);
    value.active = active;
    let draft = value.prepare(true).unwrap();
    repo.create(owner, &draft, next).await.unwrap()
}

fn run(recurring_id: i64, period: &str) -> NewRun {
    NewRun {
        recurring_id,
        period_key: period.into(),
        scheduled_for: at(1, 8),
        status: RunStatus::Failed,
        invoice_id: None,
        error: Some("rate missing".into()),
        email_status: None,
        rate: None,
    }
}

#[tokio::test]
async fn a_template_round_trips_through_storage() {
    let Some((admin, pool, name)) = fresh_database().await else {
        return;
    };
    let (owner, client) = user_with_client(&pool, "boss").await;
    let repo = PgRecurringInvoiceRepository::new(pool.clone());
    let stored = create(&repo, owner, client, true, Some(at(1, 8))).await;
    assert_eq!(stored.account_id, owner);
    assert!(stored.active);
    assert!(!stored.auto_send);
    assert_eq!(stored.template.currency_code, "USD");
    assert_eq!(stored.template.items[0].description, "Service");
    assert_eq!(stored.next_run_at, Some(at(1, 8)));
    assert_eq!(
        repo.find(owner, stored.id).await.unwrap(),
        Some(stored.clone())
    );
    assert_eq!(repo.list(owner, Some(client)).await.unwrap().len(), 1);
    assert!(repo.list(owner, Some(client + 1)).await.unwrap().is_empty());
    // Scoped to the account.
    let (other, _) = user_with_client(&pool, "other").await;
    assert_eq!(repo.find(other, stored.id).await.unwrap(), None);
    assert!(!repo.delete(other, stored.id).await.unwrap());
    assert!(repo.delete(owner, stored.id).await.unwrap());
    drop_database(admin, pool, &name).await;
}

#[tokio::test]
async fn claim_due_returns_a_due_template_once_while_leased() {
    let Some((admin, pool, name)) = fresh_database().await else {
        return;
    };
    let (owner, client) = user_with_client(&pool, "boss").await;
    let repo = Arc::new(PgRecurringInvoiceRepository::new(pool.clone()));
    let due = create(&repo, owner, client, true, Some(at(1, 8))).await;
    let _later = create(&repo, owner, client, true, Some(at(5, 8))).await;
    let _paused = create(&repo, owner, client, false, Some(at(1, 8))).await;
    let _never = create(&repo, owner, client, true, None).await;

    let now = at(2, 0);
    let claimed = repo.claim_due(now, now + Duration::hours(1)).await.unwrap();
    assert_eq!(claimed.map(|template| template.id), Some(due.id));
    // Leased: nothing else is due, and the same one is not handed out again.
    assert!(
        repo.claim_due(now, now + Duration::hours(1))
            .await
            .unwrap()
            .is_none()
    );
    // A lapsed lease no longer blocks.
    let after = now + Duration::hours(2);
    let again = repo
        .claim_due(after, after + Duration::hours(1))
        .await
        .unwrap();
    assert_eq!(again.map(|template| template.id), Some(due.id));

    // Advancing releases the lease and moves the next run out of reach.
    repo.advance(due.id, Some(at(20, 8)), Some(at(1, 8)))
        .await
        .unwrap();
    assert!(
        repo.claim_due(after, after + Duration::hours(1))
            .await
            .unwrap()
            .is_none()
    );
    let advanced = repo.find(owner, due.id).await.unwrap().unwrap();
    assert_eq!(advanced.next_run_at, Some(at(20, 8)));
    assert_eq!(advanced.last_run_at, Some(at(1, 8)));
    drop_database(admin, pool, &name).await;
}

#[tokio::test]
async fn concurrent_claims_hand_a_template_to_one_caller() {
    let Some((admin, pool, name)) = fresh_database().await else {
        return;
    };
    let (owner, client) = user_with_client(&pool, "boss").await;
    let repo = Arc::new(PgRecurringInvoiceRepository::new(pool.clone()));
    create(&repo, owner, client, true, Some(at(1, 8))).await;
    let now = at(2, 0);
    let claims: Vec<DomainResult<Option<RecurringInvoice>>> =
        futures_util::future::join_all((0..4).map(|_| {
            let repo = repo.clone();
            async move { repo.claim_due(now, now + Duration::hours(1)).await }
        }))
        .await;
    let won = claims
        .into_iter()
        .filter(|claim| claim.as_ref().unwrap().is_some())
        .count();
    assert_eq!(won, 1);
    drop_database(admin, pool, &name).await;
}

#[tokio::test]
async fn a_period_runs_once_and_the_history_lists_newest_first() {
    let Some((admin, pool, name)) = fresh_database().await else {
        return;
    };
    let (owner, client) = user_with_client(&pool, "boss").await;
    let repo = PgRecurringInvoiceRepository::new(pool.clone());
    let template = create(&repo, owner, client, true, Some(at(1, 8))).await;

    let first = repo
        .record_run(&run(template.id, "2026-12-01"))
        .await
        .unwrap()
        .expect("first run of the period");
    assert_eq!(first.status, RunStatus::Failed);
    assert_eq!(first.error.as_deref(), Some("rate missing"));
    // The same period again is rejected and writes nothing.
    assert!(
        repo.record_run(&NewRun {
            status: RunStatus::Created,
            error: None,
            ..run(template.id, "2026-12-01")
        })
        .await
        .unwrap()
        .is_none()
    );
    let mut next = run(template.id, "2027-01-01");
    next.scheduled_for = Utc.with_ymd_and_hms(2027, 1, 1, 8, 0, 0).unwrap();
    let second = repo.record_run(&next).await.unwrap().expect("next period");
    repo.set_run_email_status(second.id, "sent", None)
        .await
        .unwrap();

    let runs = repo.list_runs(owner, template.id, 10).await.unwrap();
    assert_eq!(
        runs.iter()
            .map(|run| run.period_key.as_str())
            .collect::<Vec<_>>(),
        ["2027-01-01", "2026-12-01"]
    );
    assert_eq!(runs[0].email_status.as_deref(), Some("sent"));
    assert_eq!(runs[1].status, RunStatus::Failed);
    // Another account sees no history, and a limit trims it.
    let (other, _) = user_with_client(&pool, "other").await;
    assert!(
        repo.list_runs(other, template.id, 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        repo.list_runs(owner, template.id, 1).await.unwrap().len(),
        1
    );

    // The runs go with the template.
    repo.delete(owner, template.id).await.unwrap();
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM recurring_invoice_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    drop_database(admin, pool, &name).await;
}

#[tokio::test]
async fn generated_invoices_point_at_their_template_until_it_is_deleted() {
    let Some((admin, pool, name)) = fresh_database().await else {
        return;
    };
    let (owner, client) = user_with_client(&pool, "boss").await;
    let recurring = PgRecurringInvoiceRepository::new(pool.clone());
    let invoices = PgInvoiceRepository::new(pool.clone());
    let template = create(&recurring, owner, client, true, Some(at(1, 8))).await;

    let mut draft = InvoiceInput {
        invoice_number: "000001".into(),
        date: "2026-12-01".into(),
        ..template.template.to_input(
            "000001".into(),
            NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            client,
            1.0,
        )
    }
    .prepare(true)
    .unwrap();
    draft.recurring_invoice_id = Some(template.id);
    let generated = invoices.create(owner, &draft).await.unwrap();
    draft.invoice_number = "000002".into();
    draft.recurring_invoice_id = None;
    let manual = invoices.create(owner, &draft).await.unwrap();

    let view = |id| invoices.find(owner, id);
    // Generated and manual collection notes share the fiscal sequence.
    for (id, number) in [(generated, "000001"), (manual, "000002")] {
        let stored = view(id).await.unwrap().unwrap().invoice;
        assert_eq!(
            (stored.invoice_number.as_str(), stored.fiscal),
            (number, true)
        );
    }
    assert_eq!(
        view(generated).await.unwrap().unwrap().recurring_invoice_id,
        Some(template.id)
    );
    assert_eq!(
        view(manual).await.unwrap().unwrap().recurring_invoice_id,
        None
    );

    // Deleting the template keeps the invoice, now unbadged.
    recurring.delete(owner, template.id).await.unwrap();
    assert_eq!(
        view(generated).await.unwrap().unwrap().recurring_invoice_id,
        None
    );
    drop_database(admin, pool, &name).await;
}

fn generated_draft(
    template: &RecurringInvoice,
    number: &str,
) -> facturas_backend::domain::invoice::InvoiceDraft {
    let mut draft = template
        .template
        .to_input(
            number.into(),
            NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            template.client_id,
            1.0,
        )
        .prepare(true)
        .unwrap();
    draft.recurring_invoice_id = Some(template.id);
    draft
}

fn created_run(template: &RecurringInvoice, period: &str) -> NewRun {
    NewRun {
        status: RunStatus::Created,
        error: None,
        ..run(template.id, period)
    }
}

#[tokio::test]
async fn concurrent_attempts_at_a_period_produce_one_invoice() {
    let Some((admin, pool, name)) = fresh_database().await else {
        return;
    };
    let (owner, client) = user_with_client(&pool, "boss").await;
    let repo = Arc::new(PgRecurringInvoiceRepository::new(pool.clone()));
    let template = create(&repo, owner, client, true, Some(at(1, 8))).await;
    let outcomes: Vec<_> = futures_util::future::join_all((0..4).map(|n| {
        let repo = repo.clone();
        let template = template.clone();
        async move {
            // Different numbers: only the period key can stop the duplicates.
            let draft = generated_draft(&template, &format!("00000{n}"));
            repo.record_run_with_invoice(owner, &draft, &created_run(&template, "2026-12-01"))
                .await
                .unwrap()
        }
    }))
    .await;
    let winners: Vec<_> = outcomes.iter().flatten().collect();
    assert_eq!(winners.len(), 1);
    assert_eq!(winners[0].status, RunStatus::Created);
    let invoices: i64 =
        sqlx::query_scalar("SELECT count(*) FROM invoices WHERE recurring_invoice_id = $1")
            .bind(template.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(invoices, 1);
    let runs = repo.list_runs(owner, template.id, 10).await.unwrap();
    assert_eq!(runs.len(), 1);
    assert!(runs[0].invoice_id.is_some());
    drop_database(admin, pool, &name).await;
}

#[tokio::test]
async fn a_failed_invoice_leaves_no_run_behind() {
    let Some((admin, pool, name)) = fresh_database().await else {
        return;
    };
    let (owner, client) = user_with_client(&pool, "boss").await;
    let repo = PgRecurringInvoiceRepository::new(pool.clone());
    let template = create(&repo, owner, client, true, Some(at(1, 8))).await;
    let draft = generated_draft(&template, "000001");
    repo.record_run_with_invoice(owner, &draft, &created_run(&template, "2026-12-01"))
        .await
        .unwrap()
        .expect("first period");
    // The counter falls behind the stored numbers (legacy data): the next
    // number is taken, the invoice cannot be created, so the run of the next
    // period must not exist either (the period stays free to retry).
    sqlx::query("UPDATE invoice_number_sequences SET last_value = 0 WHERE owner_id = $1")
        .bind(owner)
        .execute(&pool)
        .await
        .unwrap();
    let failure = repo
        .record_run_with_invoice(owner, &draft, &created_run(&template, "2027-01-01"))
        .await
        .unwrap_err();
    assert_eq!(
        failure.code,
        facturas_backend::domain::error::ErrorCode::InvoiceNumberDuplicated
    );
    let runs = repo.list_runs(owner, template.id, 10).await.unwrap();
    assert_eq!(runs.len(), 1);
    drop_database(admin, pool, &name).await;
}

#[tokio::test]
async fn the_amounts_currency_and_the_run_rate_round_trip_through_storage() {
    let Some((admin, pool, name)) = fresh_database().await else {
        return;
    };
    let (owner, client) = user_with_client(&pool, "boss").await;
    let repo = PgRecurringInvoiceRepository::new(pool.clone());
    let default = create(&repo, owner, client, true, Some(at(1, 8))).await;
    assert_eq!(default.amounts_in, AmountsIn::Invoice);

    let mut value = input(client);
    value.currency_code = "VES".into();
    value.rate_currency_code = "USD".into();
    value.amounts_in = "base".into();
    let draft = value.prepare(true).unwrap();
    let stored = repo.create(owner, &draft, Some(at(1, 8))).await.unwrap();
    assert_eq!(stored.amounts_in, AmountsIn::Base);
    assert_eq!(
        repo.find(owner, stored.id)
            .await
            .unwrap()
            .unwrap()
            .amounts_in,
        AmountsIn::Base
    );
    let mut back = input(client);
    back.currency_code = "VES".into();
    back.rate_currency_code = "USD".into();
    let draft = back.prepare(true).unwrap();
    let updated = repo
        .update(owner, stored.id, &draft, Some(at(1, 8)))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(updated.amounts_in, AmountsIn::Invoice);

    let mut with_rate = run(stored.id, "2026-12-01");
    with_rate.rate = Some(40.5);
    let recorded = repo.record_run(&with_rate).await.unwrap().unwrap();
    assert_eq!(recorded.rate, Some(40.5));
    let none = repo
        .record_run(&run(stored.id, "2026-12-02"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(none.rate, None);
    let listed = repo.list_runs(owner, stored.id, 10).await.unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().any(|r| r.rate == Some(40.5)));
    // Only the two known values are storable.
    let bad = sqlx::query("UPDATE recurring_invoices SET amounts_in = 'other' WHERE id = $1")
        .bind(stored.id)
        .execute(&pool)
        .await;
    assert!(bad.is_err());
    drop_database(admin, pool, &name).await;
}

#[tokio::test]
async fn existing_templates_migrate_as_invoice_amounts_and_runs_without_a_rate() {
    let Ok(url) = std::env::var(TEST_DATABASE_URL) else {
        eprintln!("skipping Postgres migration test: {TEST_DATABASE_URL} is not set");
        return;
    };
    let admin = connect(&url, 2).await.expect("test database");
    let name = format!("recurring_{}", uuid::Uuid::new_v4().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&admin)
        .await
        .expect("create database");
    let (base, _) = url.rsplit_once('/').expect("database url");
    let pool = connect(&format!("{base}/{name}"), 4)
        .await
        .expect("fresh database");
    MIGRATOR
        .run_to(25, &pool)
        .await
        .expect("migrations up to 0025");
    let (owner, client) = user_with_client(&pool, "legacy").await;
    let template_id: i64 = sqlx::query_scalar(
        "INSERT INTO recurring_invoices (owner_id, client_id, name, template, frequency, \
         weekday, run_time, timezone, start_date) \
         VALUES ($1, $2, 'Old', '{}'::jsonb, 'weekly', 'monday', '08:00', 'UTC', '2026-01-01') \
         RETURNING id",
    )
    .bind(owner)
    .bind(client)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO recurring_invoice_runs (recurring_id, period_key, scheduled_for, status) \
         VALUES ($1, '2026-01-05', '2026-01-05T08:00:00Z', 'created')",
    )
    .bind(template_id)
    .execute(&pool)
    .await
    .unwrap();

    migrate(&pool).await.expect("migrations 0026+");
    let amounts_in: String =
        sqlx::query_scalar("SELECT amounts_in FROM recurring_invoices WHERE id = $1")
            .bind(template_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(amounts_in, "invoice");
    let rate: Option<f64> =
        sqlx::query_scalar("SELECT rate FROM recurring_invoice_runs WHERE recurring_id = $1")
            .bind(template_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rate, None);
    drop_database(admin, pool, &name).await;
}

#[tokio::test]
async fn existing_subtrahends_migrate_as_fixed_and_the_rest_as_none() {
    let Ok(url) = std::env::var(TEST_DATABASE_URL) else {
        eprintln!("skipping Postgres migration test: {TEST_DATABASE_URL} is not set");
        return;
    };
    let admin = connect(&url, 2).await.expect("test database");
    let name = format!("subtrahend_{}", uuid::Uuid::new_v4().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&admin)
        .await
        .expect("create database");
    let (base, _) = url.rsplit_once('/').expect("database url");
    let pool = connect(&format!("{base}/{name}"), 4)
        .await
        .expect("fresh database");
    // 0035 is the last migration before the subtrahend kind.
    MIGRATOR
        .run_to(35, &pool)
        .await
        .expect("migrations up to 0035");
    let (owner, client) = user_with_client(&pool, "legacy").await;
    for (label, amount) in [("fixed", Some(400.0)), ("none", None)] {
        sqlx::query(
            "INSERT INTO withholdings (owner_id, name, rate, subtrahend, \
             subtrahend_currency_code, subtrahend_currency_symbol) \
             VALUES ($1, $2, 3, $3, $4, $5)",
        )
        .bind(owner)
        .bind(label)
        .bind(amount)
        .bind(amount.map(|_| "VES"))
        .bind(amount.map(|_| "Bs"))
        .execute(&pool)
        .await
        .unwrap();
    }
    let invoice_id: i64 = sqlx::query_scalar(
        "INSERT INTO invoices (owner_id, invoice_number, date, client_id, currency_code, \
         currency_symbol, exchange_rate, rate_currency_code, rate_currency_symbol) \
         VALUES ($1, '1', '2026-01-01', $2, 'VES', 'Bs', 1, 'VES', 'Bs') RETURNING id",
    )
    .bind(owner)
    .bind(client)
    .fetch_one(&pool)
    .await
    .unwrap();
    for (label, amount) in [("fixed", Some(400.0)), ("none", None)] {
        sqlx::query(
            "INSERT INTO invoice_withholdings (owner_id, invoice_id, name, rate, base, \
             subtrahend, subtrahend_currency_code, subtrahend_currency_symbol) \
             VALUES ($1, $2, $3, 3, 'subtotal', $4, $5, $6)",
        )
        .bind(owner)
        .bind(invoice_id)
        .bind(label)
        .bind(amount)
        .bind(amount.map(|_| "VES"))
        .bind(amount.map(|_| "Bs"))
        .execute(&pool)
        .await
        .unwrap();
    }

    migrate(&pool).await.expect("migrations 0036+");
    for table in ["withholdings", "invoice_withholdings"] {
        let rows: Vec<(String, String, Option<f64>)> = sqlx::query_as(sqlx::AssertSqlSafe(
            format!("SELECT name, subtrahend_kind, subtrahend_factor FROM {table} ORDER BY name"),
        ))
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            rows,
            vec![
                ("fixed".to_string(), "fixed".to_string(), None),
                ("none".to_string(), "none".to_string(), None),
            ],
            "{table}"
        );
    }
    // The kind and its figures stay consistent from now on.
    let inconsistent = sqlx::query(
        "UPDATE withholdings SET subtrahend_kind = 'tax_unit_factor' WHERE name = 'none'",
    )
    .execute(&pool)
    .await;
    assert!(inconsistent.is_err());
    drop_database(admin, pool, &name).await;
}
