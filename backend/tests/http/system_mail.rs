//! The server's outgoing mail configured by an administrator: the settings
//! endpoints, the once-only environment seed, the hot reload of the runtime
//! mailer and the invoice fallback to it.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::Row;

use facturas_backend::domain::smtp::AccountSmtpInput;

use super::support::{AppOptions, SYSTEM_MAIL, TestApp, app_with};
use crate::{client_body, invoice_body, owner_with_client};

const SETTINGS: &str = "/admin/mail/settings";
const TEST: &str = "/admin/mail/test";

fn options() -> AppOptions {
    AppOptions {
        system_mailer: true,
        ..AppOptions::default()
    }
}

fn settings(host: &str) -> Value {
    json!({
        "host": host, "port": 587, "tls": "starttls", "username": "mailer@example.com",
        "password": "secret", "from_email": "noreply@example.com", "from_name": "Facturas",
        "enabled": true
    })
}

async fn reset(app: &TestApp) {
    sqlx::query("DELETE FROM system_mail_settings")
        .execute(&app.pool)
        .await
        .unwrap();
    app.services.system_mail.seed_and_load(None).await.unwrap();
}

async fn put(app: &TestApp, token: &str, body: Value) -> super::support::Reply {
    app.send(Method::PUT, SETTINGS, Some(token), None, Some(body))
        .await
}

async fn stored_password(app: &TestApp) -> Option<Vec<u8>> {
    sqlx::query("SELECT password_sealed FROM system_mail_settings")
        .fetch_one(&app.pool)
        .await
        .unwrap()
        .get("password_sealed")
}

/// A verification email goes out through the server mailer.
async fn send_verification(app: &TestApp, token: &str) -> super::support::Reply {
    app.send(
        Method::PUT,
        "/me/email",
        Some(token),
        None,
        Some(json!({ "email": format!("a{}@example.com", app.prefix) })),
    )
    .await
}

fn env_input(host: &str) -> AccountSmtpInput {
    AccountSmtpInput {
        host: host.into(),
        port: 465,
        tls: "tls".into(),
        username: "env-user".into(),
        password: Some("env-secret".into()),
        from_email: "env@example.com".into(),
        from_name: "Env".into(),
        enabled: true,
    }
}

#[tokio::test]
async fn the_environment_seeds_an_empty_table_once() {
    let _guard = SYSTEM_MAIL.lock().await;
    let Some(app) = app_with(options()).await else {
        return;
    };
    reset(&app).await;
    assert!(!app.services.system_mail.available());
    let outcome = app
        .services
        .system_mail
        .seed_and_load(Some(&env_input("smtp.env.example")))
        .await
        .unwrap();
    assert_eq!(
        outcome,
        facturas_backend::application::system_mail::SeedOutcome::Seeded
    );
    let sealed = stored_password(&app).await.expect("sealed password");
    assert!(!String::from_utf8_lossy(&sealed).contains("env-secret"));
    assert!(app.services.system_mail.available());
    let row =
        sqlx::query("SELECT host, port, tls, from_email, from_name FROM system_mail_settings")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(row.get::<String, _>("host"), "smtp.env.example");
    assert_eq!(row.get::<i32, _>("port"), 465);
    assert_eq!(row.get::<String, _>("tls"), "tls");
    assert_eq!(row.get::<String, _>("from_email"), "env@example.com");
    // A row exists: the environment is ignored.
    let again = app
        .services
        .system_mail
        .seed_and_load(Some(&env_input("other.env.example")))
        .await
        .unwrap();
    assert_eq!(
        again,
        facturas_backend::application::system_mail::SeedOutcome::RowExists
    );
    let host: String = sqlx::query_scalar("SELECT host FROM system_mail_settings")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(host, "smtp.env.example");
    reset(&app).await;
    app.cleanup().await;
}

#[tokio::test]
async fn without_an_encryption_key_nothing_is_seeded() {
    let _guard = SYSTEM_MAIL.lock().await;
    let Some(app) = app_with(AppOptions {
        mfa_key: false,
        ..options()
    })
    .await
    else {
        return;
    };
    reset(&app).await;
    let outcome = app
        .services
        .system_mail
        .seed_and_load(Some(&env_input("smtp.env.example")))
        .await
        .unwrap();
    assert_eq!(
        outcome,
        facturas_backend::application::system_mail::SeedOutcome::KeyMissing
    );
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM system_mail_settings")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    app.cleanup().await;
}

#[tokio::test]
async fn the_settings_never_leak_the_password_and_keep_or_clear_it() {
    let _guard = SYSTEM_MAIL.lock().await;
    let Some(app) = app_with(AppOptions {
        allow_private_smtp_hosts: false,
        ..options()
    })
    .await
    else {
        return;
    };
    reset(&app).await;
    let (admin, token) = app.admin().await;
    let empty = app
        .send(Method::GET, SETTINGS, Some(&token), None, None)
        .await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.json()["configured"], false);
    assert_eq!(empty.json()["password_set"], false);

    let saved = put(&app, &token, settings("smtp.example.com")).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    let body = saved.json();
    assert_eq!(body["configured"], true);
    assert_eq!(body["password_set"], true);
    assert_eq!(body["updated_by"], admin.id);
    assert!(body.get("password").is_none());
    assert!(!saved.text().contains("secret"));
    let read = app
        .send(Method::GET, SETTINGS, Some(&token), None, None)
        .await;
    assert!(!read.text().contains("secret"));
    assert_eq!(read.json()["host"], "smtp.example.com");
    let sealed = stored_password(&app).await.expect("sealed");

    // Omitted or empty password keeps the stored one.
    for password in [None, Some("")] {
        let mut body = settings("smtp.example.com");
        body["from_name"] = json!("Renamed");
        match password {
            Some(value) => body["password"] = json!(value),
            None => {
                body.as_object_mut().unwrap().remove("password");
            }
        }
        let kept = put(&app, &token, body).await;
        assert_eq!(kept.status, StatusCode::OK, "{:?}", kept.json());
        assert_eq!(kept.json()["password_set"], true);
        assert_eq!(kept.json()["from_name"], "Renamed");
        assert_eq!(stored_password(&app).await.unwrap(), sealed);
    }

    // The password cannot follow a new server without being typed again.
    let mut moved = settings("other.example.com");
    moved.as_object_mut().unwrap().remove("password");
    let refused = put(&app, &token, moved).await;
    assert_eq!(refused.code(), "smtp.password_required");

    // Explicit clear.
    let mut cleared = settings("smtp.example.com");
    cleared.as_object_mut().unwrap().remove("password");
    cleared["clear_password"] = json!(true);
    let reply = put(&app, &token, cleared).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["password_set"], false);
    assert!(stored_password(&app).await.is_none());
    reset(&app).await;
    app.cleanup().await;
}

#[tokio::test]
async fn invalid_settings_and_private_hosts_are_refused() {
    let _guard = SYSTEM_MAIL.lock().await;
    let Some(app) = app_with(options()).await else {
        return;
    };
    reset(&app).await;
    let (_, token) = app.admin().await;
    let code = |change: fn(&mut Value)| {
        let mut body = settings("smtp.example.com");
        change(&mut body);
        body
    };
    for (body, expected) in [
        (code(|b| b["host"] = json!(" ")), "smtp.host_required"),
        (code(|b| b["port"] = json!(0)), "smtp.port_invalid"),
        (code(|b| b["tls"] = json!("ssl")), "smtp.tls_invalid"),
        (
            code(|b| b["from_email"] = json!("nope")),
            "smtp.from_invalid",
        ),
        (
            code(|b| b["host"] = json!("10.0.0.5")),
            "smtp.host_not_allowed",
        ),
        (
            code(|b| b["host"] = json!("127.0.0.1")),
            "smtp.host_not_allowed",
        ),
    ] {
        let reply = put(&app, &token, body).await;
        assert!(reply.status.is_client_error(), "{expected}");
        assert_eq!(reply.code(), expected);
    }
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM system_mail_settings")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    app.cleanup().await;

    let Some(permissive) = app_with(AppOptions {
        allow_private_smtp_hosts: true,
        ..options()
    })
    .await
    else {
        return;
    };
    let (_, token) = permissive.admin().await;
    let reply = put(&permissive, &token, settings("10.0.0.5")).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reset(&permissive).await;
    permissive.cleanup().await;
}

#[tokio::test]
async fn only_administrators_reach_the_endpoints() {
    let _guard = SYSTEM_MAIL.lock().await;
    let Some(app) = app_with(options()).await else {
        return;
    };
    reset(&app).await;
    let (_, admin_token) = app.admin().await;
    let (_, granted_token) = app.admin_granted_user("granted").await;
    let (_, user_token) = app.user(&admin_token, "plain").await;
    for (method, path, body) in [
        (Method::GET, SETTINGS, None),
        (Method::PUT, SETTINGS, Some(settings("smtp.example.com"))),
        (Method::POST, TEST, Some(json!({ "to": "x@example.com" }))),
    ] {
        let denied = app
            .send(method.clone(), path, Some(&user_token), None, body.clone())
            .await;
        assert_eq!(denied.status, StatusCode::FORBIDDEN, "{path}");
        let anonymous = app.send(method, path, None, None, body).await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED, "{path}");
    }
    for token in [&admin_token, &granted_token] {
        let reply = app
            .send(Method::GET, SETTINGS, Some(token), None, None)
            .await;
        assert_eq!(reply.status, StatusCode::OK);
        let saved = put(&app, token, settings("smtp.example.com")).await;
        assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    }
    reset(&app).await;
    app.cleanup().await;
}

#[tokio::test]
async fn a_test_email_uses_the_submitted_or_the_saved_settings() {
    let _guard = SYSTEM_MAIL.lock().await;
    let Some(app) = app_with(options()).await else {
        return;
    };
    reset(&app).await;
    let (_, token) = app.admin().await;
    let nothing = app
        .send(
            Method::POST,
            TEST,
            Some(&token),
            None,
            Some(json!({ "to": "dest@example.com" })),
        )
        .await;
    assert_eq!(nothing.code(), "smtp.not_configured");

    // Submitted settings are tried without being saved.
    let tried = app
        .send(
            Method::POST,
            TEST,
            Some(&token),
            None,
            Some(json!({ "to": "dest@example.com", "settings": settings("try.example.com") })),
        )
        .await;
    assert_eq!(tried.status, StatusCode::NO_CONTENT, "{:?}", tried.json());
    assert_eq!(app.account_mailer.last().to, "dest@example.com");
    let built = app.factory.built.lock().unwrap().last().cloned().unwrap();
    assert_eq!(built.0.host, "try.example.com");
    assert_eq!(built.1.as_deref(), Some("secret"));
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM system_mail_settings")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);

    // Saved, disabled settings are tested too, with the stored password.
    let mut saved = settings("saved.example.com");
    saved["enabled"] = json!(false);
    assert_eq!(put(&app, &token, saved).await.status, StatusCode::OK);
    let mut keep = settings("saved.example.com");
    keep.as_object_mut().unwrap().remove("password");
    keep["enabled"] = json!(false);
    let stored = app
        .send(
            Method::POST,
            TEST,
            Some(&token),
            None,
            Some(json!({ "to": "dest@example.com", "settings": keep })),
        )
        .await;
    assert_eq!(stored.status, StatusCode::NO_CONTENT, "{:?}", stored.json());
    let built = app.factory.built.lock().unwrap().last().cloned().unwrap();
    assert_eq!(built.1.as_deref(), Some("secret"));
    let plain = app
        .send(
            Method::POST,
            TEST,
            Some(&token),
            None,
            Some(json!({ "to": "dest@example.com" })),
        )
        .await;
    assert_eq!(plain.status, StatusCode::NO_CONTENT);

    app.account_mailer.fail_with("535 bad password secret");
    let failed = app
        .send(
            Method::POST,
            TEST,
            Some(&token),
            None,
            Some(json!({ "to": "dest@example.com" })),
        )
        .await;
    assert_eq!(failed.code(), "smtp.test_failed");
    assert!(!failed.text().contains("secret"));
    app.account_mailer.recover();
    let invalid = app
        .send(
            Method::POST,
            TEST,
            Some(&token),
            None,
            Some(json!({ "to": "nope" })),
        )
        .await;
    assert!(invalid.status.is_client_error());
    reset(&app).await;
    app.cleanup().await;
}

#[tokio::test]
async fn saving_reloads_the_mailer_without_a_restart() {
    let _guard = SYSTEM_MAIL.lock().await;
    let Some(app) = app_with(options()).await else {
        return;
    };
    reset(&app).await;
    let (_, admin_token) = app.admin().await;
    let (_, user_token) = app.user(&admin_token, "ana").await;
    let off = send_verification(&app, &user_token).await;
    assert_eq!(off.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(off.code(), "mfa.email_unavailable");

    assert_eq!(
        put(&app, &admin_token, settings("first.example.com"))
            .await
            .status,
        StatusCode::OK
    );
    let on = send_verification(&app, &user_token).await;
    assert!(on.status.is_success(), "{:?}", on.json());
    assert_eq!(app.account_mailer.count(), 1);
    let built = app.factory.built.lock().unwrap().last().cloned().unwrap();
    assert_eq!(built.0.host, "first.example.com");
    assert_eq!(built.1.as_deref(), Some("secret"));

    let mut second = settings("second.example.com");
    second["password"] = json!("second-secret");
    assert_eq!(put(&app, &admin_token, second).await.status, StatusCode::OK);
    let moved = send_verification(&app, &user_token).await;
    assert!(moved.status.is_success(), "{:?}", moved.json());
    let built = app.factory.built.lock().unwrap().last().cloned().unwrap();
    assert_eq!(built.0.host, "second.example.com");
    assert_eq!(built.1.as_deref(), Some("second-secret"));

    let mut disabled = settings("second.example.com");
    disabled["enabled"] = json!(false);
    assert_eq!(
        put(&app, &admin_token, disabled).await.status,
        StatusCode::OK
    );
    let blocked = send_verification(&app, &user_token).await;
    assert_eq!(blocked.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(blocked.code(), "mfa.email_unavailable");
    reset(&app).await;
    app.cleanup().await;
}

#[tokio::test]
async fn the_invoice_fallback_uses_the_system_mailer() {
    let _guard = SYSTEM_MAIL.lock().await;
    let Some(app) = app_with(options()).await else {
        return;
    };
    reset(&app).await;
    let (_, admin_token) = app.admin().await;
    let (id, token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let mut client = client_body("Acme", "j-123");
    client["billing_email"] = json!("billing@acme.test");
    let updated = app
        .send(
            Method::PUT,
            &format!("/accounts/{id}/clients/{client_id}"),
            Some(&token),
            None,
            Some(client),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK);
    let invoice = app
        .send(
            Method::POST,
            &format!("/accounts/{id}/invoices"),
            Some(&token),
            None,
            Some(invoice_body("000001", "2026-11-20", client_id)),
        )
        .await
        .json();
    let path = format!("/accounts/{id}/invoices/{}/email", invoice["id"]);
    let unconfigured = app
        .send(Method::POST, &path, Some(&token), None, None)
        .await;
    assert_eq!(unconfigured.code(), "smtp.not_configured");

    assert_eq!(
        put(&app, &admin_token, settings("system.example.com"))
            .await
            .status,
        StatusCode::OK
    );
    let sent = app
        .send(Method::POST, &path, Some(&token), None, None)
        .await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    assert_eq!(app.account_mailer.last().to, "billing@acme.test");
    let built = app.factory.built.lock().unwrap().last().cloned().unwrap();
    assert_eq!(built.0.host, "system.example.com");
    reset(&app).await;
    app.cleanup().await;
}

#[tokio::test]
async fn saving_credentials_without_tls_is_refused_but_testing_and_open_relays_work() {
    let _guard = SYSTEM_MAIL.lock().await;
    let Some(app) = app_with(options()).await else {
        return;
    };
    reset(&app).await;
    let (_, token) = app.admin().await;
    let mut clear = settings("smtp.example.com");
    clear["tls"] = json!("none");
    clear["port"] = json!(25);
    let refused = put(&app, &token, clear.clone()).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.code(), "smtp.credentials_require_tls");
    let raw = String::from_utf8_lossy(&refused.bytes);
    assert!(!raw.contains("secret") && !raw.contains("mailer@example.com"));
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM system_mail_settings")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    // Trying settings without saving them is not a save.
    let tried = app
        .send(
            Method::POST,
            TEST,
            Some(&token),
            None,
            Some(json!({ "to": "dest@example.com", "settings": clear })),
        )
        .await;
    assert_eq!(tried.status, StatusCode::NO_CONTENT);
    // No credentials is accepted, and so is TLS with them.
    let mut open = settings("smtp.example.com");
    open["tls"] = json!("none");
    open["username"] = json!("");
    open["password"] = json!("");
    assert_eq!(put(&app, &token, open).await.status, StatusCode::OK);
    assert_eq!(
        put(&app, &token, settings("smtp.example.com")).await.status,
        StatusCode::OK
    );
    reset(&app).await;
    app.cleanup().await;
}

#[tokio::test]
async fn system_mail_stored_with_credentials_and_no_tls_keeps_working_until_saved_again() {
    let _guard = SYSTEM_MAIL.lock().await;
    let Some(app) = app_with(options()).await else {
        return;
    };
    reset(&app).await;
    let (_, token) = app.admin().await;
    assert_eq!(
        put(&app, &token, settings("smtp.example.com")).await.status,
        StatusCode::OK
    );
    // The row as it was stored before the rule existed.
    sqlx::query("UPDATE system_mail_settings SET tls = 'none', port = 25")
        .execute(&app.pool)
        .await
        .unwrap();
    let sent = app
        .send(
            Method::POST,
            TEST,
            Some(&token),
            None,
            Some(json!({ "to": "dest@example.com" })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::NO_CONTENT, "{:?}", sent.json());
    let mut same = settings("smtp.example.com");
    same["tls"] = json!("none");
    same["port"] = json!(25);
    let refused = put(&app, &token, same).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.code(), "smtp.credentials_require_tls");
    let mut fixed = settings("smtp.example.com");
    fixed.as_object_mut().unwrap().remove("password");
    let ok = put(&app, &token, fixed).await;
    assert_eq!(ok.status, StatusCode::OK, "{:?}", ok.json());
    assert_eq!(ok.json()["password_set"], true);
    assert!(stored_password(&app).await.is_some());
    reset(&app).await;
    app.cleanup().await;
}
