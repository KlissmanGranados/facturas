use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::Row;

use super::support::{AppOptions, Reply, TestApp, app, app_with};

const PASSWORD_PLAIN: &str = "app-password-1234";

fn body(password: Option<&str>) -> Value {
    let mut value = json!({
        "host": "smtp.example.com", "port": 587, "tls": "starttls",
        "username": "ana@example.com", "from_email": "ana@example.com",
        "from_name": "Ana", "enabled": true
    });
    if let Some(password) = password {
        value["password"] = json!(password);
    }
    value
}

async fn owner(app: &TestApp) -> (i64, String) {
    let (_, admin_token) = app.admin().await;
    app.user(&admin_token, "ana").await
}

fn path(id: i64) -> String {
    format!("/accounts/{id}/mail-senders")
}

/// The first sender of the account (the one these tests configure).
async fn first(app: &TestApp, id: i64, token: &str) -> Option<Value> {
    let list = app
        .send(Method::GET, &path(id), Some(token), None, None)
        .await;
    assert_eq!(list.status, StatusCode::OK, "{:?}", list.json());
    list.json()["senders"].as_array()?.first().cloned()
}

/// The first sender as JSON, read like the old single settings reply.
struct Config(Value);

impl Config {
    fn json(&self) -> &Value {
        &self.0
    }
}

/// Creates the account's sender on the first call and updates it after.
async fn put(app: &TestApp, id: i64, token: &str, mut body: Value) -> Reply {
    body["name"] = json!("Principal");
    let mut reply = match first(app, id, token).await {
        Some(sender) => {
            let target = format!("{}/{}", path(id), sender["id"]);
            app.send(Method::PUT, &target, Some(token), None, Some(body))
                .await
        }
        None => {
            app.send(Method::POST, &path(id), Some(token), None, Some(body))
                .await
        }
    };
    // A first save is a creation; the settings tests only care that it saved.
    if reply.status == StatusCode::CREATED {
        reply.status = StatusCode::OK;
    }
    reply
}

async fn sender_path(app: &TestApp, id: i64, token: &str) -> String {
    let sender = first(app, id, token).await.expect("a sender");
    format!("{}/{}", path(id), sender["id"])
}

async fn stored_password(app: &TestApp, id: i64) -> Option<Vec<u8>> {
    sqlx::query("SELECT password_sealed FROM mail_senders WHERE account_id = $1")
        .bind(id)
        .fetch_optional(&app.pool)
        .await
        .unwrap()
        .and_then(|row| row.get("password_sealed"))
}

#[tokio::test]
async fn listing_without_senders_is_empty() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    let reply = app
        .send(Method::GET, &path(id), Some(&token), None, None)
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json()["senders"], json!([]));
    assert_eq!(reply.json()["microsoft_available"], false);
}

#[tokio::test]
async fn the_password_is_stored_sealed_and_never_returned() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    let saved = put(&app, id, &token, body(Some(PASSWORD_PLAIN))).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    assert_eq!(saved.json()["password_set"], true);
    assert!(saved.json().get("password").is_none());
    assert!(!String::from_utf8_lossy(&saved.bytes).contains(PASSWORD_PLAIN));
    let get = Config(first(&app, id, &token).await.unwrap_or(json!({
        "enabled": false, "password_set": false
    })));
    assert!(get.json().get("password").is_none());
    assert_eq!(get.json()["password_set"], true);
    assert!(!get.json().to_string().contains(PASSWORD_PLAIN));
    let sealed = stored_password(&app, id).await.expect("a sealed password");
    assert!(!String::from_utf8_lossy(&sealed).contains(PASSWORD_PLAIN));
}

#[tokio::test]
async fn an_empty_or_omitted_password_keeps_the_stored_one() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    put(&app, id, &token, body(Some(PASSWORD_PLAIN))).await;
    let before = stored_password(&app, id).await;
    for password in [None, Some("")] {
        let mut change = body(password);
        change["from_name"] = json!("Ana Maria");
        let saved = put(&app, id, &token, change).await;
        assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
        assert_eq!(saved.json()["from_name"], "Ana Maria");
        assert_eq!(saved.json()["password_set"], true);
        assert_eq!(stored_password(&app, id).await, before);
    }
}

#[tokio::test]
async fn saving_a_password_without_an_encryption_key_fails_and_stores_nothing() {
    let Some(app) = app_with(AppOptions {
        mfa_key: false,
        ..AppOptions::default()
    })
    .await
    else {
        return;
    };
    let (id, token) = owner(&app).await;
    let saved = put(&app, id, &token, body(Some(PASSWORD_PLAIN))).await;
    assert_eq!(saved.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(saved.code(), "smtp.secret_key_missing");
    let get = Config(first(&app, id, &token).await.unwrap_or(json!({
        "enabled": false, "password_set": false
    })));
    assert_eq!(get.json()["password_set"], false);
    // Without a password the settings still save.
    let ok = put(&app, id, &token, body(None)).await;
    assert_eq!(ok.status, StatusCode::OK);
}

#[tokio::test]
async fn invalid_settings_are_rejected_with_their_codes() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    for (field, value, code) in [
        ("host", json!(" "), "smtp.host_required"),
        ("port", json!(0), "smtp.port_invalid"),
        ("port", json!(70000), "smtp.port_invalid"),
        ("tls", json!("ssl"), "smtp.tls_invalid"),
        ("from_email", json!("nope"), "smtp.from_invalid"),
    ] {
        let mut bad = body(None);
        bad[field] = value;
        let reply = put(&app, id, &token, bad).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{field}");
        assert_eq!(reply.code(), code);
    }
}

#[tokio::test]
async fn only_the_owner_can_read_or_write() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (id, token) = app.user(&admin_token, "ana").await;
    let (_, other_token) = app.user(&admin_token, "bob").await;
    put(&app, id, &token, body(None)).await;
    // No grant at all.
    let denied = app
        .send(Method::GET, &path(id), Some(&other_token), None, None)
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    // A read-only grant still cannot see or change the settings.
    let grant = app
        .send(
            Method::POST,
            "/me/grants",
            Some(&token),
            None,
            Some(json!({ "username": app.username("bob") })),
        )
        .await;
    assert!(grant.status.is_success(), "{:?}", grant.json());
    let sender = sender_path(&app, id, &token).await;
    for (method, target, payload) in [
        (Method::GET, path(id), json!({})),
        (Method::POST, path(id), body(Some(PASSWORD_PLAIN))),
        (Method::PUT, sender.clone(), body(Some(PASSWORD_PLAIN))),
        (Method::DELETE, sender.clone(), json!({})),
        (Method::PUT, format!("{sender}/default"), json!({})),
        (Method::POST, format!("{sender}/test"), json!({})),
        (
            Method::POST,
            format!("{sender}/microsoft/connect"),
            json!({}),
        ),
        (Method::DELETE, format!("{sender}/microsoft"), json!({})),
    ] {
        let reply = app
            .send(
                method.clone(),
                &target,
                Some(&other_token),
                None,
                Some(payload),
            )
            .await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{method} {target}");
    }
    let unchanged = Config(first(&app, id, &token).await.unwrap());
    assert_eq!(unchanged.json()["host"], "smtp.example.com");
    assert_eq!(unchanged.json()["password_set"], false);
}

#[tokio::test]
async fn delete_removes_the_settings_and_the_password() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    put(&app, id, &token, body(Some(PASSWORD_PLAIN))).await;
    let sender = sender_path(&app, id, &token).await;
    let deleted = app
        .send(Method::DELETE, &sender, Some(&token), None, None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert_eq!(stored_password(&app, id).await, None);
    let get = Config(first(&app, id, &token).await.unwrap_or(json!({
        "enabled": false, "password_set": false
    })));
    assert_eq!(get.json()["enabled"], false);
    assert_eq!(get.json()["password_set"], false);
}

#[tokio::test]
async fn the_test_email_goes_through_the_account_smtp_not_the_server_one() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    let none = app
        .send(
            Method::POST,
            &format!("{}/999999/test", path(id)),
            Some(&token),
            None,
            Some(json!({ "to": "x@example.com" })),
        )
        .await;
    assert_eq!(none.status, StatusCode::NOT_FOUND);
    assert_eq!(none.code(), "mail_sender.not_found");
    put(&app, id, &token, body(Some(PASSWORD_PLAIN))).await;
    let test_path = format!("{}/test", sender_path(&app, id, &token).await);
    let sent = app
        .send(
            Method::POST,
            &test_path,
            Some(&token),
            None,
            Some(json!({ "to": "Dest@Example.com" })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::NO_CONTENT, "{:?}", sent.json());
    assert_eq!(app.account_mailer.count(), 1);
    assert_eq!(app.account_mailer.last().to, "dest@example.com");
    assert_eq!(app.mailer.count(), 0, "the server mailer is not used");
    let built = app.factory.built.lock().unwrap().clone();
    assert_eq!(built.last().unwrap().1.as_deref(), Some(PASSWORD_PLAIN));
}

#[tokio::test]
async fn a_failing_smtp_returns_a_typed_error_without_the_password() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    put(&app, id, &token, body(Some(PASSWORD_PLAIN))).await;
    app.account_mailer
        .fail_with(&format!("535 bad credentials for {PASSWORD_PLAIN}"));
    let reply = app
        .send(
            Method::POST,
            &format!("{}/test", sender_path(&app, id, &token).await),
            Some(&token),
            None,
            Some(json!({ "to": "x@example.com" })),
        )
        .await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.code(), "smtp.test_failed");
    assert!(reply.message().contains("535 bad credentials"));
    assert!(!String::from_utf8_lossy(&reply.bytes).contains(PASSWORD_PLAIN));
}

#[tokio::test]
async fn delivery_prefers_the_enabled_default_sender_over_the_server_one() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    let smtp = &app.services.smtp;
    let message = || facturas_backend::application::ports::EmailMessage {
        to: "x@example.com".into(),
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: "s".into(),
        body: "b".into(),
        attachments: Vec::new(),
    };
    // Nothing configured: the server mailer.
    assert_eq!(smtp.deliver(id, None, message()).await.unwrap(), None);
    assert!(app.factory.built.lock().unwrap().is_empty());
    // Saved but disabled: still the server mailer.
    let mut disabled = body(Some(PASSWORD_PLAIN));
    disabled["enabled"] = json!(false);
    put(&app, id, &token, disabled).await;
    assert_eq!(smtp.deliver(id, None, message()).await.unwrap(), None);
    assert!(app.factory.built.lock().unwrap().is_empty());
    // Enabled: the sender is built with its decrypted password.
    put(&app, id, &token, body(None)).await;
    let used = smtp.deliver(id, None, message()).await.unwrap();
    assert!(used.is_some());
    let built = app.factory.built.lock().unwrap().clone();
    assert_eq!(built.len(), 1);
    assert_eq!(built[0].1.as_deref(), Some(PASSWORD_PLAIN));
}

#[tokio::test]
async fn system_mail_keeps_using_the_server_smtp() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    put(&app, id, &token, body(Some(PASSWORD_PLAIN))).await;
    let reply = app
        .send(
            Method::PUT,
            "/me/email",
            Some(&token),
            None,
            Some(json!({ "email": format!("a{}@example.com", app.prefix) })),
        )
        .await;
    assert!(reply.status.is_success(), "{:?}", reply.json());
    assert_eq!(
        app.mailer.count(),
        1,
        "the verification code uses the env SMTP"
    );
    assert_eq!(app.account_mailer.count(), 0);
}

#[tokio::test]
async fn changing_the_host_or_username_without_a_password_is_422_and_saves_nothing() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    put(&app, id, &token, body(Some(PASSWORD_PLAIN))).await;
    let before = stored_password(&app, id).await;
    for (field, value) in [("host", "smtp.other.com"), ("username", "bob@example.com")] {
        for password in [None, Some("")] {
            let mut change = body(password);
            change[field] = json!(value);
            let saved = put(&app, id, &token, change).await;
            assert_eq!(saved.status, StatusCode::UNPROCESSABLE_ENTITY, "{field}");
            assert_eq!(saved.code(), "smtp.password_required");
        }
    }
    let get = Config(first(&app, id, &token).await.unwrap_or(json!({
        "enabled": false, "password_set": false
    })));
    assert_eq!(get.json()["host"], "smtp.example.com");
    assert_eq!(stored_password(&app, id).await, before);
    let mut moved = body(Some("another-password"));
    moved["host"] = json!("smtp.other.com");
    let saved = put(&app, id, &token, moved).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
}

#[tokio::test]
async fn internal_hosts_are_422_unless_the_flag_allows_them() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    app.resolver.set("smtp.internal.test", &["10.1.2.3"]);
    for host in ["127.0.0.1", "10.0.0.5", "::1", "smtp.internal.test"] {
        let mut bad = body(Some(PASSWORD_PLAIN));
        bad["host"] = json!(host);
        let reply = put(&app, id, &token, bad).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{host}");
        assert_eq!(reply.code(), "smtp.host_not_allowed");
        assert!(reply.message().contains(host), "{}", reply.message());
    }
    let mut public = body(Some(PASSWORD_PLAIN));
    public["host"] = json!("8.8.8.8");
    let ok = put(&app, id, &token, public).await;
    assert_eq!(ok.status, StatusCode::OK, "{:?}", ok.json());

    let Some(open) = app_with(AppOptions {
        allow_private_smtp_hosts: true,
        ..AppOptions::default()
    })
    .await
    else {
        return;
    };
    let (id, token) = owner(&open).await;
    let mut private = body(Some(PASSWORD_PLAIN));
    private["host"] = json!("127.0.0.1");
    let ok = put(&open, id, &token, private).await;
    assert_eq!(ok.status, StatusCode::OK, "{:?}", ok.json());
}

#[tokio::test]
async fn a_host_that_turns_internal_is_refused_when_testing() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    app.resolver.set("smtp.example.com", &["93.184.216.34"]);
    put(&app, id, &token, body(Some(PASSWORD_PLAIN))).await;
    app.resolver.set("smtp.example.com", &["127.0.0.1"]);
    let reply = app
        .send(
            Method::POST,
            &format!("{}/test", sender_path(&app, id, &token).await),
            Some(&token),
            None,
            Some(json!({ "to": "x@example.com" })),
        )
        .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.code(), "smtp.host_not_allowed");
    assert_eq!(app.account_mailer.count(), 0);
}

#[tokio::test]
async fn the_test_email_answers_429_after_five_attempts_in_the_window() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    put(&app, id, &token, body(Some(PASSWORD_PLAIN))).await;
    let test_path = format!("{}/test", sender_path(&app, id, &token).await);
    for _ in 0..5 {
        let reply = app
            .send(
                Method::POST,
                &test_path,
                Some(&token),
                None,
                Some(json!({ "to": "x@example.com" })),
            )
            .await;
        assert_eq!(reply.status, StatusCode::NO_CONTENT, "{:?}", reply.json());
    }
    let limited = app
        .send(
            Method::POST,
            &test_path,
            Some(&token),
            None,
            Some(json!({ "to": "x@example.com" })),
        )
        .await;
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.code(), "auth.rate_limited");
    assert_eq!(app.account_mailer.count(), 5);
}

#[tokio::test]
async fn the_test_email_accepts_cc_and_bcc_validated_and_counts_one_attempt() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    put(&app, id, &token, body(Some(PASSWORD_PLAIN))).await;
    let test_path = format!("{}/test", sender_path(&app, id, &token).await);
    let sent = app
        .send(
            Method::POST,
            &test_path,
            Some(&token),
            None,
            Some(json!({
                "to": "dest@example.com",
                "cc": ["Boss@example.com", "DEST@example.com", " "],
                "bcc": ["audit@example.com", "boss@example.com"]
            })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::NO_CONTENT, "{:?}", sent.json());
    let mail = app.account_mailer.last();
    assert_eq!(mail.to, "dest@example.com");
    assert_eq!(mail.cc, ["Boss@example.com"]);
    assert_eq!(mail.bcc, ["audit@example.com", "boss@example.com"]);

    let invalid = app
        .send(
            Method::POST,
            &test_path,
            Some(&token),
            Some("en"),
            Some(json!({ "to": "dest@example.com", "bcc": ["nope"] })),
        )
        .await;
    assert_eq!(invalid.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(invalid.code(), "email.recipient_invalid");
    let many: Vec<String> = (0..11).map(|n| format!("u{n}@example.com")).collect();
    let too_many = app
        .send(
            Method::POST,
            &test_path,
            Some(&token),
            Some("en"),
            Some(json!({ "to": "dest@example.com", "cc": many })),
        )
        .await;
    assert_eq!(too_many.code(), "email.too_many_recipients");
    assert_eq!(app.account_mailer.count(), 1, "rejected before sending");

    // Omitting both keeps the previous behavior.
    let plain = app
        .send(
            Method::POST,
            &test_path,
            Some(&token),
            None,
            Some(json!({ "to": "dest@example.com" })),
        )
        .await;
    assert_eq!(plain.status, StatusCode::NO_CONTENT);
    let mail = app.account_mailer.last();
    assert!(mail.cc.is_empty() && mail.bcc.is_empty());
}

fn clear_text(username: &str, password: Option<&str>) -> Value {
    let mut value = body(password);
    value["tls"] = json!("none");
    value["port"] = json!(25);
    value["username"] = json!(username);
    value
}

#[tokio::test]
async fn credentials_without_tls_are_422_with_a_localized_message_and_no_secret() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    let attempt = clear_text("ana@example.com", Some(PASSWORD_PLAIN));
    let mut payload = attempt.clone();
    payload["name"] = json!("Principal");
    for (language, text) in [
        (
            "en",
            "A username and password cannot be saved without encryption. Choose STARTTLS or TLS, or remove the credentials",
        ),
        (
            "es",
            "No se puede guardar un usuario y contraseña sin cifrado. Elija STARTTLS o TLS, o quite las credenciales",
        ),
    ] {
        let reply = app
            .send(
                Method::POST,
                &path(id),
                Some(&token),
                Some(language),
                Some(payload.clone()),
            )
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{language}");
        assert_eq!(reply.code(), "smtp.credentials_require_tls");
        assert_eq!(reply.message(), text);
        let raw = String::from_utf8_lossy(&reply.bytes);
        assert!(!raw.contains(PASSWORD_PLAIN) && !raw.contains("ana@example.com"));
    }
    assert!(first(&app, id, &token).await.is_none(), "nothing was saved");
    // Updating to it is refused too, with the stored password kept.
    put(&app, id, &token, body(Some(PASSWORD_PLAIN))).await;
    for password in [None, Some(PASSWORD_PLAIN)] {
        let reply = put(&app, id, &token, clear_text("ana@example.com", password)).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(reply.code(), "smtp.credentials_require_tls");
    }
    let kept = first(&app, id, &token).await.unwrap();
    assert_eq!(kept["tls"], "starttls");
}

#[tokio::test]
async fn no_tls_without_credentials_and_every_tls_mode_with_them_are_accepted() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    let open = put(&app, id, &token, clear_text("", None)).await;
    assert_eq!(open.status, StatusCode::OK, "{:?}", open.json());
    for tls in ["starttls", "tls"] {
        let mut value = body(Some(PASSWORD_PLAIN));
        value["tls"] = json!(tls);
        let reply = put(&app, id, &token, value).await;
        assert_eq!(reply.status, StatusCode::OK, "{tls}: {:?}", reply.json());
    }
}

#[tokio::test]
async fn a_sender_stored_with_credentials_and_no_tls_still_sends_until_it_is_saved_again() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app).await;
    put(&app, id, &token, body(Some(PASSWORD_PLAIN))).await;
    sqlx::query("UPDATE mail_senders SET tls = 'none', port = 25 WHERE account_id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .unwrap();
    let sender = sender_path(&app, id, &token).await;
    let sent = app
        .send(
            Method::POST,
            &format!("{sender}/test"),
            Some(&token),
            None,
            Some(json!({ "to": "x@example.com" })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::NO_CONTENT);
    let default = app
        .send(
            Method::PUT,
            &format!("{sender}/default"),
            Some(&token),
            None,
            None,
        )
        .await;
    assert!(default.status.is_success(), "{:?}", default.json());
    assert_eq!(first(&app, id, &token).await.unwrap()["tls"], "none");
    let again = put(&app, id, &token, clear_text("ana@example.com", None)).await;
    assert_eq!(again.code(), "smtp.credentials_require_tls");
    let fixed = put(&app, id, &token, body(None)).await;
    assert_eq!(fixed.status, StatusCode::OK, "{:?}", fixed.json());
    sqlx::query("UPDATE mail_senders SET tls = 'none', port = 25 WHERE account_id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .unwrap();
    let deleted = app
        .send(Method::DELETE, &sender, Some(&token), None, None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
}
