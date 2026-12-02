use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::support::{PASSWORD, Reply, TestApp, app};

struct Account {
    id: i64,
    token: String,
}

async fn account(app: &TestApp, name: &str) -> Account {
    let (_, admin_token) = app.admin().await;
    user(app, &admin_token, name).await
}

async fn user(app: &TestApp, admin_token: &str, name: &str) -> Account {
    let (id, token) = app.user(admin_token, name).await;
    Account { id, token }
}

async fn post(app: &TestApp, path: &str, token: Option<&str>, body: Value) -> Reply {
    app.send(Method::POST, path, token, None, Some(body)).await
}

async fn start(app: &TestApp, account: &Account, password: &str) -> Reply {
    post(
        app,
        "/me/passkeys/register/start",
        Some(&account.token),
        json!({ "password": password }),
    )
    .await
}

async fn finish(app: &TestApp, account: &Account, challenge_id: &str, name: &str) -> Reply {
    post(
        app,
        "/me/passkeys/register/finish",
        Some(&account.token),
        json!({ "challenge_id": challenge_id, "name": name, "credential": { "id": "x" } }),
    )
    .await
}

/// Stores a passkey with a fresh credential id (the column is unique database-wide).
async fn add_passkey(app: &TestApp, account: &Account, name: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "INSERT INTO user_passkeys (user_id, credential_id, passkey, name) \
         VALUES ($1, $2, '{}'::jsonb, $3) RETURNING id",
    )
    .bind(account.id)
    .bind(uuid::Uuid::new_v4().as_bytes().to_vec())
    .bind(name)
    .fetch_one(&app.pool)
    .await
    .unwrap()
}

async fn challenges_of(app: &TestApp, account: &Account) -> i64 {
    sqlx::query_scalar::<_, i64>("SELECT count(*) FROM webauthn_challenges WHERE user_id = $1")
        .bind(account.id)
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_management_routes_need_a_session() {
    let Some(app) = app().await else { return };
    for (method, path) in [
        (Method::GET, "/me/passkeys"),
        (Method::POST, "/me/passkeys/register/start"),
        (Method::POST, "/me/passkeys/register/finish"),
        (Method::DELETE, "/me/passkeys/1"),
    ] {
        let reply = app
            .send(method.clone(), path, None, None, Some(json!({})))
            .await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{method} {path}");
    }
    app.cleanup().await;
}

#[tokio::test]
async fn starting_needs_the_password_and_returns_discoverable_creation_options() {
    let Some(app) = app().await else { return };
    let ana = account(&app, "ana").await;

    let wrong = start(&app, &ana, "not-the-password").await;
    assert_eq!(wrong.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(wrong.code(), "passkey.password_invalid");
    assert_eq!(challenges_of(&app, &ana).await, 0);

    let existing = add_passkey(&app, &ana, "Old phone").await;
    assert!(existing > 0);
    let reply = start(&app, &ana, PASSWORD).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let body = reply.json();
    assert!(body["challenge_id"].as_str().is_some());
    let options = &body["options"]["publicKey"];
    assert_eq!(options["rp"]["id"], "localhost");
    assert_eq!(options["authenticatorSelection"]["residentKey"], "required");
    assert_eq!(
        options["authenticatorSelection"]["requireResidentKey"],
        true
    );
    assert_eq!(
        options["authenticatorSelection"]["userVerification"],
        "required"
    );
    assert_eq!(options["excludeCredentials"].as_array().unwrap().len(), 1);
    assert_eq!(challenges_of(&app, &ana).await, 1);
    app.cleanup().await;
}

#[tokio::test]
async fn finishing_rejects_bad_names_unknown_expired_and_foreign_challenges() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let ana = user(&app, &admin_token, "ana").await;
    let bia = user(&app, &admin_token, "bia").await;
    let challenge = start(&app, &ana, PASSWORD).await.json()["challenge_id"]
        .as_str()
        .unwrap()
        .to_string();

    for name in ["", "   ", &"x".repeat(61)] {
        let reply = finish(&app, &ana, &challenge, name).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(reply.code(), "passkey.name_invalid");
    }
    assert_eq!(challenges_of(&app, &ana).await, 1, "a bad name keeps it");

    let foreign = finish(&app, &bia, &challenge, "Mine").await;
    assert_eq!(foreign.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(foreign.code(), "passkey.challenge_invalid");

    for id in ["not-a-uuid", "00000000-0000-4000-8000-000000000000"] {
        let reply = finish(&app, &ana, id, "Mine").await;
        assert_eq!(reply.code(), "passkey.challenge_invalid", "{id}");
    }

    let expired = start(&app, &ana, PASSWORD).await.json()["challenge_id"]
        .as_str()
        .unwrap()
        .to_string();
    sqlx::query(
        "UPDATE webauthn_challenges SET expires_at = now() - interval '1 second' \
         WHERE id = $1::uuid",
    )
    .bind(&expired)
    .execute(&app.pool)
    .await
    .unwrap();
    let late = finish(&app, &ana, &expired, "Mine").await;
    assert_eq!(late.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(late.code(), "passkey.challenge_invalid");
    app.cleanup().await;
}

#[tokio::test]
async fn a_challenge_that_fails_verification_is_spent() {
    let Some(app) = app().await else { return };
    let ana = account(&app, "ana").await;
    let challenge = start(&app, &ana, PASSWORD).await.json()["challenge_id"]
        .as_str()
        .unwrap()
        .to_string();
    let first = finish(&app, &ana, &challenge, "Phone").await;
    assert_eq!(first.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(first.code(), "passkey.registration_failed");
    let second = finish(&app, &ana, &challenge, "Phone").await;
    assert_eq!(second.code(), "passkey.challenge_invalid");
    let listed = app
        .send(Method::GET, "/me/passkeys", Some(&ana.token), None, None)
        .await;
    assert_eq!(listed.json(), json!([]));
    app.cleanup().await;
}

#[tokio::test]
async fn listing_and_deleting_only_touch_the_own_passkeys() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let ana = user(&app, &admin_token, "ana").await;
    let bia = user(&app, &admin_token, "bia").await;
    let mine = add_passkey(&app, &ana, "Phone").await;
    let theirs = add_passkey(&app, &bia, "Laptop").await;

    let listed = app
        .send(Method::GET, "/me/passkeys", Some(&ana.token), None, None)
        .await;
    assert_eq!(listed.status, StatusCode::OK);
    let body = listed.json();
    let items = body.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], mine);
    assert_eq!(items[0]["name"], "Phone");
    assert!(items[0]["created_at"].is_string());
    assert_eq!(items[0]["last_used_at"], Value::Null);
    let mut keys: Vec<&String> = items[0].as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["created_at", "id", "last_used_at", "name"]);

    let foreign = app
        .send(
            Method::DELETE,
            &format!("/me/passkeys/{theirs}"),
            Some(&ana.token),
            None,
            None,
        )
        .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    assert_eq!(foreign.code(), "passkey.not_found");

    let deleted = app
        .send(
            Method::DELETE,
            &format!("/me/passkeys/{mine}"),
            Some(&ana.token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let again = app
        .send(
            Method::DELETE,
            &format!("/me/passkeys/{mine}"),
            Some(&ana.token),
            None,
            None,
        )
        .await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);

    let remaining = app
        .send(Method::GET, "/me/passkeys", Some(&bia.token), None, None)
        .await;
    assert_eq!(remaining.json().as_array().unwrap().len(), 1);
    app.cleanup().await;
}

#[tokio::test]
async fn the_user_reports_whether_it_has_passkeys() {
    let Some(app) = app().await else { return };
    let ana = account(&app, "ana").await;
    let before = app
        .send(Method::GET, "/me", Some(&ana.token), None, None)
        .await;
    assert_eq!(before.json()["has_passkeys"], false);
    add_passkey(&app, &ana, "Phone").await;
    let after = app
        .send(Method::GET, "/me", Some(&ana.token), None, None)
        .await;
    assert_eq!(after.json()["has_passkeys"], true);
    app.cleanup().await;
}

// --- sign-in ---------------------------------------------------------------

use webauthn_authenticator_rs::WebauthnAuthenticator;
use webauthn_authenticator_rs::softpasskey::SoftPasskey;
use webauthn_rs::prelude::{
    CreationChallengeResponse, PublicKeyCredential, RegisterPublicKeyCredential,
    RequestChallengeResponse, Url,
};

const LOGIN_START: &str = "/auth/login/passkey/start";
const LOGIN_FINISH: &str = "/auth/login/passkey/finish";

async fn login_start(app: &TestApp) -> Reply {
    post(app, LOGIN_START, None, json!({})).await
}

async fn login_finish(app: &TestApp, challenge_id: &str, credential: Value) -> Reply {
    post(
        app,
        LOGIN_FINISH,
        None,
        json!({ "challenge_id": challenge_id, "credential": credential }),
    )
    .await
}

#[tokio::test]
async fn starting_a_login_is_public_and_asks_for_a_discoverable_verified_credential() {
    let Some(app) = app().await else { return };
    let reply = login_start(&app).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let body = reply.json();
    assert!(uuid::Uuid::parse_str(body["challenge_id"].as_str().unwrap()).is_ok());
    let options = &body["options"]["publicKey"];
    assert_eq!(options["userVerification"], "required");
    assert_eq!(options["rpId"], "localhost");
    assert!(
        options["allowCredentials"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
    assert!(options["challenge"].is_string());
    assert!(body["options"].get("mediation").is_none());
    let stored: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM webauthn_challenges WHERE id = $1::uuid AND kind = 'authentication' AND user_id IS NULL",
    )
    .bind(body["challenge_id"].as_str().unwrap())
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(stored, 1);
    app.cleanup().await;
}

#[tokio::test]
async fn finishing_rejects_unknown_challenges_and_garbage_credentials() {
    let Some(app) = app().await else { return };
    let unknown = login_finish(&app, &uuid::Uuid::new_v4().to_string(), json!({"id": "x"})).await;
    assert_eq!(unknown.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown.code(), "passkey.challenge_invalid");

    let not_a_uuid = login_finish(&app, "nope", json!({})).await;
    assert_eq!(not_a_uuid.code(), "passkey.challenge_invalid");

    let offer = login_start(&app).await.json();
    let garbage = login_finish(
        &app,
        offer["challenge_id"].as_str().unwrap(),
        json!({"id": "x"}),
    )
    .await;
    assert_eq!(garbage.status, StatusCode::UNAUTHORIZED);
    assert_eq!(garbage.code(), "passkey.authentication_failed");
    // The challenge was spent by the failed attempt.
    let again = login_finish(
        &app,
        offer["challenge_id"].as_str().unwrap(),
        json!({"id": "x"}),
    )
    .await;
    assert_eq!(again.code(), "passkey.challenge_invalid");
    app.cleanup().await;
}

fn origin() -> Url {
    Url::parse("http://localhost:8081").unwrap()
}

/// The software authenticator has no resident keys, user verification flag
/// negotiation or user handle: the test asks for what it supports and adds the
/// handle the way a real discoverable credential would carry it.
fn registration_options(options: &Value) -> CreationChallengeResponse {
    let mut options = options.clone();
    let selection = options
        .pointer_mut("/publicKey/authenticatorSelection")
        .unwrap();
    selection["requireResidentKey"] = json!(false);
    selection["residentKey"] = json!("discouraged");
    serde_json::from_value(options).unwrap()
}

fn assertion_json(credential: &PublicKeyCredential, user_id: i64) -> Value {
    let mut value = serde_json::to_value(credential).unwrap();
    let handle = facturas_backend::domain::passkey::user_handle(user_id);
    value["response"]["userHandle"] = json!(base64_url(handle.as_bytes()));
    value
}

fn base64_url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n =
            chunk.iter().fold(0u32, |acc, b| (acc << 8) | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

#[tokio::test]
async fn a_registered_passkey_signs_in_without_password_or_totp() {
    let Some(app) = app().await else { return };
    let ana = account(&app, "ana").await;
    let mut device = WebauthnAuthenticator::new(SoftPasskey::new(true));

    let offer = start(&app, &ana, PASSWORD).await.json();
    let registration: RegisterPublicKeyCredential = device
        .do_registration(origin(), registration_options(&offer["options"]))
        .unwrap();
    let registered = post(
        &app,
        "/me/passkeys/register/finish",
        Some(&ana.token),
        json!({
            "challenge_id": offer["challenge_id"],
            "name": "Soft key",
            "credential": registration,
        }),
    )
    .await;
    assert_eq!(
        registered.status,
        StatusCode::CREATED,
        "{:?}",
        registered.json()
    );
    // Turn two-step verification on: the passkey must skip it.
    sqlx::query("UPDATE users SET mfa_enabled_at = now() WHERE id = $1")
        .bind(ana.id)
        .execute(&app.pool)
        .await
        .unwrap();
    let password_login = app.login_reply(&app.username("ana"), PASSWORD).await;
    assert_eq!(password_login.json()["mfa_required"], true);

    let challenge = login_start(&app).await.json();
    let mut request = challenge["options"].clone();
    let credential_id = sqlx::query_scalar::<_, Vec<u8>>(
        "SELECT credential_id FROM user_passkeys WHERE user_id = $1",
    )
    .bind(ana.id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    request["publicKey"]["allowCredentials"] = json!([{
        "type": "public-key",
        "id": base64_url(&credential_id),
    }]);
    let request: RequestChallengeResponse = serde_json::from_value(request).unwrap();
    let assertion = device.do_authentication(origin(), request).unwrap();

    let reply = login_finish(
        &app,
        challenge["challenge_id"].as_str().unwrap(),
        assertion_json(&assertion, ana.id),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let body = reply.json();
    assert!(body.get("mfa_required").is_none());
    assert!(body["token"].as_str().is_some());
    assert!(body["refresh_token"].as_str().is_some());
    assert!(body["expires_at"].as_str().is_some());
    assert_eq!(body["user"]["id"], ana.id);
    let cookie = reply.headers.get("set-cookie").unwrap().to_str().unwrap();
    assert!(cookie.starts_with("facturador_refresh="), "{cookie}");
    assert!(cookie.contains("HttpOnly"));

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

    let used: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT last_used_at FROM user_passkeys WHERE user_id = $1")
            .bind(ana.id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert!(used.is_some());

    // The same assertion cannot be replayed: its challenge is spent.
    let replay = login_finish(
        &app,
        challenge["challenge_id"].as_str().unwrap(),
        assertion_json(&assertion, ana.id),
    )
    .await;
    assert_eq!(replay.code(), "passkey.challenge_invalid");
    app.cleanup().await;
}

#[tokio::test]
async fn a_credential_that_is_not_stored_is_unknown() {
    let Some(app) = app().await else { return };
    let ana = account(&app, "ana").await;
    let challenge = login_start(&app).await.json();
    // Well-formed answer for a credential the server never stored.
    let assertion = json!({
        "id": base64_url(&[1; 32]),
        "rawId": base64_url(&[1; 32]),
        "type": "public-key",
        "response": {
            "authenticatorData": base64_url(&[0; 37]),
            "clientDataJSON": base64_url(b"{}"),
            "signature": base64_url(&[0; 8]),
            "userHandle": base64_url(facturas_backend::domain::passkey::user_handle(ana.id).as_bytes()),
        },
        "extensions": {},
    });
    let reply = login_finish(&app, challenge["challenge_id"].as_str().unwrap(), assertion).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{:?}", reply.json());
    assert_eq!(reply.code(), "passkey.unknown_credential");
    app.cleanup().await;
}
