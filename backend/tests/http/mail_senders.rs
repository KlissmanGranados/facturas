//! Mail senders over HTTP and Postgres: the CRUD and default rules, sender
//! resolution when emailing, the template link and the data migration.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};

use facturas_backend::application::ports::EmailMessage;
use facturas_backend::infrastructure::postgres::{MIGRATOR, connect};
use facturas_backend::infrastructure::security::cipher::SecretCipher;

use super::recurring::{
    GENERATOR, Setup, base as recurring_base, create as create_template, drain, generated_body,
    invoices_of, make_due, runs_of, set_billing, setup,
};
use super::smtp_microsoft::{FakeMs, microsoft_app, microsoft_sender, owner};
use super::support::{AppOptions, MFA_KEY, TestApp, app, app_on_pool};
use crate::invoice_body;

const BILLING: &str = "billing@acme.test";

fn list_path(id: i64) -> String {
    format!("/accounts/{id}/mail-senders")
}

fn sender_path(id: i64, sender: i64, tail: &str) -> String {
    format!("/accounts/{id}/mail-senders/{sender}{tail}")
}

fn sender_body(name: &str, host: &str) -> Value {
    json!({
        "name": name, "host": host, "port": 587, "tls": "starttls",
        "username": "ana@example.com", "password": "pw", "from_email": "ana@example.com",
        "from_name": "Ana", "enabled": true
    })
}

async fn add_sender(app: &TestApp, id: i64, token: &str, name: &str, host: &str) -> i64 {
    let reply = app
        .send(
            Method::POST,
            &list_path(id),
            Some(token),
            None,
            Some(sender_body(name, host)),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()["id"].as_i64().unwrap()
}

async fn senders(app: &TestApp, id: i64, token: &str) -> Vec<Value> {
    let reply = app
        .send(Method::GET, &list_path(id), Some(token), None, None)
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()["senders"].as_array().unwrap().clone()
}

fn names(list: &[Value]) -> Vec<String> {
    list.iter()
        .map(|item| item["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn the_first_sender_is_the_default_and_the_list_puts_it_first_then_by_name() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app, "ana").await;
    let zeta = add_sender(&app, id, &token, "Zeta", "smtp.z.test").await;
    add_sender(&app, id, &token, "Beta", "smtp.b.test").await;
    add_sender(&app, id, &token, "Alfa", "smtp.a.test").await;
    let list = senders(&app, id, &token).await;
    assert_eq!(names(&list), ["Zeta", "Alfa", "Beta"]);
    assert_eq!(list[0]["id"], zeta);
    let flags: Vec<bool> = list
        .iter()
        .map(|item| item["is_default"].as_bool().unwrap())
        .collect();
    assert_eq!(flags, [true, false, false]);
    assert!(list.iter().all(|item| item.get("password").is_none()));

    let blank = app
        .send(
            Method::POST,
            &list_path(id),
            Some(&token),
            Some("en"),
            Some(sender_body("  ", "smtp.x.test")),
        )
        .await;
    assert_eq!(blank.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(blank.code(), "mail_sender.name_required");
    let rename = app
        .send(
            Method::PUT,
            &sender_path(id, zeta, ""),
            Some(&token),
            None,
            Some(sender_body("", "smtp.z.test")),
        )
        .await;
    assert_eq!(rename.code(), "mail_sender.name_required");
    let ok = app
        .send(
            Method::PUT,
            &sender_path(id, zeta, ""),
            Some(&token),
            None,
            Some(sender_body("  Omega ", "smtp.z.test")),
        )
        .await;
    assert_eq!(ok.status, StatusCode::OK, "{:?}", ok.json());
    assert_eq!(ok.json()["name"], "Omega");
    assert_eq!(ok.json()["is_default"], true, "an update keeps the default");
}

async fn default_count(app: &TestApp, id: i64) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM mail_senders WHERE account_id = $1 AND is_default")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn set_default_swaps_and_there_is_always_exactly_one_default_under_concurrency() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app, "ana").await;
    let first = add_sender(&app, id, &token, "Uno", "smtp.1.test").await;
    let second = add_sender(&app, id, &token, "Dos", "smtp.2.test").await;
    let third = add_sender(&app, id, &token, "Tres", "smtp.3.test").await;
    let swapped = app
        .send(
            Method::PUT,
            &sender_path(id, second, "/default"),
            Some(&token),
            None,
            None,
        )
        .await;
    assert_eq!(swapped.status, StatusCode::OK, "{:?}", swapped.json());
    assert_eq!(swapped.json()["is_default"], true);
    assert_eq!(senders(&app, id, &token).await[0]["id"], second);

    let paths: Vec<String> = (0..4)
        .flat_map(|_| [first, second, third])
        .map(|target| sender_path(id, target, "/default"))
        .collect();
    let mut calls = Vec::new();
    for target in &paths {
        {
            calls.push(app.send(Method::PUT, target, Some(&token), None, None));
        }
    }
    for reply in futures_util::future::join_all(calls).await {
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    }
    assert_eq!(default_count(&app, id).await, 1);
    let defaults = senders(&app, id, &token)
        .await
        .iter()
        .filter(|item| item["is_default"] == true)
        .count();
    assert_eq!(defaults, 1);
}

#[tokio::test]
async fn deleting_the_default_promotes_the_oldest_remaining_sender() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app, "ana").await;
    let a = add_sender(&app, id, &token, "Zulu", "smtp.a.test").await;
    let b = add_sender(&app, id, &token, "Alfa", "smtp.b.test").await;
    let c = add_sender(&app, id, &token, "Beta", "smtp.c.test").await;
    app.send(
        Method::PUT,
        &sender_path(id, c, "/default"),
        Some(&token),
        None,
        None,
    )
    .await;
    let del = |sender: i64| {
        let target = sender_path(id, sender, "");
        let (app, token) = (&app, &token);
        async move {
            app.send(Method::DELETE, &target, Some(token), None, None)
                .await
        }
    };
    assert_eq!(del(c).await.status, StatusCode::NO_CONTENT);
    let list = senders(&app, id, &token).await;
    assert_eq!(
        list[0]["id"], a,
        "the oldest remaining, not the first by name"
    );
    assert_eq!(list[0]["is_default"], true);
    assert_eq!(default_count(&app, id).await, 1);
    assert_eq!(del(a).await.status, StatusCode::NO_CONTENT);
    assert_eq!(senders(&app, id, &token).await[0]["id"], b);
    assert_eq!(del(b).await.status, StatusCode::NO_CONTENT);
    assert!(senders(&app, id, &token).await.is_empty());
    assert_eq!(del(b).await.code(), "mail_sender.not_found");
}

#[tokio::test]
async fn a_sender_used_by_a_template_cannot_be_deleted_until_it_is_released() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let sender = add_sender(&app, s.id, &s.token, "Facturación", "smtp.f.test").await;
    let mut payload = super::recurring::generated_body(s.client_id, "QSA");
    payload["sender_id"] = json!(sender);
    payload["name"] = json!("Mensual Acme");
    let template = create_template(&app, &s, payload.clone()).await;
    assert_eq!(template["sender_id"], sender);

    let blocked = app
        .send(
            Method::DELETE,
            &sender_path(s.id, sender, ""),
            Some(&s.token),
            Some("en"),
            None,
        )
        .await;
    assert_eq!(blocked.status, StatusCode::CONFLICT);
    assert_eq!(blocked.code(), "mail_sender.in_use");
    assert!(
        blocked.message().contains("Mensual Acme"),
        "{}",
        blocked.message()
    );
    assert_eq!(senders(&app, s.id, &s.token).await.len(), 1);

    // Pointing the template at the default (null) releases it.
    payload["sender_id"] = Value::Null;
    let put = app
        .send(
            Method::PUT,
            &format!("{}/{}", recurring_base(&s), template["id"]),
            Some(&s.token),
            None,
            Some(payload),
        )
        .await;
    assert_eq!(put.status, StatusCode::OK, "{:?}", put.json());
    assert!(put.json()["sender_id"].is_null());
    let deleted = app
        .send(
            Method::DELETE,
            &sender_path(s.id, sender, ""),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn senders_of_another_account_are_404_and_non_owners_are_403() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (ana, ana_token) = app.user(&admin_token, "ana").await;
    let (bob, bob_token) = app.user(&admin_token, "bob").await;
    let theirs = add_sender(&app, ana, &ana_token, "Ana", "smtp.a.test").await;
    add_sender(&app, bob, &bob_token, "Bob", "smtp.b.test").await;

    // Bob's own account path with Ana's sender id: the sender is not his.
    for (method, tail) in [
        (Method::PUT, ""),
        (Method::DELETE, ""),
        (Method::PUT, "/default"),
        (Method::POST, "/test"),
        (Method::POST, "/microsoft/connect"),
        (Method::DELETE, "/microsoft"),
    ] {
        let reply = app
            .send(
                method.clone(),
                &sender_path(bob, theirs, tail),
                Some(&bob_token),
                Some("en"),
                Some(sender_body("X", "smtp.x.test")),
            )
            .await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{method} {tail}");
        assert_eq!(reply.code(), "mail_sender.not_found", "{method} {tail}");
    }
    assert_eq!(senders(&app, ana, &ana_token).await.len(), 1);
    assert_eq!(senders(&app, ana, &ana_token).await[0]["name"], "Ana");

    // Bob on Ana's account: no grant, then a read-only grant. Neither manages.
    let grant = app
        .send(
            Method::POST,
            "/me/grants",
            Some(&ana_token),
            None,
            Some(json!({ "username": app.username("bob") })),
        )
        .await;
    assert!(grant.status.is_success(), "{:?}", grant.json());
    for (method, target) in [
        (Method::GET, list_path(ana)),
        (Method::POST, list_path(ana)),
        (Method::PUT, sender_path(ana, theirs, "")),
        (Method::DELETE, sender_path(ana, theirs, "")),
        (Method::PUT, sender_path(ana, theirs, "/default")),
        (Method::POST, sender_path(ana, theirs, "/test")),
    ] {
        let reply = app
            .send(
                method.clone(),
                &target,
                Some(&bob_token),
                None,
                Some(sender_body("X", "smtp.x.test")),
            )
            .await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{method} {target}");
    }
}

#[tokio::test]
async fn the_ssrf_guard_and_password_rules_apply_to_every_sender() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app, "ana").await;
    add_sender(&app, id, &token, "Uno", "smtp.1.test").await;
    app.resolver.set("smtp.internal.test", &["10.1.2.3"]);
    for host in ["127.0.0.1", "smtp.internal.test"] {
        let bad = app
            .send(
                Method::POST,
                &list_path(id),
                Some(&token),
                None,
                Some(sender_body("Dos", host)),
            )
            .await;
        assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY, "{host}");
        assert_eq!(bad.code(), "smtp.host_not_allowed");
    }
    let second = add_sender(&app, id, &token, "Dos", "smtp.2.test").await;
    // A second sender: changing its host needs its password typed again.
    let mut moved = sender_body("Dos", "smtp.moved.test");
    moved.as_object_mut().unwrap().remove("password");
    let reply = app
        .send(
            Method::PUT,
            &sender_path(id, second, ""),
            Some(&token),
            None,
            Some(moved),
        )
        .await;
    assert_eq!(reply.code(), "smtp.password_required");
    // And a host that turns internal later is refused when testing it.
    app.resolver.set("smtp.2.test", &["127.0.0.1"]);
    let test = app
        .send(
            Method::POST,
            &sender_path(id, second, "/test"),
            Some(&token),
            None,
            Some(json!({"to": "x@example.com"})),
        )
        .await;
    assert_eq!(test.code(), "smtp.host_not_allowed");
    assert_eq!(app.account_mailer.count(), 0);
}

// ---- recurring template link -------------------------------------------

#[tokio::test]
async fn a_template_only_accepts_a_sender_of_its_own_account() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let (other_id, other_token) = app.user(&s.admin_token, "other").await;
    let foreign = add_sender(&app, other_id, &other_token, "Ajeno", "smtp.o.test").await;
    let mine = add_sender(&app, s.id, &s.token, "Mío", "smtp.m.test").await;

    let mut payload = generated_body(s.client_id, "QSB");
    assert!(
        create_template(&app, &s, payload.clone()).await["sender_id"].is_null(),
        "omitted means the default"
    );
    payload["sender_id"] = json!(foreign);
    let denied = app
        .send(
            Method::POST,
            &recurring_base(&s),
            Some(&s.token),
            Some("en"),
            Some(payload.clone()),
        )
        .await;
    assert_eq!(denied.status, StatusCode::NOT_FOUND);
    assert_eq!(denied.code(), "mail_sender.not_found");
    payload["sender_id"] = json!(mine);
    assert_eq!(create_template(&app, &s, payload).await["sender_id"], mine);
}

// ---- sender resolution when emailing ------------------------------------

async fn host_built_last(app: &TestApp) -> String {
    app.factory
        .built
        .lock()
        .unwrap()
        .last()
        .expect("a mailer was built")
        .0
        .host
        .clone()
}

async fn emailed(app: &TestApp, s: &Setup, invoice_id: &Value, body: Option<Value>) -> Value {
    let reply = app
        .send(
            Method::POST,
            &format!("/accounts/{}/invoices/{invoice_id}/email", s.id),
            Some(&s.token),
            None,
            body,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

async fn generated_invoice(app: &TestApp, s: &Setup, template: &Value) -> Value {
    let reply = app
        .send(
            Method::POST,
            &format!("{}/{}/generate", recurring_base(s), template["id"]),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()["invoice"].clone()
}

#[tokio::test]
async fn the_sender_is_explicit_then_template_then_default_then_server_and_is_recorded() {
    let Some(app) = app().await else { return };
    let _guard = GENERATOR.lock().await;
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    app.bcv.answer(Ok(44.0));
    let (other_id, other_token) = app.user(&s.admin_token, "other").await;
    let foreign = add_sender(&app, other_id, &other_token, "Ajeno", "smtp.o.test").await;

    // No sender at all: the server's SMTP, nothing recorded.
    let hand_made = |number: &'static str| {
        let (app, s) = (&app, &s);
        async move {
            let reply = app
                .send(
                    Method::POST,
                    &format!("/accounts/{}/invoices", s.id),
                    Some(&s.token),
                    None,
                    Some(invoice_body(number, "2026-11-20", s.client_id)),
                )
                .await;
            assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
            reply.json()["id"].clone()
        }
    };
    let first = hand_made("000001").await;
    let sent = emailed(&app, &s, &first, None).await;
    assert!(sent["emailed_via"].is_null());
    assert_eq!(app.account_mailer.count(), 0);
    assert!(sent["emailed_at"].is_string());

    let default = add_sender(&app, s.id, &s.token, "Principal", "smtp.default.test").await;
    let template_sender = add_sender(&app, s.id, &s.token, "Plantilla", "smtp.tpl.test").await;
    let explicit = add_sender(&app, s.id, &s.token, "Elegido", "smtp.pick.test").await;
    let mut payload = generated_body(s.client_id, "QSC");
    payload["sender_id"] = json!(template_sender);
    let template = create_template(&app, &s, payload).await;

    // A hand-made invoice goes through the default sender.
    let second = hand_made("000002").await;
    let view = emailed(&app, &s, &second, Some(json!({}))).await;
    assert_eq!(host_built_last(&app).await, "smtp.default.test");
    assert_eq!(view["emailed_via"], "Principal");
    assert!(
        view["email_sender_id"].is_null(),
        "no template: the default"
    );

    // A generated invoice defaults to its template's sender...
    let third = generated_invoice(&app, &s, &template).await;
    assert_eq!(third["email_sender_id"], template_sender);
    assert!(third["emailed_via"].is_null());
    let view = emailed(&app, &s, &third["id"], None).await;
    assert_eq!(host_built_last(&app).await, "smtp.tpl.test");
    assert_eq!(view["emailed_via"], "Plantilla");

    // ...unless one is chosen in the request.
    let fourth = generated_invoice(&app, &s, &template).await;
    let view = emailed(
        &app,
        &s,
        &fourth["id"],
        Some(json!({"sender_id": explicit})),
    )
    .await;
    assert_eq!(host_built_last(&app).await, "smtp.pick.test");
    assert_eq!(view["emailed_via"], "Elegido");
    assert_eq!(
        view["email_sender_id"], template_sender,
        "the template's stays"
    );

    // A sender of another account is a 404 and nothing is sent or claimed.
    let fifth = hand_made("999999").await;
    let built = app.factory.built.lock().unwrap().len();
    let denied = app
        .send(
            Method::POST,
            &format!("/accounts/{}/invoices/{fifth}/email", s.id),
            Some(&s.token),
            Some("en"),
            Some(json!({"sender_id": foreign})),
        )
        .await;
    assert_eq!(denied.status, StatusCode::NOT_FOUND);
    assert_eq!(denied.code(), "mail_sender.not_found");
    assert_eq!(app.factory.built.lock().unwrap().len(), built);
    let malformed = app
        .send_with_headers(
            Method::POST,
            &format!("/accounts/{}/invoices/{fifth}/email", s.id),
            Some(&s.token),
            &[],
            Some("{nope"),
        )
        .await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);

    // The recorded sender survives in the invoice list; once the sender is
    // deleted the name is gone and nothing breaks.
    let deleted = app
        .send(
            Method::DELETE,
            &sender_path(s.id, explicit, ""),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let listed = invoices_of(&app, &s).await;
    let fourth_listed = listed.iter().find(|i| i["id"] == fourth["id"]).unwrap();
    assert!(fourth_listed["emailed_via"].is_null());
    assert!(fourth_listed["emailed_at"].is_string());
    let kept = listed.iter().find(|i| i["id"] == third["id"]).unwrap();
    assert_eq!(kept["emailed_via"], "Plantilla");
    let _ = default;
}

#[tokio::test]
async fn the_automatic_send_uses_the_template_sender_else_the_default() {
    let Some(app) = app().await else { return };
    let _guard = GENERATOR.lock().await;
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    app.bcv.answer(Ok(44.0));
    add_sender(&app, s.id, &s.token, "Principal", "smtp.default.test").await;
    let chosen = add_sender(&app, s.id, &s.token, "Plantilla", "smtp.tpl.test").await;

    let mut with_sender = generated_body(s.client_id, "QSD");
    with_sender["auto_send"] = json!(true);
    with_sender["sender_id"] = json!(chosen);
    let a = create_template(&app, &s, with_sender).await;
    let mut without = generated_body(s.client_id, "QSE");
    without["auto_send"] = json!(true);
    let b = create_template(&app, &s, without).await;
    for template in [&a, &b] {
        make_due(&app, template["id"].as_i64().unwrap()).await;
    }
    drain(&app).await;
    for template in [&a, &b] {
        let runs = runs_of(&app, &s, template["id"].as_i64().unwrap()).await;
        assert_eq!(runs[0]["email_status"], "sent", "{runs:?}");
    }
    let invoices = invoices_of(&app, &s).await;
    let via = |template: &Value| {
        invoices
            .iter()
            .find(|i| i["recurring_invoice_id"] == template["id"])
            .map(|i| i["emailed_via"].clone())
            .unwrap()
    };
    assert_eq!(via(&a), "Plantilla");
    assert_eq!(via(&b), "Principal");
    assert!(invoices.iter().all(|i| i["email_mode"] == "automatic"));
}

// ---- per-sender single flight --------------------------------------------

#[tokio::test]
async fn two_microsoft_senders_refresh_independently_and_once_each() {
    let Some((app, ms)) = microsoft_app().await else {
        return;
    };
    let (id, token) = owner(&app, "ana").await;
    let one = microsoft_sender(&app, id, &token, "Uno").await;
    let two = microsoft_sender(&app, id, &token, "Dos").await;
    for sender in [one, two] {
        super::smtp_microsoft::connect(&app, &ms, id, sender, &token).await;
        super::smtp_microsoft::expire_access_token(&app, sender).await;
    }
    let paths = [sender_path(id, one, "/test"), sender_path(id, two, "/test")];
    let mut sends = Vec::new();
    for target in &paths {
        for _ in 0..2 {
            sends.push(app.send(
                Method::POST,
                target,
                Some(&token),
                None,
                Some(json!({"to": "dest@example.com"})),
            ));
        }
    }
    for reply in futures_util::future::join_all(sends).await {
        assert_eq!(reply.status, StatusCode::NO_CONTENT, "{:?}", reply.json());
    }
    assert_eq!(
        ms.refresh_calls.load(std::sync::atomic::Ordering::SeqCst),
        2,
        "one refresh per sender"
    );
    // No token ever reaches a response.
    let text = app
        .send(Method::GET, &list_path(id), Some(&token), None, None)
        .await
        .json()
        .to_string();
    assert!(!text.contains("access-token") && !text.contains("refresh-token"));
}

// ---- data migration --------------------------------------------------------

const LAST_LEGACY_MIGRATION: i64 = 24;

struct Legacy {
    admin: PgPool,
    name: String,
}

async fn legacy_database() -> Option<(Legacy, PgPool)> {
    let url = std::env::var(super::support::TEST_DATABASE_URL).ok()?;
    let admin = connect(&url, 2).await.expect("test database");
    let name = format!("migration_{}", uuid::Uuid::new_v4().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&admin)
        .await
        .expect("create database");
    let (base, _) = url.rsplit_once('/').expect("database url");
    let pool = connect(&format!("{base}/{name}"), 4)
        .await
        .expect("fresh database");
    MIGRATOR
        .run_to(LAST_LEGACY_MIGRATION, &pool)
        .await
        .expect("migrations up to the single-SMTP schema");
    Some((Legacy { admin, name }, pool))
}

async fn drop_legacy(legacy: Legacy, pool: PgPool) {
    pool.close().await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {} WITH (FORCE)",
        legacy.name
    )))
    .execute(&legacy.admin)
    .await
    .expect("drop database");
}

async fn legacy_user(pool: &PgPool, name: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO users (username, display_name, password_hash, role) \
         VALUES ($1, $1, 'x', 'user') RETURNING id",
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap()
}

const COLUMNS: [&str; 15] = [
    "host",
    "port",
    "tls",
    "username",
    "password_sealed",
    "from_email",
    "from_name",
    "enabled",
    "auth_method",
    "oauth_refresh_sealed",
    "oauth_access_sealed",
    "oauth_access_expires_at",
    "oauth_email",
    "oauth_status",
    "account_id",
];

fn message() -> EmailMessage {
    EmailMessage {
        to: "client@example.com".into(),
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: "s".into(),
        body: "b".into(),
        attachments: Vec::new(),
    }
}

#[tokio::test]
async fn existing_smtp_settings_become_the_default_sender_untouched_and_keep_working() {
    let Some((legacy, pool)) = legacy_database().await else {
        eprintln!("skipping the migration test: TEST_DATABASE_URL is not set");
        return;
    };
    let cipher = SecretCipher::new(Some(MFA_KEY));
    let sealed_password = cipher.seal(b"legacy-password").unwrap();
    let refresh = cipher.seal(b"refresh-legacy").unwrap();
    let access = cipher.seal(b"access-legacy").unwrap();
    let password_account = legacy_user(&pool, "pw-account").await;
    let microsoft_account = legacy_user(&pool, "ms-account").await;
    let bare_account = legacy_user(&pool, "no-smtp").await;
    sqlx::query(
        "INSERT INTO account_smtp (account_id, host, port, tls, username, password_sealed, \
         from_email, from_name, enabled) VALUES ($1, 'smtp.legacy.test', 465, 'tls', 'ana', $2, \
         'ana@legacy.test', 'Ana Legacy', TRUE)",
    )
    .bind(password_account)
    .bind(&sealed_password)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO account_smtp (account_id, host, port, tls, username, from_email, from_name, \
         enabled, auth_method, oauth_refresh_sealed, oauth_access_sealed, \
         oauth_access_expires_at, oauth_email, oauth_status) VALUES ($1, 'smtp-mail.outlook.com', \
         587, 'starttls', 'bea@outlook.com', 'bea@outlook.com', 'Bea', TRUE, 'microsoft', $2, $3, \
         now() + interval '1 hour', 'bea@outlook.com', 'connected')",
    )
    .bind(microsoft_account)
    .bind(&refresh)
    .bind(&access)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO smtp_oauth_sessions (id, account_id, user_id, device_code_sealed, \
         expires_at, interval_seconds, next_poll_at, created_at) \
         VALUES ('pending-session', $1, $1, $2, now() + interval '10 minutes', 5, now(), now())",
    )
    .bind(microsoft_account)
    .bind(&sealed_password)
    .execute(&pool)
    .await
    .unwrap();
    let legacy_rows = sqlx::query(
        "SELECT host, port, tls, username, password_sealed, from_email, from_name, enabled, \
         auth_method, oauth_refresh_sealed, oauth_access_sealed, oauth_access_expires_at, \
         oauth_email, oauth_status, account_id FROM account_smtp ORDER BY account_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(legacy_rows.len(), 2);

    // Migrate and build the services on the migrated database.
    let ms = FakeMs::new();
    let app = app_on_pool(pool.clone(), AppOptions::default(), ms.clone()).await;

    let migrated = sqlx::query(
        "SELECT host, port, tls, username, password_sealed, from_email, from_name, enabled, \
         auth_method, oauth_refresh_sealed, oauth_access_sealed, oauth_access_expires_at, \
         oauth_email, oauth_status, account_id, name, is_default FROM mail_senders \
         ORDER BY account_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(migrated.len(), 2, "one sender per configured account");
    for (old, new) in legacy_rows.iter().zip(&migrated) {
        for column in COLUMNS {
            // Compare through the text form so every column type is covered.
            let text = |row: &sqlx::postgres::PgRow| {
                row.try_get_raw(column)
                    .unwrap()
                    .as_bytes()
                    .map(<[u8]>::to_vec)
                    .ok()
            };
            assert_eq!(text(old), text(new), "column {column}");
        }
        assert_eq!(new.get::<String, _>("name"), "Principal");
        assert!(new.get::<bool, _>("is_default"));
    }
    // The old table is left in place, untouched.
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM account_smtp")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kept, 2);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM mail_senders WHERE account_id = $1")
            .bind(bare_account)
            .fetch_one(&pool)
            .await
            .unwrap(),
        0,
        "accounts without settings get no sender"
    );
    // Pending device sessions are transient and are discarded.
    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM smtp_oauth_sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name FROM information_schema.columns \
         WHERE table_name IN ('recurring_invoices', 'invoices') \
         AND column_name IN ('sender_id', 'emailed_sender_id')",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(columns.len(), 2);

    // The copied sealed password still opens and is what the mailer gets.
    let used = app
        .services
        .smtp
        .deliver(password_account, None, message())
        .await
        .unwrap();
    assert!(used.is_some());
    {
        let built = app.factory.built.lock().unwrap();
        let (smtp, password) = built.last().unwrap();
        assert_eq!(smtp.host, "smtp.legacy.test");
        assert_eq!(password.as_deref(), Some("legacy-password"));
    }
    // The copied Microsoft sender sends without connecting again: the stored
    // access token is used as is, then a refresh uses the stored refresh token.
    app.services
        .smtp
        .deliver(microsoft_account, None, message())
        .await
        .unwrap();
    {
        let built = app.factory.built.lock().unwrap();
        assert_eq!(built.last().unwrap().1.as_deref(), Some("access-legacy"));
    }
    assert_eq!(ms.poll_calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert_eq!(
        ms.refresh_calls.load(std::sync::atomic::Ordering::SeqCst),
        0
    );
    sqlx::query("UPDATE mail_senders SET oauth_access_expires_at = now() WHERE account_id = $1")
        .bind(microsoft_account)
        .execute(&pool)
        .await
        .unwrap();
    app.services
        .smtp
        .deliver(microsoft_account, None, message())
        .await
        .unwrap();
    assert_eq!(
        ms.refresh_calls.load(std::sync::atomic::Ordering::SeqCst),
        1
    );
    app.cleanup().await;
    drop_legacy(legacy, pool).await;
}
