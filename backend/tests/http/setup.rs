use axum::http::{Method, StatusCode};
use serde_json::json;

use crate::support::{AppOptions, PASSWORD, ScratchDatabase, TestApp, app, app_on_pool};
use facturas_backend::infrastructure::microsoft::UnavailableMicrosoft;
use std::sync::Arc;

async fn fresh(options: AppOptions) -> Option<(TestApp, ScratchDatabase)> {
    let (scratch, pool) = ScratchDatabase::create().await?;
    let app = app_on_pool(pool, options, Arc::new(UnavailableMicrosoft)).await;
    Some((app, scratch))
}

async fn finish(app: TestApp, scratch: ScratchDatabase) {
    let pool = app.pool.clone();
    app.cleanup().await;
    scratch.drop(pool).await;
}

fn body(token: &str, username: &str) -> serde_json::Value {
    json!({
        "token": token,
        "username": username,
        "display_name": "Root",
        "password": PASSWORD,
    })
}

async fn status(app: &TestApp) -> bool {
    let reply = app
        .send(Method::GET, "/setup/status", None, None, None)
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    reply.json()["needs_setup"].as_bool().unwrap()
}

#[tokio::test]
async fn setup_creates_a_pure_admin_with_the_token_and_only_once() {
    let Some((app, scratch)) = fresh(AppOptions::default()).await else {
        return;
    };
    assert!(status(&app).await);
    let token = app.services.setup.issue_token().await.unwrap().unwrap();

    let wrong = app
        .send(
            Method::POST,
            "/setup/admin",
            None,
            None,
            Some(body("nope", "root")),
        )
        .await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    assert_eq!(wrong.code(), "setup.token_invalid");
    assert!(status(&app).await);

    let weak = app
        .send(
            Method::POST,
            "/setup/admin",
            None,
            None,
            Some(json!({"token": token, "username": "root", "display_name": "Root", "password": "short"})),
        )
        .await;
    assert_eq!(weak.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(status(&app).await);

    let created = app
        .send(
            Method::POST,
            "/setup/admin",
            None,
            None,
            Some(body(&token, "root")),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let user = created.json();
    assert_eq!(user["role"], "admin");
    assert_eq!(user["admin_granted"], false);
    assert_eq!(user["can_admin"], true);
    assert!(!status(&app).await);

    let again = app
        .send(
            Method::POST,
            "/setup/admin",
            None,
            None,
            Some(body(&token, "second")),
        )
        .await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.code(), "setup.already_done");

    let session = app.login("root").await;
    let users = app
        .send(Method::GET, "/users", Some(&session), None, None)
        .await;
    assert_eq!(users.status, StatusCode::OK);
    assert_eq!(users.json().as_array().unwrap().len(), 1);
    finish(app, scratch).await;
}

#[tokio::test]
async fn two_simultaneous_setups_create_exactly_one_admin() {
    let Some((app, scratch)) = fresh(AppOptions::default()).await else {
        return;
    };
    let token = app.services.setup.issue_token().await.unwrap().unwrap();
    let (first, second) = tokio::join!(
        app.send(
            Method::POST,
            "/setup/admin",
            None,
            None,
            Some(body(&token, "first"))
        ),
        app.send(
            Method::POST,
            "/setup/admin",
            None,
            None,
            Some(body(&token, "second"))
        ),
    );
    let mut statuses = [first.status, second.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::CONFLICT]);
    let admins: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE role = 'admin'")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(admins, 1);
    finish(app, scratch).await;
}

#[tokio::test]
async fn the_database_level_creation_admits_a_single_first_admin_under_contention() {
    use facturas_backend::application::ports::{NewUserRecord, UserRepository};
    use facturas_backend::domain::user::Role;
    use facturas_backend::infrastructure::postgres::users::PgUserRepository;
    let Some((scratch, pool)) = ScratchDatabase::create().await else {
        return;
    };
    facturas_backend::infrastructure::postgres::migrate(&pool)
        .await
        .unwrap();
    let repo = Arc::new(PgUserRepository::new(pool.clone()));
    let attempts = (0..4).map(|index| {
        let repo = repo.clone();
        tokio::spawn(async move {
            repo.create_first_admin(NewUserRecord {
                username: format!("admin{index}"),
                display_name: "Admin".into(),
                password_hash: "x".into(),
                role: Role::Admin,
            })
            .await
            .unwrap()
        })
    });
    let mut created = 0;
    for attempt in attempts.collect::<Vec<_>>() {
        created += usize::from(attempt.await.unwrap().is_some());
    }
    assert_eq!(created, 1);
    scratch.drop(pool).await;
}

#[tokio::test]
async fn wrong_tokens_are_rate_limited_per_address() {
    let Some((app, scratch)) = fresh(AppOptions {
        trust_proxy_headers: true,
        ..AppOptions::default()
    })
    .await
    else {
        return;
    };
    let token = app.services.setup.issue_token().await.unwrap().unwrap();
    let attempt = |token: String, forwarded: &'static str| {
        let app = &app;
        async move {
            app.send_with_headers(
                Method::POST,
                "/setup/admin",
                None,
                &[("x-forwarded-for", forwarded)],
                Some(&body(&token, "root").to_string()),
            )
            .await
            .status
        }
    };
    for _ in 0..5 {
        assert_eq!(
            attempt("bad".into(), "10.9.0.1").await,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        attempt(token.clone(), "10.9.0.1").await,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(attempt(token, "10.9.0.2").await, StatusCode::CREATED);
    finish(app, scratch).await;
}

#[tokio::test]
async fn setup_is_not_needed_when_an_admin_exists_and_ignores_disabled_ones() {
    let Some((app, scratch)) = fresh(AppOptions::default()).await else {
        return;
    };
    let (admin, _) = app.admin().await;
    assert!(!status(&app).await);
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(admin.id)
        .execute(&app.pool)
        .await
        .unwrap();
    assert!(status(&app).await);
    let (_, _) = app.admin_granted_user("granted").await;
    assert!(!status(&app).await);
    finish(app, scratch).await;
}

#[tokio::test]
async fn setup_status_is_public_and_false_on_a_populated_database() {
    let Some(app) = app().await else { return };
    app.admin().await;
    assert!(!status(&app).await);
    let reply = app
        .send(
            Method::POST,
            "/setup/admin",
            None,
            None,
            Some(body("x", "late")),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CONFLICT);
    app.cleanup().await;
}

#[tokio::test]
async fn the_migration_turns_existing_admins_into_users_with_admin_rights() {
    use facturas_backend::infrastructure::postgres::MIGRATOR;
    let Some((scratch, pool)) = ScratchDatabase::create().await else {
        return;
    };
    MIGRATOR.run_to(42, &pool).await.unwrap();
    for (name, role) in [("boss", "admin"), ("plain", "user")] {
        sqlx::query(
            "INSERT INTO users (username, display_name, password_hash, role) VALUES ($1, $1, 'x', $2)",
        )
        .bind(name)
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    }
    MIGRATOR.run(&pool).await.unwrap();
    let rows: Vec<(String, String, bool, bool, bool)> = sqlx::query_as(
        "SELECT username, role, admin_granted, disabled_at IS NOT NULL, must_change_password \
         FROM users ORDER BY username",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            ("boss".into(), "user".into(), true, false, false),
            ("plain".into(), "user".into(), false, false, false),
        ]
    );
    scratch.drop(pool).await;
}
