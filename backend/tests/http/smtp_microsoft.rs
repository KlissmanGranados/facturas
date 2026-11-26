use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::Row;

use facturas_backend::application::ports::MailSenderRepository;
use facturas_backend::application::ports::{
    DeviceCode, DevicePoll, MicrosoftOAuth, OAuthTokens, RefreshOutcome, SmtpOAuthRepository,
};
use facturas_backend::domain::error::DomainResult;
use facturas_backend::domain::error::ErrorCode;
use facturas_backend::domain::smtp::{AccountSmtp, SmtpAuthMethod, SmtpTls, StoredAccountSmtp};
use facturas_backend::infrastructure::postgres::account_smtp::PgMailSenderRepository;
use facturas_backend::infrastructure::postgres::smtp_oauth::PgSmtpOAuthRepository;

use super::support::{AppOptions, TestApp, app, app_with_microsoft};
use crate::{client_body, invoice_body, owner_with_client};

const ACCESS_0: &str = "access-token-zero-secret";
const REFRESH_0: &str = "refresh-token-zero-secret";
const DEVICE: &str = "device-code-secret-value";

pub(super) struct FakeMs {
    pub(super) polls: Mutex<VecDeque<DevicePoll>>,
    pub(super) poll_calls: AtomicUsize,
    pub(super) refresh_calls: AtomicUsize,
    pub(super) invalid_grant: Mutex<bool>,
}

impl FakeMs {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            polls: Mutex::new(VecDeque::new()),
            poll_calls: AtomicUsize::new(0),
            refresh_calls: AtomicUsize::new(0),
            invalid_grant: Mutex::new(false),
        })
    }
}

#[async_trait]
impl MicrosoftOAuth for FakeMs {
    fn available(&self) -> bool {
        true
    }

    async fn start_device_code(&self) -> DomainResult<DeviceCode> {
        Ok(DeviceCode {
            device_code: DEVICE.into(),
            user_code: "ABCD1234".into(),
            verification_uri: "https://microsoft.com/devicelogin".into(),
            expires_in: 900,
            interval: 5,
        })
    }

    async fn poll(&self, device_code: &str) -> DomainResult<DevicePoll> {
        assert_eq!(device_code, DEVICE);
        self.poll_calls.fetch_add(1, Ordering::SeqCst);
        Ok(self
            .polls
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(DevicePoll::Pending))
    }

    async fn refresh(&self, _refresh_token: &str) -> DomainResult<RefreshOutcome> {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let n = self.refresh_calls.fetch_add(1, Ordering::SeqCst) + 1;
        if *self.invalid_grant.lock().unwrap() {
            return Ok(RefreshOutcome::InvalidGrant);
        }
        Ok(RefreshOutcome::Granted(OAuthTokens {
            access: format!("access-token-{n}-secret"),
            refresh: format!("refresh-token-{n}-secret"),
            expires_in: 3600,
            email: None,
        }))
    }
}

pub(super) fn granted() -> DevicePoll {
    DevicePoll::Granted(OAuthTokens {
        access: ACCESS_0.into(),
        refresh: REFRESH_0.into(),
        expires_in: 3600,
        email: Some("ana@outlook.com".into()),
    })
}

pub(super) async fn microsoft_app() -> Option<(TestApp, Arc<FakeMs>)> {
    let ms = FakeMs::new();
    let app = app_with_microsoft(AppOptions::default(), ms.clone()).await?;
    Some((app, ms))
}

pub(super) async fn owner(app: &TestApp, name: &str) -> (i64, String) {
    let (_, admin_token) = app.admin().await;
    app.user(&admin_token, name).await
}

fn list_path(id: i64) -> String {
    format!("/accounts/{id}/mail-senders")
}

fn path(id: i64, sender: i64, tail: &str) -> String {
    format!("/accounts/{id}/mail-senders/{sender}{tail}")
}

/// Creates a not yet connected Microsoft sender with the body the web sends.
pub(super) async fn microsoft_sender(app: &TestApp, id: i64, token: &str, name: &str) -> i64 {
    let reply = app
        .send(
            Method::POST,
            &list_path(id),
            Some(token),
            Some("en"),
            Some(json!({
                "name": name, "host": "smtp-mail.outlook.com", "port": 587, "tls": "starttls",
                "username": "", "from_email": "", "from_name": "Ana", "enabled": false,
                "auth_method": "microsoft"
            })),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    let json = reply.json();
    assert_eq!(json["auth_method"], "microsoft");
    assert!(json["oauth_status"].is_null() && json["oauth_email"].is_null());
    assert_eq!(json["enabled"], false);
    json["id"].as_i64().unwrap()
}

async fn post(
    app: &TestApp,
    id: i64,
    sender: i64,
    token: &str,
    tail: &str,
    body: Option<Value>,
) -> Value {
    let reply = app
        .send(
            Method::POST,
            &path(id, sender, tail),
            Some(token),
            Some("en"),
            body,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

/// The sender as the list shows it.
async fn listed(app: &TestApp, id: i64, token: &str, sender: i64) -> Value {
    let list = app
        .send(Method::GET, &list_path(id), Some(token), None, None)
        .await
        .json();
    list["senders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == sender)
        .cloned()
        .expect("the sender is listed")
}

/// Makes the next poll allowed now (instead of sleeping the interval).
async fn make_poll_due(app: &TestApp, session: &str) {
    sqlx::query(
        "UPDATE smtp_oauth_sessions SET next_poll_at = now() - interval '1 second' WHERE id = $1",
    )
    .bind(session)
    .execute(&app.pool)
    .await
    .unwrap();
}

pub(super) async fn connect(
    app: &TestApp,
    ms: &FakeMs,
    id: i64,
    sender: i64,
    token: &str,
) -> Value {
    let started = post(app, id, sender, token, "/microsoft/connect", None).await;
    let session = started["session_id"].as_str().unwrap().to_string();
    ms.polls.lock().unwrap().push_back(granted());
    make_poll_due(app, &session).await;
    let polled = post(
        app,
        id,
        sender,
        token,
        "/microsoft/poll",
        Some(json!({ "session_id": session })),
    )
    .await;
    assert_eq!(polled["status"], "connected", "{polled}");
    polled
}

pub(super) async fn expire_access_token(app: &TestApp, sender: i64) {
    sqlx::query("UPDATE mail_senders SET oauth_access_expires_at = now() + interval '1 minute' WHERE id = $1")
        .bind(sender)
        .execute(&app.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_list_reports_whether_microsoft_is_available_and_connecting_without_it_is_503() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app, "ana").await;
    let get = app
        .send(Method::GET, &list_path(id), Some(&token), None, None)
        .await;
    assert_eq!(get.status, StatusCode::OK);
    assert_eq!(get.json()["microsoft_available"], false);
    // A Microsoft sender cannot be created while the server cannot connect it.
    let created = app
        .send(
            Method::POST,
            &list_path(id),
            Some(&token),
            Some("en"),
            Some(json!({"name": "Outlook", "auth_method": "microsoft"})),
        )
        .await;
    assert_eq!(created.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(created.code(), "smtp.microsoft_unavailable");
    let password = app
        .send(
            Method::POST,
            &list_path(id),
            Some(&token),
            None,
            Some(json!({
                "name": "Gmail", "host": "smtp.gmail.com", "port": 587, "tls": "starttls",
                "username": "ana@gmail.com", "password": "pw", "from_email": "ana@gmail.com",
                "enabled": true
            })),
        )
        .await;
    assert_eq!(
        password.status,
        StatusCode::CREATED,
        "{:?}",
        password.json()
    );
    assert_eq!(password.json()["auth_method"], "password");
    let sender = password.json()["id"].as_i64().unwrap();
    let connect = app
        .send(
            Method::POST,
            &path(id, sender, "/microsoft/connect"),
            Some(&token),
            Some("en"),
            None,
        )
        .await;
    assert_eq!(connect.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(connect.code(), "smtp.microsoft_unavailable");

    let Some((app, _)) = microsoft_app().await else {
        return;
    };
    let (id, token) = owner(&app, "bea").await;
    let get = app
        .send(Method::GET, &list_path(id), Some(&token), None, None)
        .await;
    assert_eq!(get.json()["microsoft_available"], true);
}

#[tokio::test]
async fn an_unconnected_microsoft_sender_accepts_the_web_body_and_is_listed_unconnected() {
    let Some((app, _)) = microsoft_app().await else {
        return;
    };
    let (id, token) = owner(&app, "ana").await;
    let sender = microsoft_sender(&app, id, &token, "Outlook").await;
    let item = listed(&app, id, &token, sender).await;
    assert_eq!(item["name"], "Outlook");
    assert_eq!(item["is_default"], true, "the first sender is the default");
    assert_eq!(item["host"], "smtp-mail.outlook.com");
    assert_eq!(item["port"], 587);
    assert_eq!(item["tls"], "starttls");
    assert_eq!(item["from_name"], "Ana");
    assert_eq!(item["enabled"], false);
    assert!(item["oauth_status"].is_null());
    // Not connected: it cannot send, and the test email says to reconnect.
    let test = app
        .send(
            Method::POST,
            &path(id, sender, "/test"),
            Some(&token),
            Some("en"),
            Some(json!({"to": "dest@example.com"})),
        )
        .await;
    assert_eq!(test.code(), "smtp.microsoft_reconnect_required");
    assert_eq!(app.account_mailer.count(), 0);
    // A PUT of the placeholder (no mailbox yet) keeps working: name, name
    // and enabled editable, the empty sender address is not validated.
    let put = app
        .send(
            Method::PUT,
            &path(id, sender, ""),
            Some(&token),
            None,
            Some(json!({
                "name": "Outlook 2", "host": "smtp-mail.outlook.com", "port": 587,
                "tls": "starttls", "username": "", "from_email": "", "from_name": "Ana",
                "enabled": false
            })),
        )
        .await;
    assert_eq!(put.status, StatusCode::OK, "{:?}", put.json());
    assert_eq!(put.json()["name"], "Outlook 2");
}

#[tokio::test]
async fn the_device_flow_connects_a_mailbox_and_never_exposes_or_stores_tokens_in_clear() {
    let Some((app, ms)) = microsoft_app().await else {
        return;
    };
    let (id, token) = owner(&app, "ana").await;
    let sender = microsoft_sender(&app, id, &token, "Outlook").await;
    let started = post(&app, id, sender, &token, "/microsoft/connect", None).await;
    assert_eq!(started["user_code"], "ABCD1234");
    assert_eq!(
        started["verification_uri"],
        "https://microsoft.com/devicelogin"
    );
    assert_eq!(started["interval"], 5);
    assert!(started["expires_at"].is_string());
    let session = started["session_id"].as_str().unwrap().to_string();
    assert!(!started.to_string().contains(DEVICE));
    let stored: Vec<u8> =
        sqlx::query("SELECT device_code_sealed FROM smtp_oauth_sessions WHERE id = $1")
            .bind(&session)
            .fetch_one(&app.pool)
            .await
            .unwrap()
            .get(0);
    assert!(!String::from_utf8_lossy(&stored).contains(DEVICE));

    // Too early: pending, and Microsoft is not asked.
    let early = post(
        &app,
        id,
        sender,
        &token,
        "/microsoft/poll",
        Some(json!({"session_id": session})),
    )
    .await;
    assert_eq!(early["status"], "pending");
    assert!(early["sender"].is_null());
    assert_eq!(ms.poll_calls.load(Ordering::SeqCst), 0);

    ms.polls.lock().unwrap().push_back(granted());
    make_poll_due(&app, &session).await;
    let done = post(
        &app,
        id,
        sender,
        &token,
        "/microsoft/poll",
        Some(json!({"session_id": session})),
    )
    .await;
    assert_eq!(done["status"], "connected");
    let smtp = &done["sender"];
    assert_eq!(
        (smtp["id"].as_i64(), smtp["name"].as_str()),
        (Some(sender), Some("Outlook"))
    );
    assert_eq!(smtp["is_default"], true);
    assert_eq!(smtp["host"], "smtp-mail.outlook.com");
    assert_eq!(smtp["port"], 587);
    assert_eq!(smtp["tls"], "starttls");
    assert_eq!(smtp["username"], "ana@outlook.com");
    assert_eq!(smtp["from_email"], "ana@outlook.com");
    assert_eq!(smtp["enabled"], true);
    assert_eq!(smtp["password_set"], false);
    assert_eq!(smtp["auth_method"], "microsoft");
    assert_eq!(smtp["oauth_email"], "ana@outlook.com");
    assert_eq!(smtp["oauth_status"], "connected");

    let get = app
        .send(Method::GET, &list_path(id), Some(&token), None, None)
        .await;
    let text = String::from_utf8_lossy(&get.bytes).to_string();
    for secret in [ACCESS_0, REFRESH_0, DEVICE] {
        assert!(!text.contains(secret), "{text}");
        assert!(!done.to_string().contains(secret));
    }
    let object = get.json()["senders"][0].clone();
    for key in object.as_object().unwrap().keys() {
        assert!(
            !["access", "refresh", "device", "token"]
                .iter()
                .any(|word| key.contains(word)),
            "{key}"
        );
    }
    let row = sqlx::query("SELECT oauth_refresh_sealed, oauth_access_sealed, password_sealed FROM mail_senders WHERE id = $1")
        .bind(sender)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let refresh: Vec<u8> = row.get("oauth_refresh_sealed");
    let access: Vec<u8> = row.get("oauth_access_sealed");
    assert!(!String::from_utf8_lossy(&refresh).contains(REFRESH_0));
    assert!(!String::from_utf8_lossy(&access).contains(ACCESS_0));
    assert!(row.get::<Option<Vec<u8>>, _>("password_sealed").is_none());
    let sessions: i64 =
        sqlx::query("SELECT count(*) FROM smtp_oauth_sessions WHERE sender_id = $1")
            .bind(sender)
            .fetch_one(&app.pool)
            .await
            .unwrap()
            .get(0);
    assert_eq!(sessions, 0);
}

#[tokio::test]
async fn sessions_and_endpoints_are_bound_to_the_owner() {
    let Some((app, ms)) = microsoft_app().await else {
        return;
    };
    let (_, admin_token) = app.admin().await;
    let (id, token) = app.user(&admin_token, "ana").await;
    let (other_id, other_token) = app.user(&admin_token, "bob").await;
    let sender = microsoft_sender(&app, id, &token, "Outlook").await;
    let other_sender = microsoft_sender(&app, other_id, &other_token, "Outlook").await;
    let second = microsoft_sender(&app, id, &token, "Segundo").await;
    let started = post(&app, id, sender, &token, "/microsoft/connect", None).await;
    let session = started["session_id"].as_str().unwrap();
    make_poll_due(&app, session).await;
    // Another sender of the same account cannot poll this session.
    let wrong = app
        .send(
            Method::POST,
            &path(id, second, "/microsoft/poll"),
            Some(&token),
            Some("en"),
            Some(json!({"session_id": session})),
        )
        .await;
    assert_eq!(wrong.status, StatusCode::NOT_FOUND);
    assert_eq!(wrong.code(), "smtp.microsoft_session_not_found");
    // A sender of another account is not found, whoever asks.
    for (method, tail) in [
        (Method::POST, "/microsoft/connect"),
        (Method::DELETE, "/microsoft"),
    ] {
        let reply = app
            .send(
                method,
                &path(id, other_sender, tail),
                Some(&token),
                Some("en"),
                None,
            )
            .await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{tail}");
        assert_eq!(reply.code(), "mail_sender.not_found");
    }
    // Another owner polling their own account with this session id.
    let reply = app
        .send(
            Method::POST,
            &path(other_id, other_sender, "/microsoft/poll"),
            Some(&other_token),
            Some("en"),
            Some(json!({"session_id": session})),
        )
        .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(reply.code(), "smtp.microsoft_session_not_found");
    // Another user on this account's path.
    for (method, tail, body) in [
        (Method::POST, "/microsoft/connect", None),
        (
            Method::POST,
            "/microsoft/poll",
            Some(json!({"session_id": session})),
        ),
        (Method::DELETE, "/microsoft", None),
    ] {
        let reply = app
            .send(
                method,
                &path(id, sender, tail),
                Some(&other_token),
                None,
                body,
            )
            .await;
        assert!(
            reply.status == StatusCode::FORBIDDEN || reply.status == StatusCode::NOT_FOUND,
            "{tail}: {}",
            reply.status
        );
    }
    assert_eq!(ms.poll_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn disconnecting_drops_the_tokens_and_disables_the_account_and_a_password_can_follow() {
    let Some((app, ms)) = microsoft_app().await else {
        return;
    };
    let (id, token) = owner(&app, "ana").await;
    let sender = microsoft_sender(&app, id, &token, "Outlook").await;
    connect(&app, &ms, id, sender, &token).await;
    let del = app
        .send(
            Method::DELETE,
            &path(id, sender, "/microsoft"),
            Some(&token),
            None,
            None,
        )
        .await;
    assert_eq!(del.status, StatusCode::NO_CONTENT);
    let get = listed(&app, id, &token, sender).await;
    assert_eq!(get["auth_method"], "password");
    assert_eq!(get["enabled"], false);
    assert!(get["oauth_email"].is_null() && get["oauth_status"].is_null());
    let row = sqlx::query("SELECT oauth_refresh_sealed, oauth_access_sealed, oauth_access_expires_at FROM mail_senders WHERE id = $1")
        .bind(sender)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert!(row.get::<Option<Vec<u8>>, _>(0).is_none());
    assert!(row.get::<Option<Vec<u8>>, _>(1).is_none());
    // With the OAuth fixing gone, a regular server can be saved again.
    let put = app
        .send(
            Method::PUT,
            &path(id, sender, ""),
            Some(&token),
            None,
            Some(json!({
                "name": "Outlook", "host": "smtp.example.com", "port": 587, "tls": "starttls",
                "username": "ana", "password": "pw", "from_email": "ana@example.com",
                "from_name": "Ana", "enabled": true
            })),
        )
        .await;
    assert_eq!(put.status, StatusCode::OK, "{:?}", put.json());
    assert_eq!(put.json()["auth_method"], "password");
}

#[tokio::test]
async fn a_connected_config_fixes_host_port_tls_and_user_but_edits_name_and_enabled() {
    let Some((app, ms)) = microsoft_app().await else {
        return;
    };
    let (id, token) = owner(&app, "ana").await;
    let sender = microsoft_sender(&app, id, &token, "Outlook").await;
    connect(&app, &ms, id, sender, &token).await;
    let body = |host: &str| {
        json!({
            "name": "Outlook", "host": host, "port": 587, "tls": "starttls", "username": "ana@outlook.com",
            "password": "typed", "from_email": "ana@outlook.com", "from_name": "Ana P",
            "enabled": false
        })
    };
    let bad = app
        .send(
            Method::PUT,
            &path(id, sender, ""),
            Some(&token),
            Some("en"),
            Some(body("smtp.example.com")),
        )
        .await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad.code(), "smtp.microsoft_fixed");
    let ok = app
        .send(
            Method::PUT,
            &path(id, sender, ""),
            Some(&token),
            None,
            Some(body("smtp-mail.outlook.com")),
        )
        .await;
    assert_eq!(ok.status, StatusCode::OK, "{:?}", ok.json());
    let json = ok.json();
    assert_eq!(json["from_name"], "Ana P");
    assert_eq!(json["enabled"], false);
    assert_eq!(json["auth_method"], "microsoft");
    assert_eq!(json["password_set"], false);
    assert_eq!(json["oauth_status"], "connected");
}

#[tokio::test]
async fn concurrent_sends_refresh_once_and_the_rotated_token_is_what_the_mailer_gets() {
    let Some((app, ms)) = microsoft_app().await else {
        return;
    };
    let (id, token) = owner(&app, "ana").await;
    let sender = microsoft_sender(&app, id, &token, "Outlook").await;
    connect(&app, &ms, id, sender, &token).await;
    expire_access_token(&app, sender).await;
    let before: Vec<u8> =
        sqlx::query("SELECT oauth_refresh_sealed FROM mail_senders WHERE id = $1")
            .bind(sender)
            .fetch_one(&app.pool)
            .await
            .unwrap()
            .get(0);
    let test_path = path(id, sender, "/test");
    let mut sends = Vec::new();
    for _ in 0..4 {
        sends.push(app.send(
            Method::POST,
            &test_path,
            Some(&token),
            None,
            Some(json!({"to": "dest@example.com"})),
        ));
    }
    for reply in futures_util::future::join_all(sends).await {
        assert_eq!(reply.status, StatusCode::NO_CONTENT, "{:?}", reply.json());
    }
    assert_eq!(ms.refresh_calls.load(Ordering::SeqCst), 1, "single flight");
    let built = app.factory.built.lock().unwrap().clone();
    assert_eq!(built.len(), 4);
    assert!(built.iter().all(|(smtp, secret)| {
        smtp.auth_method == facturas_backend::domain::smtp::SmtpAuthMethod::Microsoft
            && secret.as_deref() == Some("access-token-1-secret")
    }));
    let after: Vec<u8> = sqlx::query("SELECT oauth_refresh_sealed FROM mail_senders WHERE id = $1")
        .bind(sender)
        .fetch_one(&app.pool)
        .await
        .unwrap()
        .get(0);
    assert_ne!(before, after, "the rotated refresh token was stored");
    assert!(!String::from_utf8_lossy(&after).contains("refresh-token-1-secret"));
}

#[tokio::test]
async fn a_revoked_grant_fails_the_invoice_email_with_a_typed_error_and_keeps_the_invoice() {
    let Some((app, ms)) = microsoft_app().await else {
        return;
    };
    let (_, admin_token) = app.admin().await;
    let (id, token, client_id) = owner_with_client(&app, &admin_token, "ana").await;
    let mut client = client_body("Acme", "j-123");
    client["billing_email"] = json!("billing@acme.test");
    let put = app
        .send(
            Method::PUT,
            &format!("/accounts/{id}/clients/{client_id}"),
            Some(&token),
            None,
            Some(client),
        )
        .await;
    assert_eq!(put.status, StatusCode::OK);
    let created = app
        .send(
            Method::POST,
            &format!("/accounts/{id}/invoices"),
            Some(&token),
            None,
            Some(invoice_body("000001", "2026-11-20", client_id)),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let invoice_id = created.json()["id"].clone();
    let sender = microsoft_sender(&app, id, &token, "Outlook").await;
    connect(&app, &ms, id, sender, &token).await;
    expire_access_token(&app, sender).await;
    *ms.invalid_grant.lock().unwrap() = true;

    let send = app
        .send(
            Method::POST,
            &format!("/accounts/{id}/invoices/{invoice_id}/email"),
            Some(&token),
            Some("en"),
            None,
        )
        .await;
    assert_eq!(send.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(send.code(), "smtp.microsoft_reconnect_required");
    assert!(send.message().contains("Reconnect"), "{}", send.message());
    let invoice = app
        .send(
            Method::GET,
            &format!("/accounts/{id}/invoices/{invoice_id}"),
            Some(&token),
            None,
            None,
        )
        .await;
    assert_eq!(invoice.status, StatusCode::OK, "the invoice is kept");
    let json = invoice.json();
    assert!(json["emailed_at"].is_null());
    assert_eq!(json["email_error"], "smtp.microsoft_reconnect_required");
    let smtp = listed(&app, id, &token, sender).await;
    assert_eq!(smtp["oauth_status"], "reconnect_required");
    assert_eq!(smtp["auth_method"], "microsoft");
    assert_eq!(app.account_mailer.count(), 0);
    // Reconnecting restores it.
    *ms.invalid_grant.lock().unwrap() = false;
    connect(&app, &ms, id, sender, &token).await;
    let smtp = listed(&app, id, &token, sender).await;
    assert_eq!(smtp["oauth_status"], "connected");
}

#[tokio::test]
async fn the_database_lock_makes_a_second_holder_wait() {
    let Some((app, ms)) = microsoft_app().await else {
        return;
    };
    let (id, token) = owner(&app, "ana").await;
    let sender = microsoft_sender(&app, id, &token, "Outlook").await;
    let other = microsoft_sender(&app, id, &token, "Otro").await;
    connect(&app, &ms, id, sender, &token).await;
    connect(&app, &ms, id, other, &token).await;
    let repository = Arc::new(PgSmtpOAuthRepository::new(app.pool.clone()));
    let first = repository
        .lock_tokens(id, sender)
        .await
        .unwrap()
        .expect("tokens");
    // Another sender's tokens are not held by it.
    let free = tokio::time::timeout(Duration::from_secs(2), repository.lock_tokens(id, other))
        .await
        .expect("a different sender does not wait")
        .unwrap();
    assert!(free.is_some());
    drop(free);
    let waiting = {
        let repository = repository.clone();
        tokio::spawn(async move { repository.lock_tokens(id, sender).await.unwrap().is_some() })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!waiting.is_finished(), "the row lock is held");
    first
        .store(vec![1; 40], vec![2; 40], chrono::Utc::now())
        .await
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .expect("released after the commit")
            .unwrap()
    );
}

#[tokio::test]
async fn password_configs_and_gmail_style_saves_are_unchanged() {
    let Some(app) = app().await else { return };
    let (id, token) = owner(&app, "ana").await;
    let put = app
        .send(
            Method::POST,
            &list_path(id),
            Some(&token),
            None,
            Some(json!({
                "name": "Gmail", "host": "smtp.gmail.com", "port": 587, "tls": "starttls",
                "username": "ana@gmail.com", "password": "app-pass", "from_email": "ana@gmail.com",
                "from_name": "", "enabled": true
            })),
        )
        .await;
    assert_eq!(put.status, StatusCode::CREATED, "{:?}", put.json());
    let json = put.json();
    assert_eq!(json["auth_method"], "password");
    assert_eq!(json["password_set"], true);
}

#[tokio::test]
async fn a_password_save_cannot_overwrite_a_connected_microsoft_row() {
    let Some((app, ms)) = microsoft_app().await else {
        return;
    };
    let (id, token) = owner(&app, "ana").await;
    let sender = microsoft_sender(&app, id, &token, "Outlook").await;
    connect(&app, &ms, id, sender, &token).await;
    // What a PUT that read the row before the connect would write.
    let stale = StoredAccountSmtp {
        smtp: AccountSmtp {
            host: "evil.example".into(),
            port: 25,
            tls: SmtpTls::None,
            username: "ana".into(),
            from_email: "ana@example.com".into(),
            from_name: String::new(),
            enabled: true,
            password_set: true,
            auth_method: SmtpAuthMethod::Password,
            oauth_email: None,
            oauth_status: None,
        },
        sealed_password: Some(vec![1, 2, 3]),
    };
    let error = PgMailSenderRepository::new(app.pool.clone())
        .update(id, sender, "Outlook", &stale)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::SmtpMicrosoftFixed);
    let row = sqlx::query(
        "SELECT host, port, auth_method, password_sealed FROM mail_senders WHERE id = $1",
    )
    .bind(sender)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(row.get::<String, _>("host"), "smtp-mail.outlook.com");
    assert_eq!(row.get::<i32, _>("port"), 587);
    assert_eq!(row.get::<String, _>("auth_method"), "microsoft");
    assert!(row.get::<Option<Vec<u8>>, _>("password_sealed").is_none());
}
