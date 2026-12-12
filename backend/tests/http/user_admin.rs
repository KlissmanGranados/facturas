use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::support::{AppOptions, PASSWORD, ScratchDatabase, TestApp, app, app_on_pool};
use facturas_backend::infrastructure::microsoft::UnavailableMicrosoft;

const NEW_PASSWORD: &str = "a-brand-new-secret";

async fn put(app: &TestApp, path: &str, token: &str, body: Value) -> crate::support::Reply {
    app.send(Method::PUT, path, Some(token), None, Some(body))
        .await
}

async fn status(app: &TestApp, admin: &str, id: i64, disabled: bool) -> crate::support::Reply {
    put(
        app,
        &format!("/users/{id}/status"),
        admin,
        json!({ "disabled": disabled }),
    )
    .await
}

async fn verify_email(app: &TestApp, id: i64, email: &str) {
    sqlx::query("UPDATE users SET email = $2, email_verified_at = now() WHERE id = $1")
        .bind(id)
        .bind(email)
        .execute(&app.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn deactivating_revokes_sessions_and_blocks_login_until_reactivated() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    let (id, token) = app.user(&admin, "ana").await;
    let username = app.username("ana");
    let login = app.login_reply(&username, PASSWORD).await;
    let refresh = login.json()["refresh_token"].as_str().unwrap().to_string();
    let session_token = login.json()["token"].as_str().unwrap().to_string();

    let reply = status(&app, &admin, id, true).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["disabled"], true);

    // Existing sessions end at once: the web sees 401 and signs out.
    for token in [&token, &session_token] {
        let me = app.send(Method::GET, "/me", Some(token), None, None).await;
        assert_eq!(me.status, StatusCode::UNAUTHORIZED);
        assert_eq!(me.code(), "auth.token_invalid");
    }
    let refreshed = app
        .send(
            Method::POST,
            "/auth/refresh",
            Some(&session_token),
            None,
            Some(json!({ "refresh_token": refresh })),
        )
        .await;
    assert_eq!(refreshed.status, StatusCode::UNAUTHORIZED);

    let denied = app.login_reply(&username, PASSWORD).await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    assert_eq!(denied.code(), "auth.account_disabled");
    // A wrong password learns nothing about the status.
    let wrong = app.login_reply(&username, "wrong-password-1").await;
    assert_eq!(wrong.code(), "auth.invalid_credentials");

    let users = app
        .send(Method::GET, "/users", Some(&admin), None, None)
        .await;
    let listed = users.json();
    let row = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == id)
        .unwrap();
    assert_eq!(row["disabled"], true);
    assert_eq!(row["admin_granted"], false);
    assert_eq!(row["must_change_password"], false);

    assert_eq!(
        status(&app, &admin, id, false).await.json()["disabled"],
        false
    );
    app.login(&username).await;
    app.cleanup().await;
}

#[tokio::test]
async fn an_admin_password_reset_ends_sessions_and_forces_a_change() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    let (id, old_token) = app.user(&admin, "bea").await;
    let username = app.username("bea");

    let reply = put(
        &app,
        &format!("/users/{id}/password"),
        &admin,
        json!({ "password": "short" }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.code(), "user.password_too_short");

    let reply = put(
        &app,
        &format!("/users/{id}/password"),
        &admin,
        json!({ "password": NEW_PASSWORD }),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.json()["must_change_password"], true);
    let gone = app
        .send(Method::GET, "/me", Some(&old_token), None, None)
        .await;
    assert_eq!(gone.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        app.login_reply(&username, PASSWORD).await.code(),
        "auth.invalid_credentials"
    );

    let login = app.login_reply(&username, NEW_PASSWORD).await;
    assert_eq!(login.status, StatusCode::OK);
    assert_eq!(login.json()["user"]["must_change_password"], true);
    let token = login.json()["token"].as_str().unwrap().to_string();

    let blocked = app
        .send(Method::GET, "/accounts", Some(&token), None, None)
        .await;
    assert_eq!(blocked.status, StatusCode::FORBIDDEN);
    assert_eq!(blocked.code(), "auth.password_change_required");
    let me = app.send(Method::GET, "/me", Some(&token), None, None).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.json()["must_change_password"], true);

    let wrong = put(
        &app,
        "/me/password",
        &token,
        json!({ "current_password": "not-it-at-all", "new_password": "x-another-secret" }),
    )
    .await;
    assert_eq!(wrong.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(wrong.code(), "users.current_password_invalid");
    let weak = put(
        &app,
        "/me/password",
        &token,
        json!({ "current_password": NEW_PASSWORD, "new_password": "short" }),
    )
    .await;
    assert_eq!(weak.code(), "user.password_too_short");

    let other = app.login_reply(&username, NEW_PASSWORD).await.json()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let changed = put(
        &app,
        "/me/password",
        &token,
        json!({ "current_password": NEW_PASSWORD, "new_password": "x-another-secret" }),
    )
    .await;
    assert_eq!(changed.status, StatusCode::OK, "{:?}", changed.json());
    assert_eq!(changed.json()["must_change_password"], false);
    let accounts = app
        .send(Method::GET, "/accounts", Some(&token), None, None)
        .await;
    assert_eq!(accounts.status, StatusCode::OK);
    // Other sessions end; the current one stays.
    let revoked = app.send(Method::GET, "/me", Some(&other), None, None).await;
    assert_eq!(revoked.status, StatusCode::UNAUTHORIZED);
    app.cleanup().await;
}

#[tokio::test]
async fn the_forced_change_also_applies_to_admin_endpoints_but_not_logout_or_refresh() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    let (granted_id, _) = app.user(&admin, "gus").await;
    assert_eq!(
        put(
            &app,
            &format!("/users/{granted_id}/admin"),
            &admin,
            json!({ "granted": true })
        )
        .await
        .status,
        StatusCode::OK
    );
    put(
        &app,
        &format!("/users/{granted_id}/password"),
        &admin,
        json!({ "password": NEW_PASSWORD }),
    )
    .await;
    let login = app.login_reply(&app.username("gus"), NEW_PASSWORD).await;
    let token = login.json()["token"].as_str().unwrap().to_string();
    let refresh = login.json()["refresh_token"].as_str().unwrap().to_string();
    let users = app
        .send(Method::GET, "/users", Some(&token), None, None)
        .await;
    assert_eq!(users.code(), "auth.password_change_required");
    let refreshed = app
        .send(
            Method::POST,
            "/auth/refresh",
            Some(&token),
            None,
            Some(json!({ "refresh_token": refresh })),
        )
        .await;
    assert_eq!(refreshed.status, StatusCode::OK, "{:?}", refreshed.json());
    assert_eq!(refreshed.json()["user"]["must_change_password"], true);
    let new_token = refreshed.json()["token"].as_str().unwrap().to_string();
    let out = app
        .send(Method::POST, "/auth/logout", Some(&new_token), None, None)
        .await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    app.cleanup().await;
}

#[tokio::test]
async fn admin_rights_are_granted_and_revoked_and_unknown_or_pure_admin_targets_are_refused() {
    let Some(app) = app().await else { return };
    let (pure, admin) = app.admin().await;
    let (id, token) = app.user(&admin, "cam").await;
    let denied = app
        .send(Method::GET, "/users", Some(&token), None, None)
        .await;
    assert_eq!(denied.code(), "access.admin_required");

    let granted = put(
        &app,
        &format!("/users/{id}/admin"),
        &admin,
        json!({ "granted": true }),
    )
    .await;
    assert_eq!(granted.status, StatusCode::OK);
    assert_eq!(granted.json()["admin_granted"], true);
    assert_eq!(granted.json()["can_admin"], true);
    assert_eq!(granted.json()["role"], "user");
    assert_eq!(
        app.send(Method::GET, "/users", Some(&token), None, None)
            .await
            .status,
        StatusCode::OK
    );
    let revoked = put(
        &app,
        &format!("/users/{id}/admin"),
        &admin,
        json!({ "granted": false }),
    )
    .await;
    assert_eq!(revoked.json()["can_admin"], false);
    assert_eq!(
        app.send(Method::GET, "/users", Some(&token), None, None)
            .await
            .code(),
        "access.admin_required"
    );

    let fixed = put(
        &app,
        &format!("/users/{}/admin", pure.id),
        &admin,
        json!({ "granted": false }),
    )
    .await;
    assert_eq!(fixed.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(fixed.code(), "users.admin_role_fixed");
    let missing = put(
        &app,
        "/users/987654321/admin",
        &admin,
        json!({ "granted": true }),
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    app.cleanup().await;
}

#[tokio::test]
async fn an_administrator_cannot_deactivate_or_demote_or_reset_themself() {
    let Some(app) = app().await else { return };
    let (own, own_token) = app.admin_granted_user("self").await;
    let id = own.id;
    for reply in [
        status(&app, &own_token, id, true).await,
        put(
            &app,
            &format!("/users/{id}/admin"),
            &own_token,
            json!({ "granted": false }),
        )
        .await,
        put(
            &app,
            &format!("/users/{id}/password"),
            &own_token,
            json!({ "password": NEW_PASSWORD }),
        )
        .await,
    ] {
        assert_eq!(reply.status, StatusCode::FORBIDDEN);
        assert_eq!(reply.code(), "users.self_action_forbidden");
    }
    app.cleanup().await;
}

#[tokio::test]
async fn normal_users_cannot_use_any_management_endpoint() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    let (id, token) = app.user(&admin, "dan").await;
    for (path, body) in [
        (format!("/users/{id}/status"), json!({ "disabled": true })),
        (
            format!("/users/{id}/password"),
            json!({ "password": NEW_PASSWORD }),
        ),
        (format!("/users/{id}/admin"), json!({ "granted": true })),
    ] {
        let reply = put(&app, &path, &token, body).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{path}");
        assert_eq!(reply.code(), "access.admin_required");
    }
    app.cleanup().await;
}

#[tokio::test]
async fn the_last_active_admin_always_remains_even_under_concurrent_changes() {
    use facturas_backend::application::ports::UserRepository;
    use facturas_backend::domain::error::ErrorCode;
    use facturas_backend::domain::user::AdminChange;
    use facturas_backend::infrastructure::postgres::users::PgUserRepository;
    let Some((scratch, pool)) = ScratchDatabase::create().await else {
        return;
    };
    let app = app_on_pool(pool, AppOptions::default(), Arc::new(UnavailableMicrosoft)).await;
    let (first, _) = app.admin_granted_user("one").await;
    let (second, _) = app.admin_granted_user("two").await;
    // Two requests that both passed authentication race to remove each other
    // (the HTTP layer would reject the loser's session; the guard must hold
    // on its own).
    let repo = Arc::new(PgUserRepository::new(app.pool.clone()));
    let now = chrono::Utc::now();
    let attempt = |actor: i64, target: i64, change: AdminChange| {
        let repo = repo.clone();
        tokio::spawn(async move { repo.apply_admin_change(actor, target, &change, now).await })
    };
    let (a, b) = tokio::join!(
        attempt(first.id, second.id, AdminChange::SetDisabled(true)),
        attempt(second.id, first.id, AdminChange::SetAdminGranted(false)),
    );
    let results = [a.unwrap(), b.unwrap()];
    let succeeded = results.iter().filter(|result| result.is_ok()).count();
    assert_eq!(succeeded, 1, "{results:?}");
    let refused = results
        .iter()
        .find_map(|result| result.as_ref().err())
        .unwrap();
    assert_eq!(refused.code, ErrorCode::UserLastAdmin);
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM users WHERE disabled_at IS NULL AND (role = 'admin' OR admin_granted)",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(active, 1);

    let pool = app.pool.clone();
    app.cleanup().await;
    scratch.drop(pool).await;
}

#[tokio::test]
async fn verified_users_are_told_and_unverified_or_unreachable_mail_never_blocks() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    let (id, _) = app.user(&admin, "eva").await;
    let before = app.mailer.count();
    assert_eq!(status(&app, &admin, id, true).await.status, StatusCode::OK);
    assert_eq!(app.mailer.count(), before, "no verified email, no notice");

    let email = format!("{}@example.com", app.username("eva"));
    verify_email(&app, id, &email).await;
    assert_eq!(status(&app, &admin, id, false).await.status, StatusCode::OK);
    assert_eq!(app.mailer.count(), before + 1);
    let mail = app.mailer.last();
    assert_eq!(mail.to, email);
    assert!(mail.subject.contains("reactivada"), "{}", mail.subject);

    app.mailer.fail_with("smtp down");
    assert_eq!(status(&app, &admin, id, true).await.status, StatusCode::OK);
    app.mailer.recover();
    put(
        &app,
        &format!("/users/{id}/password"),
        &admin,
        json!({ "password": NEW_PASSWORD }),
    )
    .await;
    let mail = app.mailer.last();
    assert!(!mail.body.contains(NEW_PASSWORD));
    app.cleanup().await;
}

#[tokio::test]
async fn without_a_mailer_the_admin_action_still_succeeds() {
    let Some(app) = crate::support::app_with(AppOptions {
        mailer: false,
        ..AppOptions::default()
    })
    .await
    else {
        return;
    };
    let (_, admin) = app.admin().await;
    let (id, _) = app.user(&admin, "fay").await;
    let email = format!("{}@example.com", app.username("fay"));
    verify_email(&app, id, &email).await;
    assert_eq!(status(&app, &admin, id, true).await.status, StatusCode::OK);
    assert_eq!(app.mailer.count(), 0);
    app.cleanup().await;
}

/// How long a reply may take while the mail host does not answer: far less
/// than the host's own timeout, so only a request that waits for it fails.
const PROMPT: std::time::Duration = std::time::Duration::from_secs(5);

#[tokio::test]
async fn a_status_change_answers_while_the_mail_host_is_stuck_and_the_notice_arrives_after() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    let (id, _) = app.user(&admin, "gus").await;
    let email = format!("{}@example.com", app.username("gus"));
    verify_email(&app, id, &email).await;
    let before = app.mailer.count();
    app.settle_requests
        .store(false, std::sync::atomic::Ordering::SeqCst);
    app.mailer.block();
    let reply = tokio::time::timeout(PROMPT, status(&app, &admin, id, true))
        .await
        .expect("the request must not wait for the mail host");
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(app.mailer.count(), before, "the host has not answered yet");
    app.mailer.release();
    app.settle().await;
    assert_eq!(app.mailer.count(), before + 1, "delivered afterwards");
    let mail = app.mailer.last();
    assert_eq!(mail.to, email);
    assert!(mail.subject.contains("desactivada"), "{}", mail.subject);
    app.cleanup().await;
}

#[tokio::test]
async fn a_notice_the_mail_host_refuses_neither_fails_nor_delays_the_request() {
    let Some(app) = app().await else { return };
    let (_, admin) = app.admin().await;
    let (id, _) = app.user(&admin, "hal").await;
    let email = format!("{}@example.com", app.username("hal"));
    verify_email(&app, id, &email).await;
    let before = app.mailer.count();
    app.mailer.fail_with("550 mailbox unavailable");
    let reply = tokio::time::timeout(PROMPT, status(&app, &admin, id, true))
        .await
        .expect("a refused notice must not delay the request");
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(app.mailer.count(), before, "nothing was delivered");
    app.cleanup().await;
}
