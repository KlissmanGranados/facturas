use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::support::{AppOptions, BANK_SYNC, Reply, TestApp, app, app_with};

const PASSWORD_SECRET: &str = "S3cretPass!-zz";
const ANSWER_SECRET: &str = "AZUL-secreto-zz";
const ANSWER_SECRET_2: &str = "ROJO-secreto-zz";
const NEW_PASSWORD_SECRET: &str = "N3wPass!-zz";

struct Owner {
    id: i64,
    token: String,
    admin_token: String,
}

async fn queue_app() -> Option<TestApp> {
    app_with(AppOptions {
        bank_sync_queue: true,
        ..AppOptions::default()
    })
    .await
}

/// Starts every test from the same state: no cycles, default settings.
async fn reset(pool: &PgPool) {
    sqlx::query("DELETE FROM bank_sync_cycles")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE bank_sync_settings SET enabled = FALSE, frequency = 'daily', weekday = NULL, \
         day_of_month = NULL, run_time = '06:00', timezone = 'America/Caracas', \
         lookback_days = 3, max_retries = 2, retry_delay_minutes = 15, \
         suspend_after_failures = 3, next_run_at = NULL",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn owner(app: &TestApp, name: &str) -> Owner {
    let (_, admin_token) = app.admin().await;
    let (id, token) = app.user(&admin_token, name).await;
    Owner {
        id,
        token,
        admin_token,
    }
}

async fn grant_reader(app: &TestApp, owner: &Owner, name: &str) -> String {
    let (_, token) = app.user(&owner.admin_token, name).await;
    let reply = app
        .send(
            Method::POST,
            "/me/grants",
            Some(&owner.token),
            None,
            Some(json!({ "username": app.username(name) })),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    token
}

async fn bank_account(app: &TestApp, owner: &Owner, code: &str, alias: &str) -> i64 {
    let reply = app
        .send(
            Method::POST,
            &format!("/accounts/{}/bank-accounts", owner.id),
            Some(&owner.token),
            None,
            Some(json!({ "bank_code": code, "alias": alias, "account_mask": "0134****0001" })),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()["id"].as_i64().unwrap()
}

fn sync_path(owner: &Owner, bank_account_id: i64, tail: &str) -> String {
    format!(
        "/accounts/{}/bank-accounts/{bank_account_id}/sync{tail}",
        owner.id
    )
}

fn config_body() -> Value {
    json!({
        "username": "cliente01",
        "password": PASSWORD_SECRET,
        "security_answers": [{ "question": "Color favorito", "answer": ANSWER_SECRET }],
        "account_suffix": "4508",
        "enabled": true
    })
}

fn settings_body() -> Value {
    json!({
        "enabled": true, "frequency": "weekly", "weekday": "friday", "day_of_month": null,
        "time": "23:30", "timezone": "America/New_York", "lookback_days": 5, "max_retries": 3,
        "retry_delay_minutes": 20, "suspend_after_failures": 4
    })
}

async fn send(
    app: &TestApp,
    method: Method,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> Reply {
    app.send(method, path, Some(token), None, body).await
}

fn assert_no_secrets(reply: &Reply) {
    let text = String::from_utf8_lossy(&reply.bytes);
    for secret in [
        PASSWORD_SECRET,
        ANSWER_SECRET,
        ANSWER_SECRET_2,
        NEW_PASSWORD_SECRET,
    ] {
        assert!(!text.contains(secret), "response leaks a secret: {text}");
    }
    for word in ["credentials", "sealed", "\"password\":\"", "\"answer\":\""] {
        assert!(!text.contains(word), "response carries {word}: {text}");
    }
}

/// Inserts a finished cycle with one run of `config_id` and its attempts;
/// returns the run id.
async fn seed_run(
    pool: &PgPool,
    owner_id: i64,
    bank_account_id: i64,
    status: &str,
    attempt: i32,
    error: Option<(&str, &str)>,
) -> uuid::Uuid {
    let config_id: i64 =
        sqlx::query_scalar("SELECT id FROM bank_sync_configs WHERE bank_account_id = $1")
            .bind(bank_account_id)
            .fetch_one(pool)
            .await
            .unwrap();
    let cycle_id: i64 = sqlx::query_scalar(
        "INSERT INTO bank_sync_cycles (trigger, status, runs_total, runs_failed, started_at, \
         finished_at) VALUES ('scheduled', 'completed', 1, 1, now(), now()) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let (code, detail) = error.unzip();
    let run_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO bank_sync_runs (cycle_id, config_id, owner_id, bank_account_id, attempt, \
         status, period_from, period_to, error_code, error_detail, finished_at, next_attempt_at) \
         VALUES ($1, $2, $3, $4, $5, $6, '2026-11-24', '2026-11-27', $7, $8, now(), \
         CASE WHEN $6 = 'retry_scheduled' THEN now() + interval '15 minutes' END) RETURNING id",
    )
    .bind(cycle_id)
    .bind(config_id)
    .bind(owner_id)
    .bind(bank_account_id)
    .bind(attempt)
    .bind(status)
    .bind(code)
    .bind(detail)
    .fetch_one(pool)
    .await
    .unwrap();
    for number in 1..=attempt {
        let last = number == attempt;
        sqlx::query(
            "INSERT INTO bank_sync_run_attempts (run_id, attempt, status, error_code, \
             error_detail, started_at, finished_at) VALUES ($1, $2, $3, $4, $5, now(), now())",
        )
        .bind(run_id)
        .bind(number)
        .bind(if last && status == "succeeded" {
            "succeeded"
        } else {
            "failed"
        })
        .bind(code)
        .bind(detail)
        .execute(pool)
        .await
        .unwrap();
    }
    run_id
}

#[tokio::test]
async fn admin_endpoints_require_an_admin() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = queue_app().await else { return };
    reset(&app.pool).await;
    let (_, admin) = app.admin().await;
    let (_, user) = app.user(&admin, "plain").await;
    let endpoints = [
        (Method::GET, "/admin/bank-sync/settings", None),
        (
            Method::PUT,
            "/admin/bank-sync/settings",
            Some(settings_body()),
        ),
        (Method::POST, "/admin/bank-sync/cycles", None),
        (Method::GET, "/admin/bank-sync/cycles", None),
        (Method::GET, "/admin/bank-sync/cycles/active", None),
        (Method::GET, "/admin/bank-sync/cycles/1", None),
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
    let cycles: i64 = sqlx::query_scalar("SELECT count(*) FROM bank_sync_cycles")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(cycles, 0, "a non-admin POST must not queue a cycle");
    app.cleanup().await;
}

#[tokio::test]
async fn settings_round_trip_with_validation_and_availability() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = queue_app().await else { return };
    reset(&app.pool).await;
    let (_, admin) = app.admin().await;

    let defaults = send(&app, Method::GET, "/admin/bank-sync/settings", &admin, None).await;
    assert_eq!(defaults.status, StatusCode::OK, "{:?}", defaults.json());
    assert_eq!(
        defaults.json(),
        json!({
            "enabled": false, "frequency": "daily", "weekday": null, "day_of_month": null,
            "time": "06:00", "timezone": "America/Caracas", "lookback_days": 3,
            "max_retries": 2, "retry_delay_minutes": 15, "suspend_after_failures": 3,
            "next_run_at": null, "available": true
        })
    );

    let saved = send(
        &app,
        Method::PUT,
        "/admin/bank-sync/settings",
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
    assert_eq!(body["lookback_days"], 5);
    assert_eq!(body["max_retries"], 3);
    assert_eq!(body["retry_delay_minutes"], 20);
    assert_eq!(body["suspend_after_failures"], 4);
    assert_eq!(body["available"], true);
    let next = body["next_run_at"].as_str().expect("next run when enabled");
    assert!(next.ends_with('Z'));
    let again = send(&app, Method::GET, "/admin/bank-sync/settings", &admin, None).await;
    assert_eq!(again.json(), body);

    let cases = [
        ("lookback_days", json!(0)),
        ("lookback_days", json!(32)),
        ("max_retries", json!(6)),
        ("retry_delay_minutes", json!(0)),
        ("retry_delay_minutes", json!(1441)),
        ("suspend_after_failures", json!(21)),
        ("frequency", json!("hourly")),
        ("time", json!("25:00")),
        ("timezone", json!("Mars/Base")),
    ];
    for (field, value) in cases {
        let mut invalid = settings_body();
        invalid[field] = value.clone();
        let reply = send(
            &app,
            Method::PUT,
            "/admin/bank-sync/settings",
            &admin,
            Some(invalid),
        )
        .await;
        assert_eq!(
            reply.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{field}={value}"
        );
        assert_eq!(reply.code(), "bank_sync.settings_invalid", "{field}");
        assert_eq!(reply.json()["error"]["params"]["field"], field);
        assert!(reply.message().contains(field), "{}", reply.message());
    }
    let unchanged = send(&app, Method::GET, "/admin/bank-sync/settings", &admin, None).await;
    assert_eq!(unchanged.json(), body, "a rejected save changes nothing");

    let disabled = send(
        &app,
        Method::PUT,
        "/admin/bank-sync/settings",
        &admin,
        Some(json!({
            "enabled": false, "frequency": "daily", "time": "06:00",
            "timezone": "America/Caracas", "lookback_days": 3, "max_retries": 2,
            "retry_delay_minutes": 15, "suspend_after_failures": 3
        })),
    )
    .await;
    assert_eq!(disabled.status, StatusCode::OK);
    assert_eq!(disabled.json()["next_run_at"], Value::Null);
    app.cleanup().await;
}

#[tokio::test]
async fn manual_trigger_returns_202_then_409_and_lists_the_cycle() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = queue_app().await else { return };
    reset(&app.pool).await;
    let (_, admin) = app.admin().await;

    let none = send(
        &app,
        Method::GET,
        "/admin/bank-sync/cycles/active",
        &admin,
        None,
    )
    .await;
    assert_eq!(none.status, StatusCode::OK);
    assert_eq!(none.json(), Value::Null);

    let started = send(&app, Method::POST, "/admin/bank-sync/cycles", &admin, None).await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{:?}", started.json());
    let cycle = started.json();
    assert_eq!(cycle["trigger"], "manual");
    assert_eq!(cycle["status"], "queued");
    assert_eq!(cycle["runs_total"], 0);
    assert!(cycle["triggered_by"].as_i64().is_some());
    assert!(cycle["created_at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(cycle["started_at"], Value::Null);
    let id = cycle["id"].as_i64().unwrap();

    let again = send(&app, Method::POST, "/admin/bank-sync/cycles", &admin, None).await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.code(), "bank_sync.already_running");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM bank_sync_cycles")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 1, "the duplicate trigger created nothing");

    let active = send(
        &app,
        Method::GET,
        "/admin/bank-sync/cycles/active",
        &admin,
        None,
    )
    .await;
    assert_eq!(active.status, StatusCode::OK);
    assert_eq!(active.json()["id"], id);

    let list = send(
        &app,
        Method::GET,
        "/admin/bank-sync/cycles?limit=10&offset=0",
        &admin,
        None,
    )
    .await;
    assert_eq!(list.status, StatusCode::OK);
    let body = list.json();
    assert_eq!(body["total"], 1);
    assert_eq!(body["limit"], 10);
    assert_eq!(body["offset"], 0);
    assert_eq!(body["items"][0]["id"], id);

    // Finishing the cycle frees the slot for the next trigger.
    sqlx::query("UPDATE bank_sync_cycles SET status = 'completed', finished_at = now()")
        .execute(&app.pool)
        .await
        .unwrap();
    let next = send(&app, Method::POST, "/admin/bank-sync/cycles", &admin, None).await;
    assert_eq!(next.status, StatusCode::ACCEPTED);
    let page = send(
        &app,
        Method::GET,
        "/admin/bank-sync/cycles?limit=1&offset=1",
        &admin,
        None,
    )
    .await;
    assert_eq!(page.json()["total"], 2);
    assert_eq!(page.json()["items"].as_array().unwrap().len(), 1);
    assert_eq!(page.json()["items"][0]["id"], id);
    app.cleanup().await;
}

#[tokio::test]
async fn manual_trigger_is_unavailable_without_a_queue() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = app().await else { return };
    reset(&app.pool).await;
    let (_, admin) = app.admin().await;
    let reply = send(&app, Method::POST, "/admin/bank-sync/cycles", &admin, None).await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.code(), "bank_sync.unavailable");
    let settings = send(&app, Method::GET, "/admin/bank-sync/settings", &admin, None).await;
    assert_eq!(settings.json()["available"], false);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM bank_sync_cycles")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    app.cleanup().await;
}

#[tokio::test]
async fn cycle_detail_lists_its_runs_without_secrets() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = queue_app().await else { return };
    reset(&app.pool).await;
    let owner = owner(&app, "cyc").await;
    let account = bank_account(&app, &owner, "0134", "Cuenta nomina").await;
    let saved = send(
        &app,
        Method::PUT,
        &sync_path(&owner, account, ""),
        &owner.token,
        Some(config_body()),
    )
    .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    let run_id = seed_run(
        &app.pool,
        owner.id,
        account,
        "failed",
        1,
        Some(("LOGIN_REJECTED", "Usuario bloqueado")),
    )
    .await;
    let cycle_id: i64 = sqlx::query_scalar("SELECT cycle_id FROM bank_sync_runs WHERE id = $1")
        .bind(run_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();

    let detail = send(
        &app,
        Method::GET,
        &format!("/admin/bank-sync/cycles/{cycle_id}"),
        &owner.admin_token,
        None,
    )
    .await;
    assert_eq!(detail.status, StatusCode::OK, "{:?}", detail.json());
    assert_no_secrets(&detail);
    let body = detail.json();
    assert_eq!(body["cycle"]["id"], cycle_id);
    assert_eq!(body["cycle"]["status"], "completed");
    let runs = body["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["id"], run_id.to_string());
    assert_eq!(runs[0]["bank_account_id"], account);
    assert_eq!(runs[0]["bank_account_alias"], "Cuenta nomina");
    assert_eq!(runs[0]["status"], "failed");
    assert_eq!(runs[0]["attempt"], 1);
    assert_eq!(runs[0]["failure"]["code"], "bank_sync.run.login_rejected");
    assert_eq!(runs[0]["failure"]["params"]["detail"], "Usuario bloqueado");
    assert!(
        runs[0]["failure"]["message"]
            .as_str()
            .unwrap()
            .contains("Usuario bloqueado")
    );

    let missing = send(
        &app,
        Method::GET,
        "/admin/bank-sync/cycles/999999999",
        &owner.admin_token,
        None,
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.code(), "bank_sync.cycle_not_found");
    app.cleanup().await;
}

#[tokio::test]
async fn providers_are_offered_for_banesco_bdv_and_mercantil_only() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = queue_app().await else { return };
    let owner = owner(&app, "prov").await;
    let banesco = bank_account(&app, &owner, "0134", "Banesco").await;
    let bdv = bank_account(&app, &owner, "0102", "Venezuela").await;
    let mercantil = bank_account(&app, &owner, "0105", "Mercantil").await;
    let other = bank_account(&app, &owner, "0108", "Provincial").await;

    let offer = send(
        &app,
        Method::GET,
        &sync_path(&owner, banesco, "/providers"),
        &owner.token,
        None,
    )
    .await;
    assert_eq!(offer.status, StatusCode::OK, "{:?}", offer.json());
    let body = offer.json();
    assert_eq!(body["default_account_suffix"], "0001");
    let providers = body["providers"].as_array().unwrap();
    assert_eq!(providers.len(), 1);
    assert_eq!(providers[0]["id"], "banesco");
    assert_eq!(providers[0]["bank_code"], "0134");
    assert_eq!(providers[0]["name"], "Banesco");
    assert_eq!(
        providers[0]["fields"],
        json!([
            { "key": "username", "kind": "text", "required": true, "min": null },
            { "key": "password", "kind": "secret", "required": true, "min": null },
            { "key": "securityAnswers", "kind": "question_answer_list", "required": true, "min": 1 },
            { "key": "accountSuffix", "kind": "digits", "required": true, "min": 4 }
        ])
    );

    let bdv_offer = send(
        &app,
        Method::GET,
        &sync_path(&owner, bdv, "/providers"),
        &owner.token,
        None,
    )
    .await;
    assert_eq!(bdv_offer.status, StatusCode::OK, "{:?}", bdv_offer.json());
    let providers = bdv_offer.json()["providers"].clone();
    assert_eq!(
        providers,
        json!([{
            "id": "bdv",
            "bank_code": "0102",
            "name": "Banco de Venezuela",
            "fields": [
                { "key": "username", "kind": "text", "required": true, "min": null },
                { "key": "password", "kind": "secret", "required": true, "min": null },
                { "key": "accountSuffix", "kind": "digits", "required": true, "min": 4 }
            ]
        }])
    );

    let mercantil_offer = send(
        &app,
        Method::GET,
        &sync_path(&owner, mercantil, "/providers"),
        &owner.token,
        None,
    )
    .await;
    assert_eq!(
        mercantil_offer.status,
        StatusCode::OK,
        "{:?}",
        mercantil_offer.json()
    );
    assert_eq!(
        mercantil_offer.json()["providers"],
        json!([{
            "id": "mercantil",
            "bank_code": "0105",
            "name": "Mercantil",
            "fields": [
                { "key": "username", "kind": "text", "required": true, "min": null },
                { "key": "password", "kind": "secret", "required": true, "min": null },
                { "key": "securityAnswers", "kind": "question_answer_list", "required": true, "min": 1 },
                { "key": "accountSuffix", "kind": "digits", "required": true, "min": 4 }
            ]
        }])
    );

    let none = send(
        &app,
        Method::GET,
        &sync_path(&owner, other, "/providers"),
        &owner.token,
        None,
    )
    .await;
    assert_eq!(none.status, StatusCode::OK);
    assert_eq!(none.json()["providers"], json!([]));

    let unsupported = send(
        &app,
        Method::PUT,
        &sync_path(&owner, other, ""),
        &owner.token,
        Some(config_body()),
    )
    .await;
    assert_eq!(unsupported.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unsupported.code(), "bank_sync.provider_unsupported");

    let unknown = send(
        &app,
        Method::GET,
        &sync_path(&owner, 999_999_999, "/providers"),
        &owner.token,
        None,
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    app.cleanup().await;
}

#[tokio::test]
async fn config_never_returns_secrets_and_keeps_omitted_ones() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = queue_app().await else { return };
    let owner = owner(&app, "cfg").await;
    let account = bank_account(&app, &owner, "0134", "Banesco").await;
    let path = sync_path(&owner, account, "");

    let empty = send(&app, Method::GET, &path, &owner.token, None).await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.json(), Value::Null);

    let saved = send(&app, Method::PUT, &path, &owner.token, Some(config_body())).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    assert_no_secrets(&saved);
    let expected = json!({
        "bank_account_id": account,
        "provider": "banesco",
        "account_suffix": "4508",
        "enabled": true,
        "disabled_reason": null,
        "disabled_at": null,
        "consecutive_failures": 0,
        "username": "cliente01",
        "password_set": true,
        "security_questions": [{ "question": "Color favorito", "answer_set": true }]
    });
    let body = saved.json();
    for (key, value) in expected.as_object().unwrap() {
        assert_eq!(&body[key], value, "{key}");
    }
    let stored = send(&app, Method::GET, &path, &owner.token, None).await;
    assert_eq!(stored.status, StatusCode::OK);
    assert_no_secrets(&stored);
    assert_eq!(stored.json(), body);

    // Omitting the password and the answer keeps both; the sealed row is
    // the only place they live, and it must not be plaintext.
    let kept = send(
        &app,
        Method::PUT,
        &path,
        &owner.token,
        Some(json!({
            "username": "cliente02",
            "security_answers": [{ "question": "Color favorito" }],
            "account_suffix": "9999",
            "enabled": true
        })),
    )
    .await;
    assert_eq!(kept.status, StatusCode::OK, "{:?}", kept.json());
    assert_no_secrets(&kept);
    assert_eq!(kept.json()["username"], "cliente02");
    assert_eq!(kept.json()["account_suffix"], "9999");
    assert_eq!(kept.json()["password_set"], true);
    assert_eq!(kept.json()["security_questions"][0]["answer_set"], true);
    let sealed: Vec<u8> = sqlx::query_scalar(
        "SELECT credentials_sealed FROM bank_sync_configs WHERE bank_account_id = $1",
    )
    .bind(account)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let raw = String::from_utf8_lossy(&sealed);
    assert!(!raw.contains(PASSWORD_SECRET) && !raw.contains(ANSWER_SECRET));

    // Replacing the secrets and adding a second question.
    let replaced = send(
        &app,
        Method::PUT,
        &path,
        &owner.token,
        Some(json!({
            "username": "cliente02",
            "password": NEW_PASSWORD_SECRET,
            "securityAnswers": [
                { "question": "Color favorito", "answer": ANSWER_SECRET },
                { "question": "Color odiado", "answer": ANSWER_SECRET_2 }
            ],
            "accountSuffix": "4508",
            "enabled": false
        })),
    )
    .await;
    assert_eq!(replaced.status, StatusCode::OK, "{:?}", replaced.json());
    assert_no_secrets(&replaced);
    assert_eq!(replaced.json()["enabled"], false);
    assert_eq!(
        replaced.json()["security_questions"],
        json!([
            { "question": "Color favorito", "answer_set": true },
            { "question": "Color odiado", "answer_set": true }
        ])
    );
    app.cleanup().await;
}

#[tokio::test]
async fn mercantil_config_is_write_only_and_keeps_omitted_secrets() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = queue_app().await else { return };
    let owner = owner(&app, "mercantilcfg").await;
    let account = bank_account(&app, &owner, "0105", "Mercantil").await;
    let path = sync_path(&owner, account, "");

    let saved = send(&app, Method::PUT, &path, &owner.token, Some(config_body())).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    assert_no_secrets(&saved);
    assert_eq!(saved.json()["provider"], "mercantil");
    assert_eq!(saved.json()["password_set"], true);
    assert_eq!(saved.json()["security_questions"][0]["answer_set"], true);

    let kept = send(
        &app,
        Method::PUT,
        &path,
        &owner.token,
        Some(json!({
            "username": "cliente02",
            "security_answers": [{ "question": "Color favorito" }],
            "account_suffix": "9999",
            "enabled": true
        })),
    )
    .await;
    assert_eq!(kept.status, StatusCode::OK, "{:?}", kept.json());
    assert_no_secrets(&kept);
    assert_eq!(kept.json()["password_set"], true);
    assert_eq!(kept.json()["security_questions"][0]["answer_set"], true);
    let sealed: Vec<u8> = sqlx::query_scalar(
        "SELECT credentials_sealed FROM bank_sync_configs WHERE bank_account_id = $1",
    )
    .bind(account)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let raw = String::from_utf8_lossy(&sealed);
    assert!(!raw.contains(PASSWORD_SECRET) && !raw.contains(ANSWER_SECRET));
    app.cleanup().await;
}

#[tokio::test]
async fn a_bdv_config_is_saved_without_security_answers() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = queue_app().await else { return };
    let owner = owner(&app, "bdvcfg").await;
    let account = bank_account(&app, &owner, "0102", "Venezuela").await;
    let path = sync_path(&owner, account, "");

    let saved = send(
        &app,
        Method::PUT,
        &path,
        &owner.token,
        Some(json!({
            "username": "cliente01",
            "password": PASSWORD_SECRET,
            "securityAnswers": [],
            "accountSuffix": "8348",
            "enabled": true
        })),
    )
    .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    assert_no_secrets(&saved);
    assert_eq!(saved.json()["provider"], "bdv");
    assert_eq!(saved.json()["password_set"], true);
    assert_eq!(saved.json()["security_questions"], json!([]));

    // Omitting the answers and the password keeps the password.
    let kept = send(
        &app,
        Method::PUT,
        &path,
        &owner.token,
        Some(json!({ "username": "cliente02", "accountSuffix": "8348" })),
    )
    .await;
    assert_eq!(kept.status, StatusCode::OK, "{:?}", kept.json());
    assert_eq!(kept.json()["username"], "cliente02");
    assert_eq!(kept.json()["password_set"], true);

    let refused = send(&app, Method::PUT, &path, &owner.token, Some(config_body())).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.code(), "bank_sync.field_invalid");
    assert!(
        refused.message().contains("securityAnswers"),
        "{}",
        refused.message()
    );
    app.cleanup().await;
}

#[tokio::test]
async fn config_validation_names_the_field() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = queue_app().await else { return };
    let owner = owner(&app, "val").await;
    let account = bank_account(&app, &owner, "0134", "Banesco").await;
    let path = sync_path(&owner, account, "");

    let cases: [(&str, Value, &str); 5] = [
        ("password", json!({ "password": "" }), "password"),
        ("username", json!({ "username": " " }), "username"),
        (
            "answers",
            json!({ "security_answers": [] }),
            "securityAnswers",
        ),
        (
            "answer",
            json!({ "security_answers": [{ "question": "Color favorito", "answer": "" }] }),
            "securityAnswers[0].answer",
        ),
        ("suffix", json!({ "account_suffix": "12" }), "accountSuffix"),
    ];
    for (name, patch, field) in cases {
        let mut body = config_body();
        for (key, value) in patch.as_object().unwrap() {
            body[key] = value.clone();
        }
        let reply = send(&app, Method::PUT, &path, &owner.token, Some(body)).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{name}");
        assert!(reply.code().starts_with("bank_sync.field_"), "{name}");
        assert_eq!(reply.json()["error"]["params"]["field"], field, "{name}");
        assert!(
            reply.message().contains(field),
            "{name}: {}",
            reply.message()
        );
        assert_no_secrets(&reply);
    }
    let stored = send(&app, Method::GET, &path, &owner.token, None).await;
    assert_eq!(stored.json(), Value::Null, "invalid saves store nothing");

    // A new answer cannot be omitted for a question that was never stored.
    send(&app, Method::PUT, &path, &owner.token, Some(config_body())).await;
    let unknown_question = send(
        &app,
        Method::PUT,
        &path,
        &owner.token,
        Some(json!({
            "username": "cliente01",
            "security_answers": [{ "question": "Pregunta nueva" }],
            "account_suffix": "4508"
        })),
    )
    .await;
    assert_eq!(unknown_question.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        unknown_question.json()["error"]["params"]["field"],
        "securityAnswers[0].answer"
    );
    app.cleanup().await;
}

#[tokio::test]
async fn enable_and_disable_toggle_the_automation() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = queue_app().await else { return };
    let owner = owner(&app, "tog").await;
    let account = bank_account(&app, &owner, "0134", "Banesco").await;

    let missing = send(
        &app,
        Method::POST,
        &sync_path(&owner, account, "/disable"),
        &owner.token,
        None,
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.code(), "bank_sync.config_not_found");

    send(
        &app,
        Method::PUT,
        &sync_path(&owner, account, ""),
        &owner.token,
        Some(config_body()),
    )
    .await;
    let off = send(
        &app,
        Method::POST,
        &sync_path(&owner, account, "/disable"),
        &owner.token,
        None,
    )
    .await;
    assert_eq!(off.status, StatusCode::OK, "{:?}", off.json());
    assert_no_secrets(&off);
    assert_eq!(off.json()["enabled"], false);
    assert_eq!(off.json()["password_set"], true);

    // A suspended account stays off, with its reason, until re-enabled.
    sqlx::query(
        "UPDATE bank_sync_configs SET disabled_reason = 'login_rejected', disabled_at = now(), \
         consecutive_failures = 3 WHERE bank_account_id = $1",
    )
    .bind(account)
    .execute(&app.pool)
    .await
    .unwrap();
    let suspended = send(
        &app,
        Method::GET,
        &sync_path(&owner, account, ""),
        &owner.token,
        None,
    )
    .await;
    assert_eq!(suspended.json()["disabled_reason"], "login_rejected");
    assert_eq!(suspended.json()["consecutive_failures"], 3);
    assert!(suspended.json()["disabled_at"].as_str().is_some());

    let on = send(
        &app,
        Method::POST,
        &sync_path(&owner, account, "/enable"),
        &owner.token,
        None,
    )
    .await;
    assert_eq!(on.status, StatusCode::OK, "{:?}", on.json());
    assert_eq!(on.json()["enabled"], true);
    assert_eq!(on.json()["disabled_reason"], Value::Null);
    assert_eq!(on.json()["consecutive_failures"], 0);
    app.cleanup().await;
}

#[tokio::test]
async fn runs_list_carries_failures_notes_and_attempts() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = queue_app().await else { return };
    reset(&app.pool).await;
    let owner = owner(&app, "runs").await;
    let account = bank_account(&app, &owner, "0134", "Banesco").await;
    send(
        &app,
        Method::PUT,
        &sync_path(&owner, account, ""),
        &owner.token,
        Some(config_body()),
    )
    .await;
    let path = sync_path(&owner, account, "/runs");

    let empty = send(&app, Method::GET, &path, &owner.token, None).await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.json()["items"], json!([]));
    assert_eq!(empty.json()["total"], 0);

    seed_run(&app.pool, owner.id, account, "succeeded", 1, None).await;
    seed_run(
        &app.pool,
        owner.id,
        account,
        "retry_scheduled",
        2,
        Some(("BANK_UNAVAILABLE", "503 del banco")),
    )
    .await;
    seed_run(
        &app.pool,
        owner.id,
        account,
        "failed",
        1,
        Some((
            "SECURITY_QUESTION_UNKNOWN",
            "¿Nombre de su primera mascota?",
        )),
    )
    .await;

    let list = app
        .send(
            Method::GET,
            &format!("{path}?limit=2&offset=0"),
            Some(&owner.token),
            Some("en"),
            None,
        )
        .await;
    assert_eq!(list.status, StatusCode::OK, "{:?}", list.json());
    assert_no_secrets(&list);
    let body = list.json();
    assert_eq!(body["total"], 3);
    assert_eq!(body["limit"], 2);
    assert_eq!(body["items"].as_array().unwrap().len(), 2);

    let all = app
        .send(Method::GET, &path, Some(&owner.token), Some("en"), None)
        .await;
    let items = all.json()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 3);
    let by_status = |status: &str| {
        items
            .iter()
            .find(|item| item["status"] == status)
            .unwrap_or_else(|| panic!("no {status} run"))
            .clone()
    };

    let failed = by_status("failed");
    assert_eq!(
        failed["failure"]["code"],
        "bank_sync.run.security_question_unknown"
    );
    assert_eq!(
        failed["failure"]["params"]["detail"],
        "¿Nombre de su primera mascota?"
    );
    assert!(
        failed["failure"]["message"]
            .as_str()
            .unwrap()
            .contains("¿Nombre de su primera mascota?")
    );
    assert!(
        failed["failure"]["message"]
            .as_str()
            .unwrap()
            .contains("security question")
    );
    assert_eq!(failed["note"], Value::Null);
    assert_eq!(failed["max_attempts"], 3);
    assert_eq!(failed["period_from"], "2026-11-24");
    assert_eq!(failed["period_to"], "2026-11-27");
    assert_eq!(failed["statement_import_id"], Value::Null);
    assert!(failed["cycle_id"].as_i64().is_some());
    assert!(failed["created_at"].as_str().unwrap().ends_with('Z'));
    assert!(failed["finished_at"].as_str().is_some());
    assert_eq!(failed["attempts"].as_array().unwrap().len(), 1);
    assert_eq!(failed["attempts"][0]["attempt"], 1);
    assert_eq!(failed["attempts"][0]["status"], "failed");
    assert_eq!(
        failed["attempts"][0]["failure"]["code"],
        "bank_sync.run.security_question_unknown"
    );

    let retry = by_status("retry_scheduled");
    assert_eq!(retry["failure"]["code"], "bank_sync.run.bank_unavailable");
    assert_eq!(retry["note"]["code"], "bank_sync.retry_scheduled");
    assert_eq!(retry["note"]["params"]["attempt"], "2");
    assert_eq!(retry["note"]["params"]["attempts"], "3");
    assert!(retry["note"]["params"]["retry_at"].as_str().is_some());
    assert!(
        retry["note"]["message"]
            .as_str()
            .unwrap()
            .contains("Attempt 2 of 3")
    );
    assert!(retry["next_attempt_at"].as_str().is_some());
    assert_eq!(retry["attempts"].as_array().unwrap().len(), 2);

    let succeeded = by_status("succeeded");
    assert_eq!(succeeded["failure"], Value::Null);
    assert_eq!(succeeded["note"], Value::Null);
    assert_eq!(succeeded["attempts"][0]["status"], "succeeded");
    assert_eq!(succeeded["attempts"][0]["failure"], Value::Null);
    app.cleanup().await;
}

#[tokio::test]
async fn configs_summarize_every_bank_account_with_its_last_run() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = queue_app().await else { return };
    reset(&app.pool).await;
    let owner = owner(&app, "sum").await;
    let with_runs = bank_account(&app, &owner, "0134", "Con corridas").await;
    let without_runs = bank_account(&app, &owner, "0134", "Sin corridas").await;
    let _unconfigured = bank_account(&app, &owner, "0134", "Sin config").await;
    let path = format!("/accounts/{}/bank-sync/configs", owner.id);

    let empty = send(&app, Method::GET, &path, &owner.token, None).await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.json(), json!([]));

    for account in [with_runs, without_runs] {
        let saved = send(
            &app,
            Method::PUT,
            &sync_path(&owner, account, ""),
            &owner.token,
            Some(config_body()),
        )
        .await;
        assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    }
    sqlx::query(
        "UPDATE bank_sync_configs SET enabled = FALSE, disabled_reason = 'login_rejected', \
         disabled_at = now() WHERE bank_account_id = $1",
    )
    .bind(without_runs)
    .execute(&app.pool)
    .await
    .unwrap();
    let run = seed_run(
        &app.pool,
        owner.id,
        with_runs,
        "failed",
        1,
        Some(("ACCOUNT_NOT_FOUND", "0000")),
    )
    .await;

    let list = send(&app, Method::GET, &path, &owner.token, None).await;
    assert_eq!(list.status, StatusCode::OK, "{:?}", list.json());
    assert_no_secrets(&list);
    let items = list.json().as_array().unwrap().clone();
    assert_eq!(items.len(), 2);
    let first = items
        .iter()
        .find(|item| item["bank_account_id"] == with_runs)
        .unwrap();
    assert_eq!(first["provider"], "banesco");
    assert_eq!(first["enabled"], true);
    assert_eq!(first["last_run"]["id"], run.to_string());
    assert_eq!(first["last_run"]["status"], "failed");
    assert_eq!(
        first["last_run"]["failure"]["code"],
        "bank_sync.run.account_not_found"
    );
    assert!(first["last_run"]["finished_at"].as_str().is_some());
    let second = items
        .iter()
        .find(|item| item["bank_account_id"] == without_runs)
        .unwrap();
    assert_eq!(second["enabled"], false);
    assert_eq!(second["disabled_reason"], "login_rejected");
    assert_eq!(second["last_run"], Value::Null);

    let stranger = app.user(&owner.admin_token, "sumstranger").await.1;
    let denied = send(&app, Method::GET, &path, &stranger, None).await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    assert_eq!(denied.code(), "access.denied");
    app.cleanup().await;
}

#[tokio::test]
async fn readers_can_read_but_not_change_and_strangers_are_refused() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = queue_app().await else { return };
    reset(&app.pool).await;
    let owner = owner(&app, "acl").await;
    let reader = grant_reader(&app, &owner, "aclreader").await;
    let stranger = app.user(&owner.admin_token, "aclstranger").await.1;
    let account = bank_account(&app, &owner, "0134", "Banesco").await;
    send(
        &app,
        Method::PUT,
        &sync_path(&owner, account, ""),
        &owner.token,
        Some(config_body()),
    )
    .await;

    for tail in ["", "/providers", "/runs"] {
        let path = sync_path(&owner, account, tail);
        let read = send(&app, Method::GET, &path, &reader, None).await;
        assert_eq!(read.status, StatusCode::OK, "reader GET {tail}");
        assert_no_secrets(&read);
        let denied = send(&app, Method::GET, &path, &stranger, None).await;
        assert_eq!(denied.status, StatusCode::FORBIDDEN, "stranger GET {tail}");
        assert_eq!(denied.code(), "access.denied");
    }
    let configs = format!("/accounts/{}/bank-sync/configs", owner.id);
    assert_eq!(
        send(&app, Method::GET, &configs, &reader, None)
            .await
            .status,
        StatusCode::OK
    );

    let writes = [
        (Method::PUT, "", Some(config_body())),
        (Method::POST, "/enable", None),
        (Method::POST, "/disable", None),
    ];
    for (method, tail, body) in writes {
        let path = sync_path(&owner, account, tail);
        let refused = send(&app, method.clone(), &path, &reader, body.clone()).await;
        assert_eq!(
            refused.status,
            StatusCode::FORBIDDEN,
            "reader {method} {tail}"
        );
        assert_eq!(refused.code(), "access.read_only");
        let denied = send(&app, method.clone(), &path, &stranger, body).await;
        assert_eq!(
            denied.status,
            StatusCode::FORBIDDEN,
            "stranger {method} {tail}"
        );
    }
    let unchanged = send(
        &app,
        Method::GET,
        &sync_path(&owner, account, ""),
        &owner.token,
        None,
    )
    .await;
    assert_eq!(
        unchanged.json()["enabled"],
        true,
        "a refused write changed nothing"
    );

    // The owner's own path never reaches another owner's bank account.
    let other = app.user(&owner.admin_token, "aclother").await;
    let foreign = send(
        &app,
        Method::GET,
        &format!("/accounts/{}/bank-accounts/{account}/sync", other.0),
        &other.1,
        None,
    )
    .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    assert_eq!(foreign.code(), "bank_account.not_found");
    app.cleanup().await;
}

#[tokio::test]
async fn saving_is_unavailable_without_a_queue() {
    let _lock = BANK_SYNC.lock().await;
    let Some(app) = app().await else { return };
    let owner = owner(&app, "noq").await;
    let account = bank_account(&app, &owner, "0134", "Banesco").await;
    let saved = send(
        &app,
        Method::PUT,
        &sync_path(&owner, account, ""),
        &owner.token,
        Some(config_body()),
    )
    .await;
    assert_eq!(saved.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(saved.code(), "bank_sync.unavailable");
    assert_no_secrets(&saved);
    let read = send(
        &app,
        Method::GET,
        &sync_path(&owner, account, ""),
        &owner.token,
        None,
    )
    .await;
    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(read.json(), Value::Null);
    app.cleanup().await;
}

// ---------------------------------------------------------------------------
// The settings claim of the dispatcher (S25, finding 2)
// ---------------------------------------------------------------------------

mod settings_claim {
    use std::time::Duration;

    use chrono::{DateTime, TimeZone, Utc};
    use facturas_backend::application::ports::BankSyncCycleRepository;
    use facturas_backend::infrastructure::postgres::bank_sync::PgBankSyncRepository;
    use facturas_backend::infrastructure::postgres::migrate;
    use sqlx::PgPool;

    use crate::support::ScratchDatabase;

    const GENEROUS: Duration = Duration::from_secs(10);

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 11, 10, 1, 0).unwrap()
    }

    /// A database of its own: a claim is global and would take the rows of
    /// any other test.
    async fn scratch(due: Option<DateTime<Utc>>) -> Option<(ScratchDatabase, PgPool)> {
        let (scratch, pool) = ScratchDatabase::create().await?;
        migrate(&pool).await.expect("migrations");
        sqlx::query("UPDATE bank_sync_settings SET enabled = TRUE, next_run_at = $1")
            .bind(due)
            .execute(&pool)
            .await
            .unwrap();
        Some((scratch, pool))
    }

    /// The transaction that locks the settings row: a user saving settings
    /// that has not committed yet, or the other backend's poll.
    async fn lock_row(pool: &PgPool) -> sqlx::Transaction<'static, sqlx::Postgres> {
        let mut holder = pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM bank_sync_settings FOR UPDATE")
            .fetch_one(&mut *holder)
            .await
            .unwrap();
        holder
    }

    /// Backends of this database waiting for a lock, by `pg_locks`.
    async fn waiters(pool: &PgPool) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM pg_locks l JOIN pg_stat_activity a ON a.pid = l.pid \
             WHERE NOT l.granted AND a.datname = current_database()",
        )
        .fetch_one(pool)
        .await
        .unwrap()
    }

    async fn xmax(pool: &PgPool) -> String {
        sqlx::query_scalar("SELECT xmax::text FROM bank_sync_settings")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn cycles(pool: &PgPool) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM bank_sync_cycles")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn an_idle_poll_locks_and_writes_nothing() {
        let tomorrow = now() + chrono::Duration::days(1);
        let Some((scratch, pool)) = scratch(Some(tomorrow)).await else {
            return;
        };
        let repo = PgBankSyncRepository::new(pool.clone());
        let before = xmax(&pool).await;
        for _ in 0..3 {
            assert!(repo.claim_scheduled_cycle(now()).await.unwrap().is_none());
        }
        assert_eq!(
            xmax(&pool).await,
            before,
            "an idle poll left a row lock mark on the settings row"
        );
        scratch.drop(pool).await;
    }

    #[tokio::test]
    async fn an_idle_poll_does_not_wait_for_a_row_lock() {
        let tomorrow = now() + chrono::Duration::days(1);
        let Some((scratch, pool)) = scratch(Some(tomorrow)).await else {
            return;
        };
        let repo = PgBankSyncRepository::new(pool.clone());
        let holder = lock_row(&pool).await;
        let poll = tokio::time::timeout(GENEROUS, repo.claim_scheduled_cycle(now())).await;
        let waiting = waiters(&pool).await;
        holder.rollback().await.unwrap();
        assert!(
            poll.is_ok(),
            "an idle poll waited for a row lock ({waiting} backend(s) waiting)"
        );
        assert!(poll.unwrap().unwrap().is_none());
        scratch.drop(pool).await;
    }

    #[tokio::test]
    async fn a_due_poll_skips_a_locked_row_and_claims_once_it_is_free() {
        let Some((scratch, pool)) = scratch(Some(now() - chrono::Duration::minutes(1))).await
        else {
            return;
        };
        let repo = PgBankSyncRepository::new(pool.clone());
        let holder = lock_row(&pool).await;
        let poll = tokio::time::timeout(GENEROUS, repo.claim_scheduled_cycle(now())).await;
        let waiting = waiters(&pool).await;
        holder.rollback().await.unwrap();
        assert!(
            poll.is_ok(),
            "a poll waited for the other claimer's row lock ({waiting} backend(s) waiting)"
        );
        assert!(
            poll.unwrap().unwrap().is_none(),
            "the locked row is skipped"
        );
        assert_eq!(cycles(&pool).await, 0);

        let claimed = repo.claim_scheduled_cycle(now()).await.unwrap();
        assert!(claimed.is_some(), "the next poll claims it");
        assert_eq!(cycles(&pool).await, 1);
        scratch.drop(pool).await;
    }

    #[tokio::test]
    async fn concurrent_pollers_claim_a_due_setting_exactly_once() {
        let Some((scratch, pool)) = scratch(Some(now() - chrono::Duration::minutes(1))).await
        else {
            return;
        };
        let polls = (0..6).map(|_| {
            let repo = PgBankSyncRepository::new(pool.clone());
            tokio::spawn(async move { repo.claim_scheduled_cycle(now()).await.unwrap() })
        });
        let mut claimed = 0;
        for poll in polls {
            claimed += usize::from(poll.await.unwrap().is_some());
        }
        assert_eq!(claimed, 1);
        assert_eq!(cycles(&pool).await, 1);
        let next: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT next_run_at FROM bank_sync_settings")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(next.unwrap() > now(), "the next run moved forward once");
        scratch.drop(pool).await;
    }

    #[tokio::test]
    async fn a_settings_save_racing_a_poll_wins_and_nothing_is_claimed() {
        let Some((scratch, pool)) = scratch(Some(now() - chrono::Duration::minutes(1))).await
        else {
            return;
        };
        let repo = PgBankSyncRepository::new(pool.clone());
        // The save moved the next run to tomorrow and has not committed.
        let mut save = pool.begin().await.unwrap();
        sqlx::query("UPDATE bank_sync_settings SET next_run_at = $1")
            .bind(now() + chrono::Duration::days(1))
            .execute(&mut *save)
            .await
            .unwrap();
        let during = tokio::time::timeout(GENEROUS, repo.claim_scheduled_cycle(now())).await;
        assert!(during.is_ok(), "the poll waited for the settings save");
        assert!(during.unwrap().unwrap().is_none());
        save.commit().await.unwrap();
        assert!(repo.claim_scheduled_cycle(now()).await.unwrap().is_none());
        assert_eq!(cycles(&pool).await, 0, "the saved schedule was honored");
        scratch.drop(pool).await;
    }

    #[tokio::test]
    async fn a_due_setting_with_an_active_cycle_stays_due_and_creates_nothing() {
        let Some((scratch, pool)) = scratch(Some(now() - chrono::Duration::minutes(1))).await
        else {
            return;
        };
        let repo = PgBankSyncRepository::new(pool.clone());
        assert!(repo.claim_scheduled_cycle(now()).await.unwrap().is_some());
        // The claimed cycle is active; make the setting due again.
        sqlx::query("UPDATE bank_sync_settings SET next_run_at = $1")
            .bind(now() - chrono::Duration::minutes(1))
            .execute(&pool)
            .await
            .unwrap();
        assert!(repo.claim_scheduled_cycle(now()).await.unwrap().is_none());
        assert_eq!(cycles(&pool).await, 1);
        let next: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT next_run_at FROM bank_sync_settings")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(next, Some(now() - chrono::Duration::minutes(1)));
        scratch.drop(pool).await;
    }
}

// ---------------------------------------------------------------------------
// Binance runs against the real repositories: late success, two dispatchers
// ---------------------------------------------------------------------------

mod binance_races {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use axum::http::{Method, StatusCode};
    use chrono::{DateTime, Duration, NaiveDate, Utc};
    use facturas_backend::application::ports::{
        BankSyncCycleRepository, BankSyncRunRepository, BinanceAccountClient,
    };
    use facturas_backend::domain::bank_sync::{RunImport, RunStatus};
    use facturas_backend::domain::binance::{
        BinanceError, BinanceKey, BinanceMovement, BinanceMovementKind, BinanceRestrictions,
    };
    use facturas_backend::infrastructure::microsoft::UnavailableMicrosoft;
    use facturas_backend::infrastructure::postgres::bank_sync::PgBankSyncRepository;
    use serde_json::json;
    use sqlx::PgPool;

    use super::{Owner, owner, send, sync_path};
    use crate::support::{AppOptions, ScratchDatabase, TestApp, app_on_pool_with_binance};

    struct Gate {
        entered: tokio::sync::mpsc::UnboundedSender<()>,
        release: tokio::sync::Notify,
    }

    /// Counts the reads; while a gate is set, a read waits to be released.
    #[derive(Default)]
    struct FakeBinance {
        reads: AtomicUsize,
        gate: std::sync::Mutex<Option<Arc<Gate>>>,
    }

    #[async_trait]
    impl BinanceAccountClient for FakeBinance {
        async fn api_restrictions(
            &self,
            _: &BinanceKey,
        ) -> Result<BinanceRestrictions, BinanceError> {
            Ok(BinanceRestrictions::default())
        }

        async fn usdt_movements(
            &self,
            _: &BinanceKey,
            _: DateTime<Utc>,
            to: DateTime<Utc>,
        ) -> Result<Vec<BinanceMovement>, BinanceError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            let held = self.gate.lock().unwrap().clone();
            if let Some(held) = held {
                let _ = held.entered.send(());
                held.release.notified().await;
            }
            Ok(vec![BinanceMovement {
                kind: BinanceMovementKind::Deposit,
                reference: "tx-1".into(),
                booked_at: to - Duration::hours(1),
                amount_cents: 10_000,
                description: "deposit".into(),
            }])
        }
    }

    async fn app_on(pool: PgPool, binance: Arc<FakeBinance>) -> TestApp {
        app_on_pool_with_binance(
            pool,
            AppOptions {
                bank_sync_queue: true,
                ..AppOptions::default()
            },
            Arc::new(UnavailableMicrosoft),
            binance,
        )
        .await
    }

    /// An owner with a Binance (USDT) account configured for automatic sync.
    async fn binance_owner(app: &TestApp, name: &str) -> (Owner, i64) {
        let owner = owner(app, name).await;
        let created = app
            .send(
                Method::POST,
                &format!("/accounts/{}/bank-accounts", owner.id),
                Some(&owner.token),
                None,
                Some(json!({
                    "bank_code": "9901", "alias": "Binance",
                    "account_mask": "0134****0001", "currency_code": "USDT"
                })),
            )
            .await;
        assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
        let account = created.json()["id"].as_i64().unwrap();
        let saved = send(
            app,
            Method::PUT,
            &sync_path(&owner, account, ""),
            &owner.token,
            Some(json!({
                "username": "KEY-1234", "password": "SECRET-5678",
                "security_answers": [], "account_suffix": "", "enabled": true
            })),
        )
        .await;
        assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
        (owner, account)
    }

    async fn trigger(app: &TestApp, owner: &Owner) {
        let started = send(
            app,
            Method::POST,
            "/admin/bank-sync/cycles",
            &owner.admin_token,
            None,
        )
        .await;
        assert_eq!(started.status, StatusCode::ACCEPTED, "{:?}", started.json());
    }

    async fn count(pool: &PgPool, sql: &'static str, bind: i64) -> i64 {
        sqlx::query_scalar(sql)
            .bind(bind)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_read_that_succeeds_after_the_watchdog_failed_its_attempt_changes_nothing() {
        let Some((scratch, pool)) = ScratchDatabase::create().await else {
            return;
        };
        let binance = Arc::new(FakeBinance::default());
        let (entered, mut reads) = tokio::sync::mpsc::unbounded_channel();
        let gate = Arc::new(Gate {
            entered,
            release: tokio::sync::Notify::new(),
        });
        *binance.gate.lock().unwrap() = Some(gate.clone());
        let app = app_on(pool.clone(), binance.clone()).await;
        let (owner, account) = binance_owner(&app, "late").await;
        trigger(&app, &owner).await;
        let engine = app.services.bank_sync_engine.clone();
        let repo = PgBankSyncRepository::new(pool.clone());

        // The run is running at attempt 1, its read held open.
        let now = Utc::now();
        assert_eq!(engine.dispatch(now).await.unwrap(), 1);
        reads.recv().await.expect("the read started");
        let run_id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM bank_sync_runs")
            .fetch_one(&pool)
            .await
            .unwrap();
        let run = repo.find_run(run_id).await.unwrap().unwrap();
        assert_eq!((run.status, run.attempt), (RunStatus::Running, 1));

        // The watchdog gives up on the attempt first.
        assert_eq!(
            engine
                .watchdog_once(now + Duration::minutes(11))
                .await
                .unwrap(),
            1
        );
        let after_watchdog = repo.find_run(run_id).await.unwrap().unwrap();
        assert_eq!(after_watchdog.status, RunStatus::RetryScheduled);

        // Applying a success of that attempt now reports it did not apply.
        let import = RunImport {
            rows_total: 1,
            rows_inserted: 1,
            rows_duplicated: 0,
            statement_import_id: None,
            imported_period: Some((
                NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
                NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            )),
        };
        assert!(
            !repo
                .apply_success(run_id, 1, Utc::now(), &import)
                .await
                .unwrap()
        );

        // The read finishes with success and imports its movements.
        gate.release.notify_one();
        engine.wait_for_binance_runs().await;
        let run = repo.find_run(run_id).await.unwrap().unwrap();
        assert_eq!(
            run.status,
            RunStatus::RetryScheduled,
            "the watchdog's outcome stands"
        );
        assert_eq!(run.attempt, 1, "the attempt did not change");
        assert_eq!(run.finished_at, after_watchdog.finished_at);
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM statement_imports WHERE bank_account_id = $1",
                account
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM bank_movements WHERE bank_account_id = $1",
                account
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM bank_sync_run_attempts WHERE attempt = $1",
                1
            )
            .await,
            1
        );
        // The cycle was not completed: its run is still to be retried.
        let cycle = repo.running_cycles().await.unwrap();
        assert_eq!(cycle.len(), 1);
        assert!(cycle[0].finished_at.is_none());
        assert!(
            repo.complete_cycle_if_finished(cycle[0].id, Utc::now())
                .await
                .unwrap()
                .is_none()
        );
        app.cleanup().await;
        scratch.drop(pool).await;
    }

    #[tokio::test]
    async fn two_engines_dispatching_the_same_binance_run_read_it_once() {
        let Some((scratch, pool)) = ScratchDatabase::create().await else {
            return;
        };
        let binance = Arc::new(FakeBinance::default());
        let first = app_on(pool.clone(), binance.clone()).await;
        let second = app_on(pool.clone(), binance.clone()).await;
        let (owner, account) = binance_owner(&first, "twice").await;
        let engines = [
            first.services.bank_sync_engine.clone(),
            second.services.bank_sync_engine.clone(),
        ];
        let repo = PgBankSyncRepository::new(pool.clone());
        for round in 1..=15_i64 {
            trigger(&first, &owner).await;
            // The cycle is expanded and its run queued before the race.
            let cycle = repo.claim_queued_cycle(Utc::now()).await.unwrap().unwrap();
            repo.start_cycle_runs(cycle.id, Utc::now()).await.unwrap();
            let before = binance.reads.load(Ordering::SeqCst);
            let barrier = Arc::new(tokio::sync::Barrier::new(2));
            let tasks: Vec<_> = engines
                .iter()
                .map(|engine| {
                    let (engine, barrier) = (engine.clone(), barrier.clone());
                    tokio::spawn(async move {
                        barrier.wait().await;
                        let started = engine.dispatch(Utc::now()).await.unwrap();
                        engine.wait_for_binance_runs().await;
                        started
                    })
                })
                .collect();
            let mut started = 0;
            for task in tasks {
                started += task.await.unwrap();
            }
            assert_eq!(started, 1, "round {round}: one engine started the run");
            assert_eq!(
                binance.reads.load(Ordering::SeqCst) - before,
                1,
                "round {round}: one read"
            );
            let runs = repo.list_runs_for_cycle(cycle.id).await.unwrap();
            assert_eq!(runs.len(), 1);
            assert_eq!(
                (runs[0].status, runs[0].attempt),
                (RunStatus::Succeeded, 1),
                "round {round}"
            );
            let outcomes = count(&pool, "SELECT count(*) FROM bank_sync_run_attempts a JOIN bank_sync_runs r ON r.id = a.run_id WHERE r.cycle_id = $1", cycle.id).await;
            assert_eq!(outcomes, 1, "round {round}: one outcome recorded");
            let done = count(&pool, "SELECT runs_succeeded::bigint FROM bank_sync_cycles WHERE id = $1 AND status = 'completed'", cycle.id).await;
            assert_eq!(done, 1, "round {round}: the cycle completed once");
        }
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM statement_imports WHERE bank_account_id = $1",
                account
            )
            .await,
            15,
            "one import per run, never two for one run"
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM bank_movements WHERE bank_account_id = $1",
                account
            )
            .await,
            1,
            "the same movement is stored once"
        );
        first.cleanup().await;
        second.cleanup().await;
        scratch.drop(pool).await;
    }
}
