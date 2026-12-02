use axum::http::{Method, StatusCode};
use serde_json::json;

use crate::support::app;

const ADMIN_ENDPOINTS: [&str; 4] = [
    "/users",
    "/admin/backups",
    "/admin/bank-sync/settings",
    "/admin/bank-sync/cycles",
];

#[tokio::test]
async fn admin_endpoints_accept_pure_admins_and_granted_users_but_not_normal_users() {
    let Some(app) = app().await else { return };
    let (admin, admin_token) = app.admin().await;
    let (granted, granted_token) = app.admin_granted_user("granted").await;
    let (_, plain_token) = app.user(&admin_token, "plain").await;
    assert_eq!(admin.role.as_str(), "admin");
    assert_eq!(granted.role.as_str(), "user");
    for path in ADMIN_ENDPOINTS {
        for (who, token) in [("pure admin", &admin_token), ("granted", &granted_token)] {
            let reply = app.send(Method::GET, path, Some(token), None, None).await;
            assert_eq!(
                reply.status,
                StatusCode::OK,
                "{who} on {path}: {:?}",
                reply.json()
            );
        }
        let denied = app
            .send(Method::GET, path, Some(&plain_token), None, None)
            .await;
        assert_eq!(denied.status, StatusCode::FORBIDDEN, "{path}");
        assert_eq!(denied.code(), "access.admin_required");
    }
    let unit = json!({
        "valid_from": "2998-01-01",
        "value": 50.0,
        "gazette_ref": "test",
        "source": "manual",
    });
    let denied = app
        .send(
            Method::POST,
            "/tax-units",
            Some(&plain_token),
            None,
            Some(unit.clone()),
        )
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    for token in [&admin_token, &granted_token] {
        let reply = app
            .send(
                Method::POST,
                "/tax-units",
                Some(token),
                None,
                Some(unit.clone()),
            )
            .await;
        assert_ne!(reply.status, StatusCode::FORBIDDEN, "{:?}", reply.json());
        sqlx::query("DELETE FROM tax_units WHERE valid_from >= '2900-01-01'")
            .execute(&app.pool)
            .await
            .unwrap();
    }
    app.cleanup().await;
}

#[tokio::test]
async fn a_pure_admin_has_no_business_access_but_keeps_me() {
    let Some(app) = app().await else { return };
    let (admin, admin_token) = app.admin().await;
    let accounts = app
        .send(Method::GET, "/accounts", Some(&admin_token), None, None)
        .await;
    assert_eq!(accounts.status, StatusCode::OK);
    assert_eq!(accounts.json(), json!([]));
    for path in [
        format!("/accounts/{}/clients", admin.id),
        format!("/accounts/{}/invoices", admin.id),
    ] {
        let reply = app
            .send(Method::GET, &path, Some(&admin_token), None, None)
            .await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{path}");
        assert_eq!(reply.code(), "access.business_forbidden");
    }
    let (owner_id, _) = app.user(&admin_token, "owner").await;
    let other = app
        .send(
            Method::GET,
            &format!("/accounts/{owner_id}/clients"),
            Some(&admin_token),
            None,
            None,
        )
        .await;
    assert_eq!(other.status, StatusCode::FORBIDDEN);
    let sharing = app
        .send(Method::GET, "/me/grants", Some(&admin_token), None, None)
        .await;
    assert_eq!(sharing.status, StatusCode::FORBIDDEN);
    let me = app
        .send(Method::GET, "/me", Some(&admin_token), None, None)
        .await;
    assert_eq!(me.status, StatusCode::OK);
    let me = me.json();
    assert_eq!(me["role"], "admin");
    assert_eq!(me["can_admin"], true);
    assert_eq!(me["disabled"], false);
    assert_eq!(me["must_change_password"], false);
    app.cleanup().await;
}

#[tokio::test]
async fn a_granted_user_keeps_full_business_access() {
    let Some(app) = app().await else { return };
    let (granted, granted_token) = app.admin_granted_user("granted").await;
    let accounts = app
        .send(Method::GET, "/accounts", Some(&granted_token), None, None)
        .await;
    assert_eq!(accounts.status, StatusCode::OK);
    assert_eq!(accounts.json().as_array().unwrap().len(), 1);
    let clients = app
        .send(
            Method::GET,
            &format!("/accounts/{}/clients", granted.id),
            Some(&granted_token),
            None,
            None,
        )
        .await;
    assert_eq!(clients.status, StatusCode::OK);
    let me = app
        .send(Method::GET, "/me", Some(&granted_token), None, None)
        .await
        .json();
    assert_eq!(me["role"], "user");
    assert_eq!(me["admin_granted"], true);
    assert_eq!(me["can_admin"], true);
    app.cleanup().await;
}
