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
        (0..8).map(|_| repository.claim_email(s.id, id, now, until)),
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
