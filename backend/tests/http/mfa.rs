use axum::http::{Method, StatusCode};
use base64::Engine;
use serde_json::{Value, json};
use totp_rs::{Algorithm, Builder, Secret};

use super::support::{AppOptions, JWT_SECRET, PASSWORD, Reply, TestApp, app, app_with};

const STEP: i64 = 30;

fn code_at(secret: &str, step_offset: i64) -> String {
    let totp = Builder::new()
        .with_algorithm(Algorithm::SHA1)
        .with_secret(Secret::try_from_base32(secret).unwrap())
        .with_account_name("x")
        .with_issuer(Some("x"))
        .build()
        .unwrap();
    let now = chrono::Utc::now().timestamp() + step_offset * STEP;
    totp.generate(now as u64).to_string()
}

struct Account {
    id: i64,
    username: String,
    token: String,
}

async fn account(app: &TestApp) -> Account {
    let (_, admin_token) = app.admin().await;
    let (id, token) = app.user(&admin_token, "ana").await;
    Account {
        id,
        username: app.username("ana"),
        token,
    }
}

fn email_of(app: &TestApp) -> String {
    format!("a{}@example.com", app.prefix)
}

async fn put_email(app: &TestApp, token: &str, email: &str) -> Reply {
    app.send(
        Method::PUT,
        "/me/email",
        Some(token),
        None,
        Some(json!({ "email": email })),
    )
    .await
}

async fn verify_email_code(app: &TestApp, token: &str, code: &str) -> Reply {
    app.send(
        Method::POST,
        "/me/email/verify",
        Some(token),
        None,
        Some(json!({ "code": code })),
    )
    .await
}

async fn verified_account(app: &TestApp) -> Account {
    let account = account(app).await;
    assert_eq!(
        put_email(app, &account.token, &email_of(app)).await.status,
        StatusCode::OK
    );
    let verified = verify_email_code(app, &account.token, &app.mailer.last_code()).await;
    assert_eq!(verified.status, StatusCode::OK, "{:?}", verified.json());
    account
}

async fn post(app: &TestApp, path: &str, token: Option<&str>, body: Value) -> Reply {
    app.send(Method::POST, path, token, None, Some(body)).await
}

async fn enabled_account(app: &TestApp) -> (Account, String) {
    let (account, secret, _) = enabled_account_with_code(app).await;
    (account, secret)
}

/// Like `enabled_account`, and also returns the code that enabled two-step
/// verification. A test that checks that code cannot be used again must use
/// this one: a code computed later with `code_at(.., 0)` belongs to another
/// time step whenever a 30 second boundary passed in between, and is then a
/// fresh, valid code.
async fn enabled_account_with_code(app: &TestApp) -> (Account, String, String) {
    let account = verified_account(app).await;
    let setup = post(app, "/me/mfa/setup", Some(&account.token), json!({})).await;
    assert_eq!(setup.status, StatusCode::OK, "{:?}", setup.json());
    let secret = setup.json()["secret"].as_str().unwrap().to_string();
    let code = code_at(&secret, 0);
    let enabled = post(
        app,
        "/me/mfa/enable",
        Some(&account.token),
        json!({ "password": PASSWORD, "code": code }),
    )
    .await;
    assert_eq!(enabled.status, StatusCode::OK, "{:?}", enabled.json());
    (account, secret, code)
}

async fn challenge(app: &TestApp, account: &Account) -> String {
    let reply = app.login_reply(&account.username, PASSWORD).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()["mfa_token"].as_str().unwrap().to_string()
}

async fn login_mfa(app: &TestApp, mfa_token: &str, code: &str) -> Reply {
    post(
        app,
        "/auth/login/mfa",
        None,
        json!({ "mfa_token": mfa_token, "code": code }),
    )
    .await
}

#[tokio::test]
async fn users_without_mfa_keep_the_exact_login_response() {
    let Some(app) = app().await else { return };
    let account = account(&app).await;
    let reply = app.login_reply(&account.username, PASSWORD).await;
    assert_eq!(reply.status, StatusCode::OK);
    let body = reply.json();
    let mut keys: Vec<&String> = body.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["expires_at", "refresh_token", "token", "user"]);
    assert!(reply.headers.get("set-cookie").is_some());
    assert_eq!(body["user"]["email"], Value::Null);
    assert_eq!(body["user"]["email_verified"], false);
    assert_eq!(body["user"]["mfa_enabled"], false);
    app.cleanup().await;
}

#[tokio::test]
async fn email_is_stored_unverified_then_verified_with_the_mailed_code() {
    let Some(app) = app().await else { return };
    let account = account(&app).await;
    let set = put_email(
        &app,
        &account.token,
        &format!("  {}  ", email_of(&app).to_uppercase()),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK, "{:?}", set.json());
    assert_eq!(set.json()["email"], email_of(&app));
    assert_eq!(set.json()["email_verified"], false);
    assert_eq!(app.mailer.count(), 1);
    let message = app.mailer.last();
    assert_eq!(message.to, email_of(&app));
    assert!(message.subject.contains("verifica"), "{}", message.subject);
    let code = app.mailer.last_code();
    assert_eq!(code.len(), 6);

    let wrong = verify_email_code(&app, &account.token, "000000").await;
    assert_eq!(wrong.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(wrong.code(), "email.code_invalid");
    let verified = verify_email_code(&app, &account.token, &code).await;
    assert_eq!(verified.status, StatusCode::OK);
    assert_eq!(verified.json()["email_verified"], true);
    let me = app
        .send(Method::GET, "/me", Some(&account.token), None, None)
        .await;
    assert_eq!(me.json()["email"], email_of(&app));
    assert_eq!(me.json()["email_verified"], true);
    let reused = verify_email_code(&app, &account.token, &code).await;
    assert_eq!(reused.code(), "email.code_invalid", "codes are single use");
    app.cleanup().await;
}

#[tokio::test]
async fn invalid_emails_are_rejected_and_unauthenticated_calls_refused() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (_, first) = app.user(&admin_token, "first").await;
    let invalid = put_email(&app, &first, "nonsense").await;
    assert_eq!(invalid.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(invalid.code(), "email.invalid");
    assert_eq!(app.mailer.count(), 0);
    let unauthenticated = app
        .send(
            Method::PUT,
            "/me/email",
            None,
            None,
            Some(json!({ "email": "x@example.com" })),
        )
        .await;
    assert_eq!(unauthenticated.status, StatusCode::UNAUTHORIZED);
    app.cleanup().await;
}

fn shape(reply: &Reply) -> Vec<String> {
    let mut keys: Vec<String> = reply.json().as_object().unwrap().keys().cloned().collect();
    keys.sort();
    keys
}

#[tokio::test]
async fn setting_an_address_verified_elsewhere_looks_like_any_unused_address() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (_, owner) = app.user(&admin_token, "owner").await;
    let (_, probe) = app.user(&admin_token, "probe").await;
    let taken = format!("taken{}@example.com", app.prefix);
    put_email(&app, &owner, &taken).await;
    let code = app.mailer.last_code();
    assert_eq!(
        verify_email_code(&app, &owner, &code).await.status,
        StatusCode::OK
    );

    let fresh = put_email(&app, &probe, &format!("fresh{}@example.com", app.prefix)).await;
    let before = app.mailer.count();
    let probed = put_email(&app, &probe, &taken.to_uppercase()).await;
    assert_eq!(probed.status, StatusCode::OK, "{:?}", probed.json());
    assert_eq!(probed.status, fresh.status);
    assert_eq!(shape(&probed), shape(&fresh));
    assert_eq!(probed.json()["email"], taken);
    assert_eq!(probed.json()["email_verified"], false);
    assert_eq!(app.mailer.count(), before + 1);
    app.cleanup().await;
}

#[tokio::test]
async fn an_unverified_address_does_not_reserve_it_and_only_the_first_verifier_keeps_it() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (_, first) = app.user(&admin_token, "first").await;
    let (_, second) = app.user(&admin_token, "second").await;
    let email = format!("shared{}@example.com", app.prefix);
    assert_eq!(put_email(&app, &first, &email).await.status, StatusCode::OK);
    let first_code = app.mailer.last_code();
    assert_eq!(
        put_email(&app, &second, &email).await.status,
        StatusCode::OK
    );
    let second_code = app.mailer.last_code();
    let verified = verify_email_code(&app, &second, &second_code).await;
    assert_eq!(verified.status, StatusCode::OK, "{:?}", verified.json());
    assert_eq!(verified.json()["email_verified"], true);

    let conflict = verify_email_code(&app, &first, &first_code).await;
    assert_eq!(
        conflict.status,
        StatusCode::CONFLICT,
        "{:?}",
        conflict.json()
    );
    assert_eq!(conflict.code(), "email.taken");
    let me = app.send(Method::GET, "/me", Some(&first), None, None).await;
    assert_eq!(me.json()["email_verified"], false);
    app.cleanup().await;
}

#[tokio::test]
async fn failed_email_attempts_count_against_the_send_limit() {
    let Some(app) = app().await else { return };
    let account = account(&app).await;
    for _ in 0..3 {
        let reply = put_email(&app, &account.token, "nonsense").await;
        assert_eq!(reply.code(), "email.invalid");
    }
    let blocked = put_email(&app, &account.token, &email_of(&app)).await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.code(), "auth.rate_limited");
    assert_eq!(app.mailer.count(), 0);
    app.cleanup().await;
}

#[tokio::test]
async fn email_codes_expire_allow_five_attempts_and_are_replaced_by_newer_ones() {
    let Some(app) = app().await else { return };
    let account = account(&app).await;
    put_email(&app, &account.token, &email_of(&app)).await;
    let expired = app.mailer.last_code();
    sqlx::query(
        "UPDATE email_codes SET expires_at = now() - interval '1 minute' WHERE user_id = $1",
    )
    .bind(account.id)
    .execute(&app.pool)
    .await
    .unwrap();
    assert_eq!(
        verify_email_code(&app, &account.token, &expired)
            .await
            .code(),
        "email.code_invalid"
    );

    put_email(&app, &account.token, &email_of(&app)).await;
    let old = app.mailer.last_code();
    put_email(&app, &account.token, &email_of(&app)).await;
    let fresh = app.mailer.last_code();
    if old != fresh {
        assert_eq!(
            verify_email_code(&app, &account.token, &old).await.code(),
            "email.code_invalid",
            "a new code invalidates the previous one"
        );
    }
    let wrong = if fresh == "000000" {
        "111111"
    } else {
        "000000"
    };
    for _ in 0..4 {
        assert_eq!(
            verify_email_code(&app, &account.token, wrong).await.code(),
            "email.code_invalid"
        );
    }
    let used_up = verify_email_code(&app, &account.token, &fresh).await;
    assert_eq!(
        used_up.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "attempt five still counts"
    );
    assert_eq!(used_up.json()["email_verified"], Value::Null);
    let attempts: i32 = sqlx::query_scalar(
        "SELECT attempts FROM email_codes WHERE user_id = $1 AND used_at IS NULL",
    )
    .bind(account.id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(attempts, 5);
    app.cleanup().await;
}

#[tokio::test]
async fn sending_verification_emails_is_rate_limited() {
    let Some(app) = app().await else { return };
    let account = account(&app).await;
    for _ in 0..3 {
        assert_eq!(
            put_email(&app, &account.token, &email_of(&app))
                .await
                .status,
            StatusCode::OK
        );
    }
    let blocked = put_email(&app, &account.token, &email_of(&app)).await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.code(), "auth.rate_limited");
    assert!(blocked.headers.get("retry-after").is_some());
    assert_eq!(app.mailer.count(), 3);
    app.cleanup().await;
}

#[tokio::test]
async fn without_smtp_or_encryption_key_the_endpoints_answer_503() {
    let Some(no_mail) = app_with(AppOptions {
        mailer: false,
        ..AppOptions::default()
    })
    .await
    else {
        return;
    };
    let account_a = account(&no_mail).await;
    let reply = put_email(&no_mail, &account_a.token, &email_of(&no_mail)).await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.code(), "mfa.email_unavailable");
    let health = no_mail.send(Method::GET, "/health", None, None, None).await;
    assert_eq!(health.status, StatusCode::OK);
    no_mail.cleanup().await;

    let Some(no_key) = app_with(AppOptions {
        mfa_key: false,
        ..AppOptions::default()
    })
    .await
    else {
        return;
    };
    let account_b = verified_account(&no_key).await;
    for path in ["/me/mfa/setup", "/me/mfa/enable"] {
        let reply = post(
            &no_key,
            path,
            Some(&account_b.token),
            json!({ "password": PASSWORD, "code": "123456" }),
        )
        .await;
        assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE, "{path}");
        assert_eq!(reply.code(), "mfa.unavailable");
    }
    let login = no_key.login_reply(&account_b.username, PASSWORD).await;
    assert_eq!(login.status, StatusCode::OK);
    assert!(login.json()["token"].is_string());
    no_key.cleanup().await;
}

#[tokio::test]
async fn setup_requires_a_verified_email_and_stores_the_secret_encrypted() {
    let Some(app) = app().await else { return };
    let account = account(&app).await;
    let early = post(&app, "/me/mfa/setup", Some(&account.token), json!({})).await;
    assert_eq!(early.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(early.code(), "mfa.email_unverified");
    put_email(&app, &account.token, &email_of(&app)).await;
    let unverified = post(&app, "/me/mfa/setup", Some(&account.token), json!({})).await;
    assert_eq!(unverified.code(), "mfa.email_unverified");
    verify_email_code(&app, &account.token, &app.mailer.last_code()).await;

    let setup = post(&app, "/me/mfa/setup", Some(&account.token), json!({})).await;
    assert_eq!(setup.status, StatusCode::OK, "{:?}", setup.json());
    let body = setup.json();
    let secret = body["secret"].as_str().unwrap();
    assert!(
        secret.len() >= 26
            && secret
                .chars()
                .all(|c| c.is_ascii_uppercase() || ('2'..='7').contains(&c))
    );
    let url = body["otpauth_url"].as_str().unwrap();
    assert!(
        url.starts_with(&format!("otpauth://totp/Facturador:{}?", account.username)),
        "{url}"
    );
    assert!(url.contains("issuer=Facturador") && url.contains(&format!("secret={secret}")));
    let png = base64::engine::general_purpose::STANDARD
        .decode(body["qr_png_base64"].as_str().unwrap())
        .unwrap();
    assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G']);

    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT mfa_pending_secret_enc FROM users WHERE id = $1")
            .bind(account.id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_ne!(stored, secret.as_bytes());
    assert!(!String::from_utf8_lossy(&stored).contains(secret));
    app.cleanup().await;
}

#[tokio::test]
async fn enabling_needs_the_right_code_and_locks_the_email() {
    let Some(app) = app().await else { return };
    let account = verified_account(&app).await;
    let premature = post(
        &app,
        "/me/mfa/enable",
        Some(&account.token),
        json!({ "password": PASSWORD, "code": "123456" }),
    )
    .await;
    assert_eq!(premature.status, StatusCode::CONFLICT);
    assert_eq!(premature.code(), "mfa.setup_required");
    let setup = post(&app, "/me/mfa/setup", Some(&account.token), json!({})).await;
    let secret = setup.json()["secret"].as_str().unwrap().to_string();
    let wrong = post(
        &app,
        "/me/mfa/enable",
        Some(&account.token),
        json!({ "password": PASSWORD, "code": "abcdef" }),
    )
    .await;
    assert_eq!(wrong.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(wrong.code(), "mfa.code_invalid");
    let before = app.mailer.count();
    let enabled = post(
        &app,
        "/me/mfa/enable",
        Some(&account.token),
        json!({ "password": PASSWORD, "code": code_at(&secret, 0) }),
    )
    .await;
    assert_eq!(enabled.status, StatusCode::OK, "{:?}", enabled.json());
    assert_eq!(enabled.json()["mfa_enabled"], true);
    assert_eq!(app.mailer.count(), before + 1);
    assert!(app.mailer.last().subject.contains("activada"));
    assert_eq!(app.mailer.last().to, email_of(&app));

    let again = post(&app, "/me/mfa/setup", Some(&account.token), json!({})).await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.code(), "mfa.already_enabled");
    let locked = put_email(&app, &account.token, "other@example.com").await;
    assert_eq!(locked.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(locked.code(), "mfa.email_locked");
    let stored: (Vec<u8>, Option<Vec<u8>>) =
        sqlx::query_as("SELECT mfa_secret_enc, mfa_pending_secret_enc FROM users WHERE id = $1")
            .bind(account.id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert!(!String::from_utf8_lossy(&stored.0).contains(&secret));
    assert!(stored.1.is_none());
    app.cleanup().await;
}

#[tokio::test]
async fn login_with_mfa_returns_a_challenge_then_a_session_and_rejects_replays() {
    let Some(app) = app().await else { return };
    let (account, secret, enabling_code) = enabled_account_with_code(&app).await;
    let reply = app.login_reply(&account.username, PASSWORD).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(reply.headers.get("set-cookie").is_none());
    let body = reply.json();
    let mut keys: Vec<&String> = body.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["mfa_expires_at", "mfa_required", "mfa_token"]);
    assert_eq!(body["mfa_required"], true);
    let mfa_token = body["mfa_token"].as_str().unwrap().to_string();
    let ttl = (chrono::DateTime::parse_from_rfc3339(body["mfa_expires_at"].as_str().unwrap())
        .unwrap()
        .with_timezone(&chrono::Utc)
        - chrono::Utc::now())
    .num_seconds();
    assert!((280..=300).contains(&ttl), "{ttl}");

    let wrong = login_mfa(&app, &mfa_token, "000000").await;
    assert_eq!(wrong.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(wrong.code(), "mfa.code_invalid");
    assert!(wrong.headers.get("set-cookie").is_none());

    let replayed = login_mfa(&app, &mfa_token, &enabling_code).await;
    assert_eq!(
        replayed.code(),
        "mfa.code_invalid",
        "the code used to enable cannot be used again"
    );

    let code = code_at(&secret, 1);
    let session = login_mfa(&app, &mfa_token, &code).await;
    assert_eq!(session.status, StatusCode::OK, "{:?}", session.json());
    assert!(session.headers.get("set-cookie").is_some());
    let body = session.json();
    assert!(body["token"].is_string() && body["refresh_token"].is_string());
    assert!(body.get("mfa_reset").is_none());
    assert_eq!(body["user"]["mfa_enabled"], true);
    let me = app
        .send(
            Method::GET,
            "/me",
            Some(body["token"].as_str().unwrap()),
            None,
            None,
        )
        .await;
    assert_eq!(me.status, StatusCode::OK);

    let second_token = challenge(&app, &account).await;
    let replay = login_mfa(&app, &second_token, &code).await;
    assert_eq!(replay.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(replay.code(), "mfa.code_invalid");
    app.cleanup().await;
}

#[tokio::test]
async fn mfa_tokens_and_access_tokens_are_not_interchangeable() {
    let Some(app) = app().await else { return };
    let (account, _) = enabled_account(&app).await;
    let mfa_token = challenge(&app, &account).await;
    for (method, path) in [
        (Method::GET, "/me"),
        (Method::POST, "/auth/refresh"),
        (Method::POST, "/auth/logout"),
    ] {
        let reply = app
            .send(method, path, Some(&mfa_token), None, Some(json!({})))
            .await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(reply.code(), "auth.token_invalid", "{path}");
    }
    for path in [
        "/auth/login/mfa",
        "/auth/login/mfa/email",
        "/auth/login/mfa/recover",
    ] {
        let reply = post(
            &app,
            path,
            None,
            json!({ "mfa_token": account.token, "code": "123456" }),
        )
        .await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(reply.code(), "mfa.token_invalid", "{path}");
    }
    let now = chrono::Utc::now().timestamp();
    let expired = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &json!({ "sub": account.id.to_string(), "typ": "mfa", "jti": "x", "iat": now - 600, "exp": now - 300 }),
        &jsonwebtoken::EncodingKey::from_secret(JWT_SECRET.as_bytes()).unwrap(),
    )
    .unwrap();
    for token in [expired.as_str(), "garbage", ""] {
        let reply = login_mfa(&app, token, "123456").await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
        assert_eq!(reply.code(), "mfa.token_invalid");
    }
    app.cleanup().await;
}

#[tokio::test]
async fn code_verification_is_rate_limited() {
    let Some(app) = app().await else { return };
    let (account, secret) = enabled_account(&app).await;
    let mfa_token = challenge(&app, &account).await;
    for _ in 0..5 {
        assert_eq!(
            login_mfa(&app, &mfa_token, "000000").await.code(),
            "mfa.code_invalid"
        );
    }
    let blocked = login_mfa(&app, &mfa_token, &code_at(&secret, 1)).await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.code(), "auth.rate_limited");
    assert!(blocked.headers.get("retry-after").is_some());
    app.cleanup().await;
}

#[tokio::test]
async fn email_recovery_disables_mfa_and_flags_the_reset() {
    let Some(app) = app().await else { return };
    let (account, _) = enabled_account(&app).await;
    let settings = format!("/accounts/{}/settings", account.id);
    app.send(
        Method::PUT,
        &settings,
        Some(&account.token),
        None,
        Some(json!({
            "currency_code": "USD", "currency_symbol": "$", "theme": "dark", "locale": "en",
            "issuer_name": "", "issuer_document": "", "issuer_address": "", "issuer_phone": "", "issuer_email": ""
        })),
    )
    .await;
    let mfa_token = challenge(&app, &account).await;
    let sent = post(
        &app,
        "/auth/login/mfa/email",
        None,
        json!({ "mfa_token": mfa_token }),
    )
    .await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    assert_eq!(sent.json()["email_hint"], "a***@example.com");
    assert!(sent.json()["expires_at"].is_string());
    let message = app.mailer.last();
    assert_eq!(message.to, email_of(&app));
    assert!(message.subject.contains("recovery"), "{}", message.subject);
    let code = app.mailer.last_code();

    let wrong = post(
        &app,
        "/auth/login/mfa/recover",
        None,
        json!({ "mfa_token": mfa_token, "code": "000000" }),
    )
    .await;
    assert_eq!(wrong.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(wrong.code(), "mfa.code_invalid");
    let before = app.mailer.count();
    let recovered = post(
        &app,
        "/auth/login/mfa/recover",
        None,
        json!({ "mfa_token": mfa_token, "code": code }),
    )
    .await;
    assert_eq!(recovered.status, StatusCode::OK, "{:?}", recovered.json());
    assert!(recovered.headers.get("set-cookie").is_some());
    let body = recovered.json();
    assert_eq!(body["mfa_reset"], true);
    assert_eq!(body["user"]["mfa_enabled"], false);
    assert!(body["token"].is_string() && body["refresh_token"].is_string());
    assert_eq!(app.mailer.count(), before + 1);
    assert!(app.mailer.last().subject.contains("recovery code"));

    let plain = app.login_reply(&account.username, PASSWORD).await;
    assert!(plain.json()["token"].is_string());
    assert!(plain.json().get("mfa_reset").is_none());
    let reused = post(
        &app,
        "/auth/login/mfa/recover",
        None,
        json!({ "mfa_token": mfa_token, "code": code }),
    )
    .await;
    assert_eq!(reused.status, StatusCode::UNAUTHORIZED);
    assert_eq!(reused.code(), "mfa.token_invalid");
    app.cleanup().await;
}

#[tokio::test]
async fn recovery_emails_are_rate_limited_and_need_a_mailer() {
    let Some(app) = app().await else { return };
    let (account, _) = enabled_account(&app).await;
    let mfa_token = challenge(&app, &account).await;
    for _ in 0..3 {
        let reply = post(
            &app,
            "/auth/login/mfa/email",
            None,
            json!({ "mfa_token": mfa_token }),
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK);
    }
    let blocked = post(
        &app,
        "/auth/login/mfa/email",
        None,
        json!({ "mfa_token": mfa_token }),
    )
    .await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.code(), "auth.rate_limited");
    app.cleanup().await;

    let Some(no_mail) = app_with(AppOptions {
        mailer: false,
        ..AppOptions::default()
    })
    .await
    else {
        return;
    };
    let lonely = account_with_mfa_in_db(&no_mail).await;
    let token = challenge(&no_mail, &lonely).await;
    let reply = post(
        &no_mail,
        "/auth/login/mfa/email",
        None,
        json!({ "mfa_token": token }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.code(), "mfa.email_unavailable");
    no_mail.cleanup().await;
}

async fn account_with_mfa_in_db(app: &TestApp) -> Account {
    let account = account(app).await;
    sqlx::query(
        "UPDATE users SET email = $2, email_verified_at = now(), mfa_enabled_at = now(), \
         mfa_secret_enc = $3 WHERE id = $1",
    )
    .bind(account.id)
    .bind(email_of(app))
    .bind(vec![0u8; 40])
    .execute(&app.pool)
    .await
    .unwrap();
    account
}

async fn request_disable_code(app: &TestApp, token: &str) -> Reply {
    post(app, "/me/mfa/disable/email", Some(token), json!({})).await
}

async fn disable_with(app: &TestApp, token: &str, password: &str, email_code: &str) -> Reply {
    post(
        app,
        "/me/mfa/disable",
        Some(token),
        json!({ "password": password, "email_code": email_code }),
    )
    .await
}

async fn is_enabled(app: &TestApp, id: i64) -> bool {
    sqlx::query_scalar::<_, bool>("SELECT mfa_enabled_at IS NOT NULL FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn enabling_needs_the_account_password_before_the_code() {
    let Some(app) = app().await else { return };
    let account = verified_account(&app).await;
    let setup = post(&app, "/me/mfa/setup", Some(&account.token), json!({})).await;
    let secret = setup.json()["secret"].as_str().unwrap().to_string();
    let code = code_at(&secret, 0);
    let path = "/me/mfa/enable";
    let missing = post(&app, path, Some(&account.token), json!({ "code": code })).await;
    assert_eq!(missing.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing.code(), "mfa.password_invalid");
    let wrong = post(
        &app,
        path,
        Some(&account.token),
        json!({ "password": "nope-nope-nope", "code": code }),
    )
    .await;
    assert_eq!(wrong.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(wrong.code(), "mfa.password_invalid");
    assert!(!is_enabled(&app, account.id).await);
    let enabled = post(
        &app,
        path,
        Some(&account.token),
        json!({ "password": PASSWORD, "code": code }),
    )
    .await;
    assert_eq!(enabled.status, StatusCode::OK, "{:?}", enabled.json());
    assert!(is_enabled(&app, account.id).await);
    app.cleanup().await;
}

#[tokio::test]
async fn failed_enable_passwords_count_toward_the_limiter() {
    let Some(app) = app().await else { return };
    let account = verified_account(&app).await;
    let setup = post(&app, "/me/mfa/setup", Some(&account.token), json!({})).await;
    let secret = setup.json()["secret"].as_str().unwrap().to_string();
    for _ in 0..5 {
        let reply = post(
            &app,
            "/me/mfa/enable",
            Some(&account.token),
            json!({ "password": "nope-nope-nope", "code": code_at(&secret, 0) }),
        )
        .await;
        assert_eq!(reply.code(), "mfa.password_invalid");
    }
    let blocked = post(
        &app,
        "/me/mfa/enable",
        Some(&account.token),
        json!({ "password": PASSWORD, "code": code_at(&secret, 0) }),
    )
    .await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.code(), "auth.rate_limited");
    app.cleanup().await;
}

#[tokio::test]
async fn disabling_needs_the_password_and_an_emailed_code() {
    let Some(app) = app().await else { return };
    let (account, _) = enabled_account(&app).await;
    let before = app.mailer.count();
    let sent = request_disable_code(&app, &account.token).await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    assert_eq!(sent.json()["email_hint"], "a***@example.com");
    assert!(sent.json()["expires_at"].is_string());
    assert_eq!(app.mailer.count(), before + 1);
    let message = app.mailer.last();
    assert_eq!(message.to, email_of(&app));
    assert!(
        message.subject.contains("desactivar"),
        "{}",
        message.subject
    );
    let code = app.mailer.last_code();
    let stored: String = sqlx::query_scalar(
        "SELECT purpose FROM email_codes WHERE user_id = $1 AND used_at IS NULL",
    )
    .bind(account.id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(stored, "mfa_disable");

    let missing_password = post(
        &app,
        "/me/mfa/disable",
        Some(&account.token),
        json!({ "email_code": code }),
    )
    .await;
    assert_eq!(missing_password.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing_password.code(), "mfa.password_invalid");
    let bad_password = disable_with(&app, &account.token, "nope-nope-nope", &code).await;
    assert_eq!(bad_password.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad_password.code(), "mfa.password_invalid");
    assert!(is_enabled(&app, account.id).await);
    let wrong = if code == "000000" { "111111" } else { "000000" };
    let bad_code = disable_with(&app, &account.token, PASSWORD, wrong).await;
    assert_eq!(bad_code.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad_code.code(), "email.code_invalid");
    let no_code = disable_with(&app, &account.token, PASSWORD, "").await;
    assert_eq!(no_code.code(), "email.code_invalid");
    assert!(is_enabled(&app, account.id).await);

    let before = app.mailer.count();
    let disabled = disable_with(&app, &account.token, PASSWORD, &code).await;
    assert_eq!(disabled.status, StatusCode::OK, "{:?}", disabled.json());
    assert_eq!(disabled.json()["mfa_enabled"], false);
    assert_eq!(app.mailer.count(), before + 1);
    assert!(app.mailer.last().subject.contains("desactivada"));
    assert!(!is_enabled(&app, account.id).await);
    let stored: (Option<Vec<u8>>, Option<i64>) =
        sqlx::query_as("SELECT mfa_secret_enc, mfa_last_step FROM users WHERE id = $1")
            .bind(account.id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(stored, (None, None));
    let login = app.login_reply(&account.username, PASSWORD).await;
    assert!(login.json()["token"].is_string());
    let reused = disable_with(&app, &account.token, PASSWORD, &code).await;
    assert_eq!(reused.status, StatusCode::CONFLICT);
    assert_eq!(reused.code(), "mfa.not_enabled");
    app.cleanup().await;
}

#[tokio::test]
async fn disable_codes_expire() {
    let Some(app) = app().await else { return };
    let (account, _) = enabled_account(&app).await;
    request_disable_code(&app, &account.token).await;
    let expired = app.mailer.last_code();
    sqlx::query(
        "UPDATE email_codes SET expires_at = now() - interval '1 minute' WHERE user_id = $1",
    )
    .bind(account.id)
    .execute(&app.pool)
    .await
    .unwrap();
    let late = disable_with(&app, &account.token, PASSWORD, &expired).await;
    assert_eq!(late.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(late.code(), "email.code_invalid");
    app.cleanup().await;
}

#[tokio::test]
async fn disable_codes_allow_five_attempts_and_are_replaced_by_newer_ones() {
    let Some(app) = app().await else { return };
    let (account, _) = enabled_account(&app).await;
    request_disable_code(&app, &account.token).await;
    let old = app.mailer.last_code();
    request_disable_code(&app, &account.token).await;
    let fresh = app.mailer.last_code();
    if old != fresh {
        let stale = disable_with(&app, &account.token, PASSWORD, &old).await;
        assert_eq!(stale.code(), "email.code_invalid");
    }
    let wrong = if fresh == "000000" {
        "111111"
    } else {
        "000000"
    };
    for _ in 0..4 {
        let reply = disable_with(&app, &account.token, PASSWORD, wrong).await;
        assert_eq!(reply.code(), "email.code_invalid");
    }
    disable_with(&app, &account.token, PASSWORD, wrong).await;
    let used_up = disable_with(&app, &account.token, PASSWORD, &fresh).await;
    assert_ne!(used_up.status, StatusCode::OK, "{:?}", used_up.json());
    assert!(is_enabled(&app, account.id).await);
    let attempts: i32 = sqlx::query_scalar(
        "SELECT attempts FROM email_codes WHERE user_id = $1 AND used_at IS NULL",
    )
    .bind(account.id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert!(attempts >= 5);
    app.cleanup().await;
}

#[tokio::test]
async fn a_recovery_code_cannot_disable_two_factor_and_vice_versa() {
    let Some(app) = app().await else { return };
    let (account, _) = enabled_account(&app).await;
    let mfa_token = challenge(&app, &account).await;
    let sent = post(
        &app,
        "/auth/login/mfa/email",
        None,
        json!({ "mfa_token": mfa_token }),
    )
    .await;
    assert_eq!(sent.status, StatusCode::OK);
    let recovery = app.mailer.last_code();
    let crossed = disable_with(&app, &account.token, PASSWORD, &recovery).await;
    assert_eq!(crossed.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(crossed.code(), "email.code_invalid");
    assert!(is_enabled(&app, account.id).await);

    let sent = request_disable_code(&app, &account.token).await;
    assert_eq!(sent.status, StatusCode::OK);
    let disable_code = app.mailer.last_code();
    let recovered = post(
        &app,
        "/auth/login/mfa/recover",
        None,
        json!({ "mfa_token": mfa_token, "code": disable_code }),
    )
    .await;
    assert_eq!(recovered.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(recovered.code(), "mfa.code_invalid");
    assert!(is_enabled(&app, account.id).await);
    app.cleanup().await;
}

#[tokio::test]
async fn the_totp_code_no_longer_disables_two_factor() {
    let Some(app) = app().await else { return };
    let (account, secret) = enabled_account(&app).await;
    let old_body = post(
        &app,
        "/me/mfa/disable",
        Some(&account.token),
        json!({ "password": PASSWORD, "code": code_at(&secret, 1) }),
    )
    .await;
    assert_eq!(old_body.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(old_body.code(), "email.code_invalid");
    assert!(is_enabled(&app, account.id).await);
    app.cleanup().await;
}

#[tokio::test]
async fn disable_email_needs_two_factor_and_a_mailer() {
    let Some(app) = app().await else { return };
    let account = verified_account(&app).await;
    let reply = request_disable_code(&app, &account.token).await;
    assert_eq!(reply.status, StatusCode::CONFLICT);
    assert_eq!(reply.code(), "mfa.not_enabled");
    let unauthenticated = post(&app, "/me/mfa/disable/email", None, json!({})).await;
    assert_eq!(unauthenticated.status, StatusCode::UNAUTHORIZED);
    app.cleanup().await;

    let Some(no_mail) = app_with(AppOptions {
        mailer: false,
        ..AppOptions::default()
    })
    .await
    else {
        return;
    };
    let account = account_with_mfa_in_db(&no_mail).await;
    let offline = request_disable_code(&no_mail, &account.token).await;
    assert_eq!(offline.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(offline.code(), "mfa.email_unavailable");
    no_mail.cleanup().await;
}

#[tokio::test]
async fn disable_codes_are_rate_limited() {
    let Some(app) = app().await else { return };
    let (account, _) = enabled_account(&app).await;
    let mut last = StatusCode::OK;
    for _ in 0..8 {
        last = request_disable_code(&app, &account.token).await.status;
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
    app.cleanup().await;
}

#[tokio::test]
async fn new_errors_are_localized() {
    let Some(app) = app().await else { return };
    let account = account(&app).await;
    let es = app
        .send(
            Method::PUT,
            "/me/email",
            Some(&account.token),
            Some("es"),
            Some(json!({ "email": "bad" })),
        )
        .await;
    let en = app
        .send(
            Method::PUT,
            "/me/email",
            Some(&account.token),
            Some("en"),
            Some(json!({ "email": "bad" })),
        )
        .await;
    assert_eq!(es.code(), "email.invalid");
    assert!(
        es.message().contains("no es una dirección"),
        "{}",
        es.message()
    );
    assert!(
        en.message().contains("not a valid email"),
        "{}",
        en.message()
    );
    let token = app
        .send(
            Method::POST,
            "/auth/login/mfa",
            None,
            Some("en"),
            Some(json!({ "mfa_token": "x", "code": "1" })),
        )
        .await;
    assert_eq!(token.code(), "mfa.token_invalid");
    assert!(token.message().contains("expired"));
    app.cleanup().await;
}

async fn open_second_session(
    app: &TestApp,
    account: &Account,
    secret: &str,
    offset: i64,
) -> String {
    let mfa_token = challenge(app, account).await;
    let session = login_mfa(app, &mfa_token, &code_at(secret, offset)).await;
    assert_eq!(session.status, StatusCode::OK, "{:?}", session.json());
    session.json()["token"].as_str().unwrap().to_string()
}

async fn me_status(app: &TestApp, token: &str) -> Reply {
    app.send(Method::GET, "/me", Some(token), None, None).await
}

#[tokio::test]
async fn recovering_through_email_revokes_every_earlier_session() {
    let Some(app) = app().await else { return };
    let (account, secret) = enabled_account(&app).await;
    let second = open_second_session(&app, &account, &secret, 1).await;
    assert_eq!(me_status(&app, &second).await.status, StatusCode::OK);
    assert_eq!(me_status(&app, &account.token).await.status, StatusCode::OK);

    let mfa_token = challenge(&app, &account).await;
    let sent = post(
        &app,
        "/auth/login/mfa/email",
        None,
        json!({ "mfa_token": mfa_token }),
    )
    .await;
    assert_eq!(sent.status, StatusCode::OK);
    let recovered = post(
        &app,
        "/auth/login/mfa/recover",
        None,
        json!({ "mfa_token": mfa_token, "code": app.mailer.last_code() }),
    )
    .await;
    assert_eq!(recovered.status, StatusCode::OK, "{:?}", recovered.json());
    let fresh = recovered.json()["token"].as_str().unwrap().to_string();

    for stale in [&second, &account.token] {
        let reply = me_status(&app, stale).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
        assert_eq!(reply.code(), "auth.token_invalid");
    }
    assert_eq!(me_status(&app, &fresh).await.status, StatusCode::OK);
    app.cleanup().await;
}

#[tokio::test]
async fn disabling_two_factor_revokes_the_other_sessions_but_keeps_the_caller() {
    let Some(app) = app().await else { return };
    let (account, secret) = enabled_account(&app).await;
    let second = open_second_session(&app, &account, &secret, 1).await;
    request_disable_code(&app, &account.token).await;
    let disabled = disable_with(&app, &account.token, PASSWORD, &app.mailer.last_code()).await;
    assert_eq!(disabled.status, StatusCode::OK, "{:?}", disabled.json());
    let reply = me_status(&app, &second).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert_eq!(reply.code(), "auth.token_invalid");
    assert_eq!(me_status(&app, &account.token).await.status, StatusCode::OK);
    app.cleanup().await;
}

#[tokio::test]
async fn bad_codes_block_only_their_own_mfa_token() {
    let Some(app) = app().await else { return };
    let (account, secret) = enabled_account(&app).await;
    let burned = challenge(&app, &account).await;
    for _ in 0..5 {
        assert_eq!(
            login_mfa(&app, &burned, "000000").await.code(),
            "mfa.code_invalid"
        );
    }
    let blocked = login_mfa(&app, &burned, &code_at(&secret, 1)).await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    let fresh = challenge(&app, &account).await;
    let allowed = login_mfa(&app, &fresh, &code_at(&secret, 1)).await;
    assert_eq!(allowed.status, StatusCode::OK, "{:?}", allowed.json());
    app.cleanup().await;
}

#[tokio::test]
async fn many_mfa_tokens_still_hit_the_per_user_code_limit() {
    let Some(app) = app().await else { return };
    let (account, secret) = enabled_account(&app).await;
    for _ in 0..4 {
        let token = challenge(&app, &account).await;
        for _ in 0..5 {
            assert_eq!(
                login_mfa(&app, &token, "000000").await.code(),
                "mfa.code_invalid"
            );
        }
    }
    let fresh = challenge(&app, &account).await;
    let blocked = login_mfa(&app, &fresh, &code_at(&secret, 1)).await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.code(), "auth.rate_limited");
    app.cleanup().await;
}

#[tokio::test]
async fn enabling_two_step_answers_while_the_mail_host_is_stuck_and_the_notice_arrives_after() {
    let Some(app) = app().await else { return };
    let account = verified_account(&app).await;
    let setup = post(&app, "/me/mfa/setup", Some(&account.token), json!({})).await;
    let secret = setup.json()["secret"].as_str().unwrap().to_string();
    let before = app.mailer.count();
    app.settle_requests
        .store(false, std::sync::atomic::Ordering::SeqCst);
    app.mailer.block();
    let enabled = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        post(
            &app,
            "/me/mfa/enable",
            Some(&account.token),
            json!({ "password": PASSWORD, "code": code_at(&secret, 0) }),
        ),
    )
    .await
    .expect("the request must not wait for the mail host");
    assert_eq!(enabled.status, StatusCode::OK, "{:?}", enabled.json());
    assert_eq!(app.mailer.count(), before);
    app.mailer.release();
    app.settle().await;
    assert_eq!(app.mailer.count(), before + 1);
    assert!(app.mailer.last().subject.contains("activada"));
    app.cleanup().await;
}

/// The emails that are the answer (the code the user types next) are still
/// sent inside the request, and their failure is still the request's.
#[tokio::test]
async fn a_code_email_that_cannot_be_sent_still_fails_the_request() {
    let Some(app) = app().await else { return };
    let account = account(&app).await;
    app.mailer.fail_with("550 mailbox unavailable");
    let reply = put_email(&app, &account.token, &email_of(&app)).await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.code(), "email.send_failed");
    app.mailer.recover();
    let again = put_email(&app, &account.token, &email_of(&app)).await;
    assert_eq!(again.status, StatusCode::OK, "{:?}", again.json());
    assert_eq!(app.mailer.count(), 1, "the code arrived in the request");
    app.cleanup().await;
}
