use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::Row;

use super::support::{AppOptions, TestApp, app, app_with};
use crate::{client_body, invoice_body, owner_with_client};

const BILLING: &str = "billing@acme.test";

struct Setup {
    admin_token: String,
    id: i64,
    token: String,
    client_id: i64,
}

async fn setup(app: &TestApp) -> Setup {
    let (_, admin_token) = app.admin().await;
    let (id, token, client_id) = owner_with_client(app, &admin_token, "owner").await;
    Setup {
        admin_token,
        id,
        token,
        client_id,
    }
}

async fn set_billing(app: &TestApp, s: &Setup, email: &str) {
    let mut body = client_body("Acme", "j-123");
    body["billing_email"] = json!(email);
    let reply = app
        .send(
            Method::PUT,
            &format!("/accounts/{}/clients/{}", s.id, s.client_id),
            Some(&s.token),
            None,
            Some(body),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
}

async fn create_invoice(app: &TestApp, s: &Setup) -> Value {
    let reply = app
        .send(
            Method::POST,
            &format!("/accounts/{}/invoices", s.id),
            Some(&s.token),
            None,
            Some(invoice_body("000001", "2026-11-20", s.client_id)),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()
}

fn email_path(s: &Setup, invoice: &Value) -> String {
    format!("/accounts/{}/invoices/{}/email", s.id, invoice["id"])
}

#[tokio::test]
async fn existing_invoice_endpoints_behave_as_before_and_start_never_emailed() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let created = create_invoice(&app, &s).await;
    for field in ["emailed_at", "emailed_to", "email_mode", "email_error"] {
        assert!(created[field].is_null(), "{field}");
    }
    let base = format!("/accounts/{}/invoices/{}", s.id, created["id"]);
    let update = app
        .send(
            Method::PUT,
            &base,
            Some(&s.token),
            None,
            Some(invoice_body("000001", "2026-11-21", s.client_id)),
        )
        .await;
    assert_eq!(update.status, StatusCode::OK, "{:?}", update.json());
    assert_eq!(update.json()["date"], "2026-11-21");
    let pdf = app
        .send(
            Method::GET,
            &format!("{base}/pdf"),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(pdf.status, StatusCode::OK);
    assert!(pdf.bytes.starts_with(b"%PDF"));
}

#[tokio::test]
async fn a_client_without_billing_email_answers_422() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let invoice = create_invoice(&app, &s).await;
    let reply = app
        .send(
            Method::POST,
            &email_path(&s, &invoice),
            Some(&s.token),
            Some("en"),
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.code(), "invoice.billing_email_missing");
    assert!(reply.message().contains("Acme"), "{}", reply.message());
    assert_eq!(app.mailer.count(), 0);
}

#[tokio::test]
async fn the_manual_send_goes_out_once_and_is_persisted() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    let path = email_path(&s, &invoice);
    let sent = app
        .send(Method::POST, &path, Some(&s.token), None, None)
        .await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    let json = sent.json();
    assert!(json["emailed_at"].is_string());
    assert_eq!(json["emailed_to"], BILLING);
    assert_eq!(json["email_mode"], "manual");
    assert!(json["email_error"].is_null());
    let mail = app.mailer.last();
    assert_eq!(mail.to, BILLING);
    assert!(mail.subject.starts_with("Nota de cobro 000001"));
    assert!(mail.attachments[0].bytes.starts_with(b"%PDF"));

    let get = app
        .send(
            Method::GET,
            &format!("/accounts/{}/invoices/{}", s.id, invoice["id"]),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(get.json()["emailed_to"], BILLING);

    let again = app
        .send(Method::POST, &path, Some(&s.token), Some("en"), None)
        .await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.code(), "invoice.already_emailed");
    assert_eq!(app.mailer.count(), 1);
    let row = sqlx::query("SELECT email_mode FROM invoices WHERE id = $1")
        .bind(invoice["id"].as_i64().unwrap())
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(
        row.get::<Option<String>, _>("email_mode").as_deref(),
        Some("manual")
    );
}

#[tokio::test]
async fn a_failed_send_is_reported_stored_and_leaves_the_invoice_unsent() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    app.mailer.fail_with("550 mailbox unavailable");
    let reply = app
        .send(
            Method::POST,
            &email_path(&s, &invoice),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.code(), "email.send_failed");
    let get = app
        .send(
            Method::GET,
            &format!("/accounts/{}/invoices/{}", s.id, invoice["id"]),
            Some(&s.token),
            None,
            None,
        )
        .await
        .json();
    assert!(get["emailed_at"].is_null());
    assert_eq!(get["email_error"], "550 mailbox unavailable");
}

#[tokio::test]
async fn without_any_mailer_the_answer_is_503_not_configured() {
    let Some(app) = app_with(AppOptions {
        mailer: false,
        ..AppOptions::default()
    })
    .await
    else {
        return;
    };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    let reply = app
        .send(
            Method::POST,
            &email_path(&s, &invoice),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.code(), "smtp.not_configured");
}

#[tokio::test]
async fn a_reader_cannot_send() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    let (_, reader_token) = app.user(&s.admin_token, "reader").await;
    app.send(
        Method::POST,
        "/me/grants",
        Some(&s.token),
        None,
        Some(json!({ "username": app.username("reader") })),
    )
    .await;
    let reply = app
        .send(
            Method::POST,
            &email_path(&s, &invoice),
            Some(&reader_token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(app.mailer.count(), 0);
}

async fn claim_column(app: &TestApp, invoice: &Value) -> Option<chrono::DateTime<chrono::Utc>> {
    sqlx::query("SELECT email_sending_until FROM invoices WHERE id = $1")
        .bind(invoice["id"].as_i64().unwrap())
        .fetch_one(&app.pool)
        .await
        .unwrap()
        .get("email_sending_until")
}

#[tokio::test]
async fn a_live_claim_blocks_the_send_with_409_and_a_lapsed_one_does_not() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    let id = invoice["id"].as_i64().unwrap();
    sqlx::query(
        "UPDATE invoices SET email_sending_until = now() + interval '2 minutes' WHERE id = $1",
    )
    .bind(id)
    .execute(&app.pool)
    .await
    .unwrap();
    let blocked = app
        .send(
            Method::POST,
            &email_path(&s, &invoice),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(blocked.status, StatusCode::CONFLICT, "{:?}", blocked.json());
    assert_eq!(blocked.code(), "invoice.email_in_progress");
    assert_eq!(app.mailer.count(), 0);

    sqlx::query(
        "UPDATE invoices SET email_sending_until = now() - interval '1 minute' WHERE id = $1",
    )
    .bind(id)
    .execute(&app.pool)
    .await
    .unwrap();
    let sent = app
        .send(
            Method::POST,
            &email_path(&s, &invoice),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    assert_eq!(app.mailer.count(), 1);
    assert_eq!(
        claim_column(&app, &invoice).await,
        None,
        "the claim is released"
    );
}

#[tokio::test]
async fn a_failed_send_releases_the_claim_so_a_retry_works() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    app.mailer.fail_with("550 mailbox unavailable");
    let failed = app
        .send(
            Method::POST,
            &email_path(&s, &invoice),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(failed.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(claim_column(&app, &invoice).await, None);
    app.mailer.recover();
    let retry = app
        .send(
            Method::POST,
            &email_path(&s, &invoice),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(retry.status, StatusCode::OK, "{:?}", retry.json());
}

#[tokio::test]
async fn only_one_of_two_simultaneous_claims_wins() {
    use facturas_backend::application::ports::InvoiceRepository;
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    let id = invoice["id"].as_i64().unwrap();
    let repository = facturas_backend::infrastructure::postgres::invoices::PgInvoiceRepository::new(
        app.pool.clone(),
    );
    let now = chrono::Utc::now();
    let until = now + chrono::Duration::minutes(2);
    let attempts = futures_util::future::join_all(
        (0..8).map(|_| repository.claim_email(s.id, id, now, until, false)),
    )
    .await;
    let won = attempts
        .into_iter()
        .filter(|claim| *claim.as_ref().unwrap())
        .count();
    assert_eq!(won, 1);
}

#[tokio::test]
async fn a_hand_made_invoice_is_emailed_without_cc_or_bcc() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    assert_eq!(invoice["email_cc"], json!([]));
    assert_eq!(invoice["email_bcc"], json!([]));
    let sent = app
        .send(
            Method::POST,
            &email_path(&s, &invoice),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    let mail = app.mailer.last();
    assert!(mail.cc.is_empty() && mail.bcc.is_empty(), "{mail:?}");
}

#[tokio::test]
async fn a_note_without_the_pdf_and_without_attachments_has_nothing_to_send() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    assert_eq!(invoice["attach_pdf"], true);
    let base = format!("/accounts/{}/invoices/{}", s.id, invoice["id"]);

    let mut body = invoice_body("000001", "2026-11-20", s.client_id);
    body["attach_pdf"] = json!(false);
    let updated = app
        .send(Method::PUT, &base, Some(&s.token), None, Some(body))
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    assert_eq!(updated.json()["attach_pdf"], false);
    // An update that does not carry the field keeps it.
    let kept = app
        .send(
            Method::PUT,
            &base,
            Some(&s.token),
            None,
            Some(invoice_body("000001", "2026-11-20", s.client_id)),
        )
        .await;
    assert_eq!(kept.json()["attach_pdf"], false);
    let read = app
        .send(Method::GET, &base, Some(&s.token), None, None)
        .await
        .json();
    assert_eq!(read["attach_pdf"], false);

    let sent = app
        .send(
            Method::POST,
            &email_path(&s, &invoice),
            Some(&s.token),
            Some("en"),
            None,
        )
        .await;
    assert_eq!(sent.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(sent.code(), "invoice.email_nothing_to_send");
    assert_eq!(app.mailer.count(), 0);
    let after = app
        .send(Method::GET, &base, Some(&s.token), None, None)
        .await
        .json();
    assert!(after["emailed_at"].is_null());
    assert!(after["email_error"].is_null());
}

// ---- unconfirmed attempts (the delivered-but-not-recorded marker) --------

/// What a send that died after the mail server accepted the message leaves:
/// the attempt marker, and a claim that has lapsed.
async fn leave_unconfirmed(app: &TestApp, invoice: &Value) {
    sqlx::query(
        "UPDATE invoices SET email_attempt_started_at = now() - interval '20 minutes', \
         email_sending_until = now() - interval '10 minutes' WHERE id = $1",
    )
    .bind(invoice["id"].as_i64().unwrap())
    .execute(&app.pool)
    .await
    .unwrap();
}

async fn marker_column(app: &TestApp, invoice: &Value) -> Option<chrono::DateTime<chrono::Utc>> {
    sqlx::query("SELECT email_attempt_started_at FROM invoices WHERE id = $1")
        .bind(invoice["id"].as_i64().unwrap())
        .fetch_one(&app.pool)
        .await
        .unwrap()
        .get("email_attempt_started_at")
}

async fn read_invoice(app: &TestApp, s: &Setup, invoice: &Value) -> Value {
    app.send(
        Method::GET,
        &format!("/accounts/{}/invoices/{}", s.id, invoice["id"]),
        Some(&s.token),
        None,
        None,
    )
    .await
    .json()
}

async fn post_email(
    app: &TestApp,
    s: &Setup,
    invoice: &Value,
    body: Option<Value>,
) -> super::support::Reply {
    app.send(
        Method::POST,
        &email_path(s, invoice),
        Some(&s.token),
        None,
        body,
    )
    .await
}

#[tokio::test]
async fn an_unconfirmed_invoice_asks_for_confirmation_and_a_confirmed_send_goes_out_once() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    assert_eq!(invoice["email_unconfirmed"], false);
    leave_unconfirmed(&app, &invoice).await;
    assert_eq!(
        read_invoice(&app, &s, &invoice).await["email_unconfirmed"],
        true
    );

    let refused = post_email(&app, &s, &invoice, None).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{:?}", refused.json());
    assert_eq!(refused.code(), "invoice.email_unconfirmed");
    // `confirm_resend: false` is the same as leaving it out.
    let refused = post_email(&app, &s, &invoice, Some(json!({ "confirm_resend": false }))).await;
    assert_eq!(refused.code(), "invoice.email_unconfirmed");
    assert_eq!(app.mailer.count(), 0);

    let sent = post_email(&app, &s, &invoice, Some(json!({ "confirm_resend": true }))).await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    let sent = sent.json();
    assert!(sent["emailed_at"].is_string());
    assert_eq!(sent["email_unconfirmed"], false);
    assert_eq!(app.mailer.count(), 1);
    assert_eq!(marker_column(&app, &invoice).await, None);
    assert_eq!(claim_column(&app, &invoice).await, None);

    // Once emailed, a confirmation changes nothing: still one email.
    let again = post_email(&app, &s, &invoice, Some(json!({ "confirm_resend": true }))).await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.code(), "invoice.already_emailed");
    assert_eq!(app.mailer.count(), 1);
}

#[tokio::test]
async fn a_confirmation_never_bypasses_a_live_claim_and_a_live_claim_is_not_unconfirmed() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    sqlx::query(
        "UPDATE invoices SET email_attempt_started_at = now(), \
         email_sending_until = now() + interval '5 minutes' WHERE id = $1",
    )
    .bind(invoice["id"].as_i64().unwrap())
    .execute(&app.pool)
    .await
    .unwrap();
    assert_eq!(
        read_invoice(&app, &s, &invoice).await["email_unconfirmed"],
        false
    );
    let blocked = post_email(&app, &s, &invoice, Some(json!({ "confirm_resend": true }))).await;
    assert_eq!(blocked.status, StatusCode::CONFLICT);
    assert_eq!(blocked.code(), "invoice.email_in_progress");
    assert_eq!(app.mailer.count(), 0);
}

#[tokio::test]
async fn a_refused_delivery_leaves_no_marker_and_the_retry_needs_no_confirmation() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    app.mailer.fail_with("550 mailbox unavailable");
    let refused = post_email(&app, &s, &invoice, None).await;
    assert_eq!(refused.code(), "email.send_failed");
    assert_eq!(marker_column(&app, &invoice).await, None);
    assert_eq!(claim_column(&app, &invoice).await, None);
    assert_eq!(
        read_invoice(&app, &s, &invoice).await["email_unconfirmed"],
        false
    );
    app.mailer.recover();
    let retry = post_email(&app, &s, &invoice, None).await;
    assert_eq!(retry.status, StatusCode::OK, "{:?}", retry.json());
    assert_eq!(retry.json()["email_unconfirmed"], false);
    assert_eq!(app.mailer.count(), 1);
}

#[tokio::test]
async fn an_unknown_outcome_answers_like_a_refusal_but_leaves_the_invoice_unconfirmed() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    // The refusal of the other test answers 503 `email.send_failed`; so does
    // a connection lost after the body, with nothing of the distinction.
    app.mailer
        .fail_with_unknown_outcome("network error: connection reset");
    let failed = post_email(&app, &s, &invoice, None).await;
    assert_eq!(failed.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(failed.code(), "email.send_failed");
    let body = failed.json().to_string();
    assert!(
        !body.contains("unknown") && !body.contains("unconfirmed"),
        "{body}"
    );
    // The stored text is the one of any failed attempt.
    let stored = read_invoice(&app, &s, &invoice).await;
    assert_eq!(stored["email_error"], "network error: connection reset");
    assert_eq!(stored["email_unconfirmed"], true);
    assert!(marker_column(&app, &invoice).await.is_some());
    assert_eq!(claim_column(&app, &invoice).await, None);
    // Without a confirmation nothing goes out, even once the transport works.
    app.mailer.recover();
    let refused = post_email(&app, &s, &invoice, None).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.code(), "invoice.email_unconfirmed");
    assert_eq!(app.mailer.count(), 0);
    let sent = post_email(&app, &s, &invoice, Some(json!({ "confirm_resend": true }))).await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    assert_eq!(app.mailer.count(), 1);
    assert_eq!(marker_column(&app, &invoice).await, None);
}

#[tokio::test]
async fn the_claim_record_and_release_statements_keep_the_marker_as_designed() {
    use facturas_backend::application::ports::InvoiceRepository;
    use facturas_backend::domain::invoice::InvoiceEmail;
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    let id = invoice["id"].as_i64().unwrap();
    let repository = facturas_backend::infrastructure::postgres::invoices::PgInvoiceRepository::new(
        app.pool.clone(),
    );
    let now = chrono::Utc::now();
    let lease = chrono::Duration::minutes(10);

    // The claim sets the claim and the marker in one statement.
    assert!(
        repository
            .claim_email(s.id, id, now, now + lease, false)
            .await
            .unwrap()
    );
    assert!(marker_column(&app, &invoice).await.is_some());
    assert!(claim_column(&app, &invoice).await.is_some());
    // A refusal the server answered clears both.
    let refused = InvoiceEmail {
        error: Some("550".into()),
        ..InvoiceEmail::default()
    };
    assert!(
        repository
            .record_email(s.id, id, &refused, false)
            .await
            .unwrap()
    );
    assert_eq!(marker_column(&app, &invoice).await, None);
    assert_eq!(claim_column(&app, &invoice).await, None);

    // A timed-out delivery stores its text, frees the claim, keeps the marker.
    assert!(
        repository
            .claim_email(s.id, id, now, now + lease, false)
            .await
            .unwrap()
    );
    let timed_out = InvoiceEmail {
        error: Some("timeout".into()),
        ..InvoiceEmail::default()
    };
    assert!(
        repository
            .record_email(s.id, id, &timed_out, true)
            .await
            .unwrap()
    );
    assert!(marker_column(&app, &invoice).await.is_some());
    assert_eq!(claim_column(&app, &invoice).await, None);
    let stored = read_invoice(&app, &s, &invoice).await;
    assert_eq!(stored["email_error"], "timeout");
    assert_eq!(stored["email_unconfirmed"], true);

    // Unconfirmed: the claim is refused unless confirmed, and then taken.
    assert!(
        !repository
            .claim_email(s.id, id, now, now + lease, false)
            .await
            .unwrap()
    );
    assert!(
        repository
            .claim_email(s.id, id, now, now + lease, true)
            .await
            .unwrap()
    );
    // A confirmation does not get past the live claim it just created.
    assert!(
        !repository
            .claim_email(s.id, id, now, now + lease, true)
            .await
            .unwrap()
    );
    // Releasing an attempt that never reached the server clears both.
    repository.release_email_claim(s.id, id).await.unwrap();
    assert_eq!(marker_column(&app, &invoice).await, None);
    assert_eq!(claim_column(&app, &invoice).await, None);

    // A recorded success clears the marker too, and then nothing can claim.
    assert!(
        repository
            .claim_email(s.id, id, now, now + lease, false)
            .await
            .unwrap()
    );
    let delivered = InvoiceEmail {
        emailed_at: Some(now),
        emailed_to: Some(BILLING.into()),
        ..InvoiceEmail::default()
    };
    assert!(
        repository
            .record_email(s.id, id, &delivered, false)
            .await
            .unwrap()
    );
    assert_eq!(marker_column(&app, &invoice).await, None);
    assert!(
        !repository
            .claim_email(s.id, id, now, now + lease, true)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn the_marker_migration_applies_over_existing_invoices_and_old_code_never_touches_it() {
    use facturas_backend::application::ports::InvoiceRepository;
    use facturas_backend::infrastructure::postgres::MIGRATOR;
    let Some((scratch, pool)) = super::support::ScratchDatabase::create().await else {
        return;
    };
    MIGRATOR
        .run_to(47, &pool)
        .await
        .expect("migrations up to 0047");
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
    let mut ids = Vec::new();
    for number in ["1", "2", "3"] {
        ids.push(
            sqlx::query_scalar::<_, i64>(
                "INSERT INTO invoices (owner_id, invoice_number, date, client_id, currency_code, \
                 currency_symbol, exchange_rate, rate_currency_code, rate_currency_symbol) \
                 VALUES ($1, $2, '2026-01-01', $3, 'VES', 'Bs', 1, 'VES', 'Bs') RETURNING id",
            )
            .bind(owner)
            .bind(number)
            .bind(client)
            .fetch_one(&pool)
            .await
            .unwrap(),
        );
    }
    // Sent, failed (refused) and claimed-and-lapsed before the deploy.
    sqlx::query("UPDATE invoices SET emailed_at = now(), email_mode = 'manual' WHERE id = $1")
        .bind(ids[0])
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE invoices SET email_error = 'refused' WHERE id = $1")
        .bind(ids[1])
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE invoices SET email_sending_until = now() - interval '1 hour' WHERE id = $1",
    )
    .bind(ids[2])
    .execute(&pool)
    .await
    .unwrap();

    MIGRATOR
        .run(&pool)
        .await
        .expect("0048 applies over existing rows");
    let markers: Vec<Option<chrono::DateTime<chrono::Utc>>> = sqlx::query_scalar(
        "SELECT email_attempt_started_at FROM invoices WHERE owner_id = $1 ORDER BY id",
    )
    .bind(owner)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(markers, vec![None, None, None]);

    // The repository reads every old row as "not unconfirmed", and the row
    // that was claimed and lapsed under the old code is still claimable
    // without confirmation (nothing changes for it).
    let repository = facturas_backend::infrastructure::postgres::invoices::PgInvoiceRepository::new(
        pool.clone(),
    );
    let now = chrono::Utc::now();
    for id in &ids {
        let view = repository.find(owner, *id).await.unwrap().expect("invoice");
        assert!(!view.email.is_unconfirmed(now), "{id}");
    }
    assert!(
        repository
            .claim_email(
                owner,
                ids[2],
                now,
                now + chrono::Duration::minutes(10),
                false
            )
            .await
            .unwrap()
    );

    // Old code claims (claim column only) and records (never the marker): a
    // marker the new code left earlier stays, and never matters once sent.
    sqlx::query(
        "UPDATE invoices SET email_sending_until = NULL, emailed_at = now(), email_mode = 'manual' \
         WHERE id = $1",
    )
    .bind(ids[2])
    .execute(&pool)
    .await
    .unwrap();
    let view = repository
        .find(owner, ids[2])
        .await
        .unwrap()
        .expect("invoice");
    assert!(view.email.attempt_started_at.is_some());
    assert!(!view.email.is_unconfirmed(now));
    scratch.drop(pool).await;
}

#[tokio::test]
async fn a_confirmed_resend_the_server_refuses_ends_as_a_plain_failure() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    leave_unconfirmed(&app, &invoice).await;
    app.mailer.fail_with("550 mailbox unavailable");
    // Accepted on purpose by the spec: a definite answer from the mail server
    // clears the marker even when the send was a confirmed resend.
    let refused = post_email(&app, &s, &invoice, Some(json!({ "confirm_resend": true }))).await;
    assert_eq!(refused.code(), "email.send_failed");
    assert_eq!(marker_column(&app, &invoice).await, None);
    let stored = read_invoice(&app, &s, &invoice).await;
    assert_eq!(stored["email_error"], "550 mailbox unavailable");
    assert_eq!(stored["email_unconfirmed"], false);
    app.mailer.recover();
    let retry = post_email(&app, &s, &invoice, None).await;
    assert_eq!(retry.status, StatusCode::OK, "{:?}", retry.json());
    assert_eq!(app.mailer.count(), 1);
}

#[tokio::test]
async fn a_confirm_resend_of_the_wrong_type_is_rejected_as_a_bad_request() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    leave_unconfirmed(&app, &invoice).await;
    let reply = post_email(
        &app,
        &s,
        &invoice,
        Some(json!({ "confirm_resend": "true" })),
    )
    .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{:?}", reply.json());
    assert_eq!(reply.code(), "request.malformed_json");
    assert_eq!(app.mailer.count(), 0);
}

#[tokio::test]
async fn an_invoice_claimed_before_the_marker_existed_is_sent_like_before() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    // What the previous code leaves behind: a lapsed claim, no marker.
    sqlx::query(
        "UPDATE invoices SET email_sending_until = now() - interval '1 hour', \
         email_attempt_started_at = NULL WHERE id = $1",
    )
    .bind(invoice["id"].as_i64().unwrap())
    .execute(&app.pool)
    .await
    .unwrap();
    assert_eq!(
        read_invoice(&app, &s, &invoice).await["email_unconfirmed"],
        false
    );
    let sent = post_email(&app, &s, &invoice, None).await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    assert_eq!(app.mailer.count(), 1);
}

#[tokio::test]
async fn two_confirmed_resends_at_the_same_moment_deliver_once() {
    use facturas_backend::application::ports::InvoiceRepository;
    let Some((scratch, pool)) = super::support::ScratchDatabase::create().await else {
        return;
    };
    let app = super::support::app_on_pool(
        pool,
        AppOptions::default(),
        std::sync::Arc::new(facturas_backend::infrastructure::microsoft::UnavailableMicrosoft),
    )
    .await;
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    let invoice = create_invoice(&app, &s).await;
    let id = invoice["id"].as_i64().unwrap();
    leave_unconfirmed(&app, &invoice).await;
    let repository = facturas_backend::infrastructure::postgres::invoices::PgInvoiceRepository::new(
        app.pool.clone(),
    );
    let now = chrono::Utc::now();
    let until = now + chrono::Duration::minutes(2);
    let claims = futures_util::future::join_all(
        (0..2).map(|_| repository.claim_email(s.id, id, now, until, true)),
    )
    .await;
    assert_eq!(
        claims.into_iter().filter(|c| *c.as_ref().unwrap()).count(),
        1
    );
    // Back to unconfirmed, then through the endpoint.
    leave_unconfirmed(&app, &invoice).await;
    let body = || Some(json!({ "confirm_resend": true }));
    let (first, second) = tokio::join!(
        post_email(&app, &s, &invoice, body()),
        post_email(&app, &s, &invoice, body()),
    );
    let mut codes = [first.status.as_u16(), second.status.as_u16()];
    codes.sort_unstable();
    assert_eq!(codes, [200, 409], "{:?} {:?}", first.json(), second.json());
    assert_eq!(app.mailer.count(), 1);
    let pool = app.pool.clone();
    app.cleanup().await;
    scratch.drop(pool).await;
}
