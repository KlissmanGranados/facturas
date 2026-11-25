use axum::http::header::{CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use chrono::Utc;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::support::{BACKUPS, FAKE_ARCHIVE, TestApp, app};

/// Starts every backup test from the same state: no backups, default
/// settings.
async fn reset(pool: &PgPool) {
    sqlx::query("DELETE FROM backups")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE backup_settings SET enabled = FALSE, frequency = 'daily', weekday = NULL, \
         day_of_month = NULL, run_time = '02:00', timezone = 'America/Caracas', \
         retention = 7, next_run_at = NULL",
    )
    .execute(pool)
    .await
    .unwrap();
}

fn settings_body() -> Value {
    json!({
        "enabled": true, "frequency": "weekly", "weekday": "friday", "day_of_month": null,
        "time": "23:30", "timezone": "America/New_York", "retention": 14
    })
}

async fn admin_and_user(app: &TestApp) -> (String, String) {
    let (_, admin) = app.admin().await;
    let (_, user) = app.user(&admin, "plain").await;
    (admin, user)
}

async fn run_worker(app: &TestApp) -> bool {
    app.services
        .backup_worker
        .run_once(Utc::now())
        .await
        .unwrap()
}

async fn send(
    app: &TestApp,
    method: Method,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> crate::support::Reply {
    app.send(method, path, Some(token), None, body).await
}

#[tokio::test]
async fn every_endpoint_requires_an_admin() {
    let _lock = BACKUPS.lock().await;
    let Some(app) = app().await else { return };
    reset(&app.pool).await;
    let (_, user) = admin_and_user(&app).await;
    let endpoints = [
        (Method::GET, "/admin/backups/settings", None),
        (
            Method::PUT,
            "/admin/backups/settings",
            Some(settings_body()),
        ),
        (Method::GET, "/admin/backups", None),
        (Method::POST, "/admin/backups", None),
        (Method::GET, "/admin/backups/1/download", None),
        (Method::DELETE, "/admin/backups/1", None),
    ];
    for (method, path, body) in endpoints {
        let anonymous = app
            .send(method.clone(), path, None, None, body.clone())
            .await;
        assert_eq!(
            anonymous.status,
            StatusCode::UNAUTHORIZED,
            "{method} {path}"
        );
        let forbidden = send(&app, method.clone(), path, &user, body).await;
        assert_eq!(forbidden.status, StatusCode::FORBIDDEN, "{method} {path}");
        assert_eq!(forbidden.code(), "access.admin_required", "{method} {path}");
    }
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM backups")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "a non-admin POST must not queue a backup");
    app.cleanup().await;
}

#[tokio::test]
async fn settings_round_trip_with_validation_and_next_run() {
    let _lock = BACKUPS.lock().await;
    let Some(app) = app().await else { return };
    reset(&app.pool).await;
    let (admin, _) = admin_and_user(&app).await;

    let defaults = send(&app, Method::GET, "/admin/backups/settings", &admin, None).await;
    assert_eq!(defaults.status, StatusCode::OK);
    assert_eq!(
        defaults.json(),
        json!({
            "enabled": false, "frequency": "daily", "weekday": null, "day_of_month": null,
            "time": "02:00", "timezone": "America/Caracas", "retention": 7, "next_run_at": null
        })
    );

    let saved = send(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        &admin,
        Some(settings_body()),
    )
    .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    let body = saved.json();
    assert_eq!(body["frequency"], "weekly");
    assert_eq!(body["weekday"], "friday");
    assert_eq!(body["time"], "23:30");
    assert_eq!(body["timezone"], "America/New_York");
    assert_eq!(body["retention"], 14);
    let next = body["next_run_at"].as_str().expect("next run when enabled");
    assert!(next.ends_with('Z') && next > Utc::now().to_rfc3339().as_str());
    let again = send(&app, Method::GET, "/admin/backups/settings", &admin, None).await;
    assert_eq!(again.json(), body);

    let monthly = json!({
        "enabled": true, "frequency": "monthly", "weekday": null, "day_of_month": 28,
        "time": "01:05", "timezone": "UTC", "retention": 3
    });
    let saved = send(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        &admin,
        Some(monthly),
    )
    .await;
    assert_eq!(saved.json()["day_of_month"], 28);
    assert_eq!(saved.json()["weekday"], Value::Null);

    let disabled = json!({
        "enabled": false, "frequency": "daily", "weekday": null, "day_of_month": null,
        "time": "02:00", "timezone": "America/Caracas", "retention": 7
    });
    let saved = send(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        &admin,
        Some(disabled),
    )
    .await;
    assert_eq!(saved.status, StatusCode::OK);
    assert_eq!(saved.json()["enabled"], false);
    assert_eq!(saved.json()["next_run_at"], Value::Null);

    for (patch, code) in [
        (
            json!({ "timezone": "Mars/Olympus" }),
            "backup.timezone_invalid",
        ),
        (json!({ "time": "25:00" }), "backup.time_invalid"),
        (json!({ "time": "2am" }), "backup.time_invalid"),
        (json!({ "retention": 0 }), "backup.retention_invalid"),
        (json!({ "retention": 366 }), "backup.retention_invalid"),
        (json!({ "frequency": "hourly" }), "backup.frequency_invalid"),
        (
            json!({ "frequency": "weekly", "weekday": null }),
            "backup.weekday_invalid",
        ),
        (
            json!({ "frequency": "monthly", "day_of_month": 29 }),
            "backup.day_of_month_invalid",
        ),
    ] {
        let mut body = settings_body();
        for (key, value) in patch.as_object().unwrap() {
            body[key] = value.clone();
        }
        let rejected = send(
            &app,
            Method::PUT,
            "/admin/backups/settings",
            &admin,
            Some(body),
        )
        .await;
        assert_eq!(rejected.status, StatusCode::UNPROCESSABLE_ENTITY, "{patch}");
        assert_eq!(rejected.code(), code, "{patch}");
    }
    let unchanged = send(&app, Method::GET, "/admin/backups/settings", &admin, None).await;
    assert_eq!(
        unchanged.json()["enabled"],
        false,
        "rejected bodies change nothing"
    );
    app.cleanup().await;
}

#[tokio::test]
async fn trigger_list_download_and_delete_a_manual_backup() {
    let _lock = BACKUPS.lock().await;
    let Some(app) = app().await else { return };
    reset(&app.pool).await;
    let (admin, _) = admin_and_user(&app).await;

    let queued = send(&app, Method::POST, "/admin/backups", &admin, None).await;
    assert_eq!(queued.status, StatusCode::ACCEPTED, "{:?}", queued.json());
    let backup = queued.json();
    let id = backup["id"].as_i64().unwrap();
    assert_eq!(backup["kind"], "manual");
    assert_eq!(backup["status"], "pending");
    assert_eq!(backup["file_name"], Value::Null);

    let second = send(&app, Method::POST, "/admin/backups", &admin, None).await;
    assert_eq!(second.status, StatusCode::CONFLICT);
    assert_eq!(second.code(), "backup.already_running");

    let listed = send(&app, Method::GET, "/admin/backups", &admin, None).await;
    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(listed.json().as_array().unwrap().len(), 1);
    assert_eq!(listed.json()[0]["id"], id);
    assert_eq!(listed.json()[0]["status"], "pending");

    let path = format!("/admin/backups/{id}");
    let pending_delete = send(&app, Method::DELETE, &path, &admin, None).await;
    assert_eq!(pending_delete.status, StatusCode::CONFLICT);
    assert_eq!(pending_delete.code(), "backup.in_progress");
    let not_ready = send(&app, Method::GET, &format!("{path}/download"), &admin, None).await;
    assert_eq!(not_ready.status, StatusCode::NOT_FOUND);
    assert_eq!(not_ready.code(), "backup.not_found");

    assert!(run_worker(&app).await);
    assert!(!run_worker(&app).await);

    let done = send(&app, Method::GET, "/admin/backups", &admin, None)
        .await
        .json();
    assert_eq!(done[0]["status"], "succeeded", "{done}");
    let file_name = done[0]["file_name"].as_str().unwrap().to_string();
    assert!(file_name.ends_with(".tar.gz"), "{file_name}");
    assert_eq!(done[0]["size_bytes"], FAKE_ARCHIVE.len());
    assert_eq!(done[0]["sha256"].as_str().unwrap().len(), 64);
    assert!(done[0]["finished_at"].is_string());

    let download = send(&app, Method::GET, &format!("{path}/download"), &admin, None).await;
    assert_eq!(download.status, StatusCode::OK);
    assert_eq!(download.bytes, FAKE_ARCHIVE);
    assert_eq!(download.headers[CONTENT_TYPE], "application/gzip");
    assert_eq!(
        download.headers[CONTENT_DISPOSITION],
        format!("attachment; filename=\"{file_name}\"").as_str()
    );
    assert_eq!(
        download.headers[CONTENT_LENGTH],
        FAKE_ARCHIVE.len().to_string().as_str()
    );
    assert!(app.backups_dir.join(&file_name).exists());

    let removed = send(&app, Method::DELETE, &path, &admin, None).await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    assert!(!app.backups_dir.join(&file_name).exists());
    let gone = send(&app, Method::GET, &format!("{path}/download"), &admin, None).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    let again = send(&app, Method::DELETE, &path, &admin, None).await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
    let empty = send(&app, Method::GET, "/admin/backups", &admin, None).await;
    assert_eq!(empty.json(), json!([]));

    // A new manual backup can be queued once the previous one finished.
    let next = send(&app, Method::POST, "/admin/backups", &admin, None).await;
    assert_eq!(next.status, StatusCode::ACCEPTED);
    app.cleanup().await;
}

#[tokio::test]
async fn a_stored_file_name_can_never_point_outside_the_backups_directory() {
    let _lock = BACKUPS.lock().await;
    let Some(app) = app().await else { return };
    reset(&app.pool).await;
    let (admin, _) = admin_and_user(&app).await;
    let outside = app.backups_dir.with_extension("secret");
    tokio::fs::write(&outside, b"do not serve").await.unwrap();
    let escape = format!("../{}", outside.file_name().unwrap().to_string_lossy());
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO backups (kind, status, file_name, size_bytes, sha256, finished_at) \
         VALUES ('manual', 'succeeded', $1, 12, $2, now()) RETURNING id",
    )
    .bind(&escape)
    .bind("ab".repeat(32))
    .fetch_one(&app.pool)
    .await
    .unwrap();

    let download = send(
        &app,
        Method::GET,
        &format!("/admin/backups/{id}/download"),
        &admin,
        None,
    )
    .await;
    assert_eq!(download.status, StatusCode::NOT_FOUND);
    assert!(
        !download
            .bytes
            .windows(12)
            .any(|window| window == b"do not serve")
    );
    let delete = send(
        &app,
        Method::DELETE,
        &format!("/admin/backups/{id}"),
        &admin,
        None,
    )
    .await;
    assert_ne!(delete.status, StatusCode::NO_CONTENT);
    assert!(
        outside.exists(),
        "the file outside the directory is untouched"
    );

    let _ = tokio::fs::remove_file(&outside).await;
    reset(&app.pool).await;
    app.cleanup().await;
}
