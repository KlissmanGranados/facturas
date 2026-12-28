mod admin_access;
mod amounts_in;
mod amounts_version;
mod backups;
mod bank_sync;
mod banks;
mod exchange_rates;
mod exports;
mod grant_levels;
mod indexes;
mod invoice_email;
mod invoice_fixture;
mod invoice_list_golden;
mod invoice_list_pinned;
mod invoice_pages;
mod invoice_summary;
mod mail_senders;
mod mail_templates;
mod maintenance;
mod mfa;
mod numbering;
mod passkeys;
mod pockets;
mod reconciliation;
mod recurring;
mod setup;
mod smtp;
mod smtp_microsoft;
mod support;
mod system_mail;
mod tax_units;
mod timeouts;
mod usdt;
mod user_admin;
mod withholding_tax_unit;

use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::Row;

use support::{JWT_SECRET, MAX_UPLOAD_BYTES, PASSWORD, Reply, TestApp, app};

fn client_body(name: &str, document: &str) -> Value {
    json!({
        "name": name, "document_type": "RIF", "document_number": document,
        "email": "", "phone": "", "address": "", "city": ""
    })
}

fn invoice_body(number: &str, date: &str, client_id: i64) -> Value {
    json!({
        "invoice_number": number, "date": date, "client_id": client_id, "notes": "",
        "currency_code": "USD", "currency_symbol": "$", "exchange_rate": 0.025,
        "rate_currency_code": "VES", "rate_currency_symbol": "Bs",
        "items": [ { "description": "Service", "quantity": 2.0, "unit_price": 50.0 } ],
        "taxes": [ { "tax_id": null, "name": "IVA", "rate": 16.0 } ]
    })
}

async fn owner_with_client(app: &TestApp, admin_token: &str, name: &str) -> (i64, String, i64) {
    let (id, token) = app.user(admin_token, name).await;
    let reply = app
        .send(
            Method::POST,
            &format!("/accounts/{id}/clients"),
            Some(&token),
            None,
            Some(client_body("Acme", "j-123")),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    (id, token, reply.json()["id"].as_i64().unwrap())
}

#[tokio::test]
async fn health_and_errors_use_the_envelope() {
    let Some(app) = app().await else { return };
    let health = app.send(Method::GET, "/health", None, None, None).await;
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(health.json(), json!({ "status": "ok" }));

    let missing = app.send(Method::GET, "/me", None, Some("en"), None).await;
    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);
    assert_eq!(missing.code(), "auth.token_missing");
    assert_eq!(missing.message(), "You must sign in to continue");

    let invalid = app
        .send(Method::GET, "/me", Some("not-a-token"), None, None)
        .await;
    assert_eq!(invalid.status, StatusCode::UNAUTHORIZED);
    assert_eq!(invalid.code(), "auth.token_invalid");
    assert_eq!(
        invalid.message(),
        "La sesión no es válida o ha expirado. Inicie sesión nuevamente"
    );

    let unknown = app
        .send(Method::GET, "/nothing-here", None, Some("fr"), None)
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.message(), "El recurso solicitado no existe");

    let (_, admin_token) = app.admin().await;
    let malformed = app
        .send_raw(
            Method::POST,
            "/users",
            Some(&admin_token),
            "application/json",
            b"{ nope".to_vec(),
        )
        .await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert_eq!(malformed.code(), "request.malformed_json");

    let bad_path = app
        .send(
            Method::GET,
            "/accounts/abc/clients",
            Some(&admin_token),
            Some("en"),
            None,
        )
        .await;
    assert_eq!(bad_path.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_path.code(), "request.invalid_path");
    app.cleanup().await;
}

#[tokio::test]
async fn login_hides_whether_the_user_exists_in_both_languages() {
    let Some(app) = app().await else { return };
    let (admin, _) = app.admin().await;
    for (language, expected) in [
        ("es", "Usuario o contraseña incorrectos"),
        ("en", "Incorrect username or password"),
    ] {
        let wrong = app
            .send(
                Method::POST,
                "/auth/login",
                None,
                Some(language),
                Some(json!({ "username": admin.username, "password": "wrong-password" })),
            )
            .await;
        let unknown = app
            .send(
                Method::POST,
                "/auth/login",
                None,
                Some(language),
                Some(json!({ "username": app.username("ghost"), "password": "wrong-password" })),
            )
            .await;
        assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
        assert_eq!(wrong.bytes, unknown.bytes);
        assert_eq!(wrong.code(), "auth.invalid_credentials");
        assert_eq!(wrong.message(), expected);
    }
    let ok = app
        .send(
            Method::POST,
            "/auth/login",
            None,
            None,
            Some(json!({ "username": format!("  {}  ", admin.username.to_uppercase()), "password": PASSWORD })),
        )
        .await;
    assert_eq!(ok.status, StatusCode::OK);
    let body = ok.json();
    assert!(
        body["token"]
            .as_str()
            .is_some_and(|token| !token.is_empty())
    );
    assert!(body["expires_at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(body["user"]["role"], "admin");
    assert_eq!(body["user"]["display_name"], "Administrator");
    app.cleanup().await;
}

#[tokio::test]
async fn admin_creates_users_and_others_cannot() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let username = app.username("ana");
    let created = app
        .send(
            Method::POST,
            "/users",
            Some(&admin_token),
            None,
            Some(json!({ "username": format!(" {} ", username.to_uppercase()), "display_name": " Ana ", "password": PASSWORD, "role": "user" })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let user = created.json();
    assert_eq!(user["username"], username.as_str());
    assert_eq!(user["display_name"], "Ana");
    assert_eq!(user["role"], "user");
    assert!(user["created_at"].as_str().unwrap().ends_with('Z'));
    let stored_hash: String = sqlx::query("SELECT password_hash FROM users WHERE username = $1")
        .bind(&username)
        .fetch_one(&app.pool)
        .await
        .unwrap()
        .get(0);
    assert!(stored_hash.starts_with("$argon2id$"));

    let duplicated = app
        .send(
            Method::POST,
            "/users",
            Some(&admin_token),
            Some("en"),
            Some(json!({ "username": username, "display_name": "Ana", "password": PASSWORD, "role": "user" })),
        )
        .await;
    assert_eq!(duplicated.status, StatusCode::CONFLICT);
    assert_eq!(
        duplicated.message(),
        "A user with that username already exists"
    );

    for (body, code) in [
        (
            json!({ "username": "x", "display_name": "A", "password": PASSWORD, "role": "user" }),
            "user.username_invalid",
        ),
        (
            json!({ "username": app.username("b"), "display_name": " ", "password": PASSWORD, "role": "user" }),
            "user.display_name_required",
        ),
        (
            json!({ "username": app.username("c"), "display_name": "C", "password": "short", "role": "user" }),
            "user.password_too_short",
        ),
        (
            json!({ "username": app.username("d"), "display_name": "D", "password": PASSWORD, "role": "root" }),
            "user.role_invalid",
        ),
    ] {
        let reply = app
            .send(Method::POST, "/users", Some(&admin_token), None, Some(body))
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(reply.code(), code);
    }

    let ana_token = app.login(&username).await;
    let me = app
        .send(Method::GET, "/me", Some(&ana_token), None, None)
        .await;
    assert_eq!(me.json()["username"], username.as_str());
    for (language, expected) in [
        ("es", "Esta operación requiere un usuario administrador"),
        ("en", "This operation requires an administrator"),
    ] {
        let forbidden = app
            .send(
                Method::POST,
                "/users",
                Some(&ana_token),
                Some(language),
                Some(json!({ "username": app.username("e"), "display_name": "E", "password": PASSWORD, "role": "admin" })),
            )
            .await;
        assert_eq!(forbidden.status, StatusCode::FORBIDDEN);
        assert_eq!(forbidden.message(), expected);
    }
    let list_forbidden = app
        .send(Method::GET, "/users", Some(&ana_token), None, None)
        .await;
    assert_eq!(list_forbidden.status, StatusCode::FORBIDDEN);

    let listed = app
        .send(Method::GET, "/users", Some(&admin_token), None, None)
        .await;
    assert_eq!(listed.status, StatusCode::OK);
    let usernames: Vec<String> = listed
        .json()
        .as_array()
        .unwrap()
        .iter()
        .map(|user| user["username"].as_str().unwrap().to_string())
        .collect();
    let mut sorted = usernames.clone();
    sorted.sort();
    assert_eq!(usernames, sorted);
    assert!(usernames.contains(&username));
    app.cleanup().await;
}

#[tokio::test]
async fn read_access_can_be_granted_and_revoked() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, _) = owner_with_client(&app, &admin_token, "owner").await;
    let (reader_id, reader_token) = app.user(&admin_token, "reader").await;
    let (_, stranger_token) = app.user(&admin_token, "stranger").await;
    let clients_path = format!("/accounts/{owner_id}/clients");

    let denied = app
        .send(
            Method::GET,
            &clients_path,
            Some(&reader_token),
            Some("en"),
            None,
        )
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    assert_eq!(denied.message(), "You do not have access to this account");

    let granted = app
        .send(
            Method::POST,
            "/me/grants",
            Some(&owner_token),
            None,
            Some(json!({ "username": app.username("reader") })),
        )
        .await;
    assert_eq!(granted.status, StatusCode::CREATED);
    assert_eq!(granted.json()["reader"]["id"], reader_id);
    assert!(granted.json()["created_at"].is_string());

    let self_grant = app
        .send(
            Method::POST,
            "/me/grants",
            Some(&owner_token),
            None,
            Some(json!({ "username": app.username("owner") })),
        )
        .await;
    assert_eq!(self_grant.status, StatusCode::UNPROCESSABLE_ENTITY);
    let unknown = app
        .send(
            Method::POST,
            "/me/grants",
            Some(&owner_token),
            None,
            Some(json!({ "username": app.username("nobody") })),
        )
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    let duplicated = app
        .send(
            Method::POST,
            "/me/grants",
            Some(&owner_token),
            Some("es"),
            Some(json!({ "username": app.username("reader") })),
        )
        .await;
    assert_eq!(duplicated.status, StatusCode::CONFLICT);
    assert_eq!(
        duplicated.message(),
        "Ese usuario ya tiene acceso de lectura a su cuenta"
    );

    let grants = app
        .send(Method::GET, "/me/grants", Some(&owner_token), None, None)
        .await;
    assert_eq!(grants.json().as_array().unwrap().len(), 1);

    let accounts = app
        .send(Method::GET, "/accounts", Some(&reader_token), None, None)
        .await;
    let accounts = accounts.json();
    assert_eq!(accounts[0]["owner"]["id"], reader_id);
    assert_eq!(accounts[0]["permission"], "owner");
    assert_eq!(accounts[1]["owner"]["id"], owner_id);
    assert_eq!(accounts[1]["permission"], "read");

    let read = app
        .send(Method::GET, &clients_path, Some(&reader_token), None, None)
        .await;
    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(read.json().as_array().unwrap().len(), 1);
    for path in [
        format!("/accounts/{owner_id}/settings"),
        format!("/accounts/{owner_id}/taxes"),
        format!("/accounts/{owner_id}/invoices"),
        format!("/accounts/{owner_id}/invoices/next-number"),
    ] {
        let reply = app
            .send(Method::GET, &path, Some(&reader_token), None, None)
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{path}");
    }

    let write = app
        .send(
            Method::POST,
            &clients_path,
            Some(&reader_token),
            Some("es"),
            Some(client_body("Other", "J-9")),
        )
        .await;
    assert_eq!(write.status, StatusCode::FORBIDDEN);
    assert_eq!(write.code(), "access.read_only");
    assert_eq!(
        write.message(),
        "Solo tiene acceso de lectura a esta cuenta"
    );
    let settings_write = app
        .send(
            Method::PUT,
            &format!("/accounts/{owner_id}/settings"),
            Some(&reader_token),
            None,
            Some(json!({ "currency_code": "EUR", "currency_symbol": "€", "theme": "dark", "locale": "es" })),
        )
        .await;
    assert_eq!(settings_write.status, StatusCode::FORBIDDEN);

    let stranger = app
        .send(
            Method::GET,
            &clients_path,
            Some(&stranger_token),
            None,
            None,
        )
        .await;
    assert_eq!(stranger.status, StatusCode::FORBIDDEN);
    assert_eq!(stranger.code(), "access.denied");

    let revoked = app
        .send(
            Method::DELETE,
            &format!("/me/grants/{reader_id}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    assert!(revoked.bytes.is_empty());
    let after = app
        .send(Method::GET, &clients_path, Some(&reader_token), None, None)
        .await;
    assert_eq!(after.status, StatusCode::FORBIDDEN);
    let again = app
        .send(
            Method::DELETE,
            &format!("/me/grants/{reader_id}"),
            Some(&owner_token),
            Some("en"),
            None,
        )
        .await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
    assert_eq!(
        again.message(),
        "That user does not have read access to your account"
    );
    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM account_grants WHERE owner_id = $1")
            .bind(owner_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(remaining, 0);
    app.cleanup().await;
}

#[tokio::test]
async fn clients_follow_the_original_rules() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let (other_id, other_token, other_client) =
        owner_with_client(&app, &admin_token, "other").await;
    let path = format!("/accounts/{owner_id}/clients");

    let listed = app
        .send(Method::GET, &path, Some(&owner_token), None, None)
        .await
        .json();
    assert_eq!(
        listed,
        json!([{
            "id": client_id, "name": "Acme", "document_type": "RIF", "document_number": "J-123",
            "email": "", "billing_email": "", "phone": "", "address": "", "city": "", "invoice_count": 0
        }])
    );

    let with_billing = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            None,
            Some(json!({
                "name": "C", "document_type": "RIF", "document_number": "J-3",
                "billing_email": " cobros@acme.test "
            })),
        )
        .await;
    assert_eq!(with_billing.status, StatusCode::CREATED);
    assert_eq!(with_billing.json()["billing_email"], "cobros@acme.test");
    let billing_id = with_billing.json()["id"].as_i64().unwrap();
    let updated = app
        .send(
            Method::PUT,
            &format!("{path}/{billing_id}"),
            Some(&owner_token),
            None,
            Some(json!({
                "name": "C", "document_type": "RIF", "document_number": "J-3",
                "billing_email": "otro@acme.test"
            })),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK);
    assert_eq!(updated.json()["billing_email"], "otro@acme.test");
    let stored: String = sqlx::query_scalar("SELECT billing_email FROM clients WHERE id = $1")
        .bind(billing_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(stored, "otro@acme.test");
    sqlx::query("DELETE FROM clients WHERE id = $1")
        .bind(billing_id)
        .execute(&app.pool)
        .await
        .unwrap();

    let invalid_billing = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            Some("en"),
            Some(json!({
                "name": "D", "document_type": "RIF", "document_number": "J-4",
                "billing_email": "nope"
            })),
        )
        .await;
    assert_eq!(invalid_billing.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        invalid_billing.message(),
        "The billing email \"nope\" is not valid"
    );

    let duplicated = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            Some("es"),
            Some(client_body("Otro", " J-123 ")),
        )
        .await;
    assert_eq!(duplicated.status, StatusCode::CONFLICT);
    assert_eq!(duplicated.message(), "Ya existe un cliente con RIF J-123");

    let invalid_email = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            Some("en"),
            Some(json!({ "name": "B", "document_type": "RIF", "document_number": "J-2", "email": "nope" })),
        )
        .await;
    assert_eq!(invalid_email.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(invalid_email.message(), "The email \"nope\" is not valid");

    let cross = app
        .send(
            Method::PUT,
            &format!("{path}/{other_client}"),
            Some(&owner_token),
            None,
            Some(client_body("Hijack", "J-777")),
        )
        .await;
    assert_eq!(cross.status, StatusCode::NOT_FOUND);
    let untouched: String = sqlx::query_scalar("SELECT name FROM clients WHERE id = $1")
        .bind(other_client)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(untouched, "Acme");
    let cross_delete = app
        .send(
            Method::DELETE,
            &format!("/accounts/{owner_id}/clients/{other_client}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(cross_delete.status, StatusCode::NOT_FOUND);
    let foreign_write = app
        .send(
            Method::DELETE,
            &format!("/accounts/{other_id}/clients/{other_client}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(foreign_write.status, StatusCode::FORBIDDEN);

    let updated = app
        .send(
            Method::PUT,
            &format!("{path}/{client_id}"),
            Some(&owner_token),
            None,
            Some(client_body(" Acme SA ", "j-123")),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK);
    assert_eq!(updated.json()["name"], "Acme SA");

    let invoice = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/invoices"),
            Some(&owner_token),
            None,
            Some(invoice_body("000001", "2026-11-20", client_id)),
        )
        .await;
    assert_eq!(invoice.status, StatusCode::CREATED);
    for (language, expected) in [
        (
            "es",
            "No se puede eliminar: el cliente tiene 1 factura(s) registradas",
        ),
        ("en", "Cannot delete: the client has 1 invoice(s)"),
    ] {
        let blocked = app
            .send(
                Method::DELETE,
                &format!("{path}/{client_id}"),
                Some(&owner_token),
                Some(language),
                None,
            )
            .await;
        assert_eq!(blocked.status, StatusCode::CONFLICT);
        assert_eq!(blocked.message(), expected);
    }
    let second = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            None,
            Some(client_body("Free", "J-5")),
        )
        .await
        .json();
    let deleted = app
        .send(
            Method::DELETE,
            &format!("{path}/{}", second["id"]),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM clients WHERE owner_id = $1")
        .bind(owner_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let _ = other_token;
    app.cleanup().await;
}

#[tokio::test]
async fn taxes_follow_the_original_rules() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token) = app.user(&admin_token, "owner").await;
    let path = format!("/accounts/{owner_id}/taxes");
    let created = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            None,
            Some(json!({ "name": " IVA ", "rate": 16.0, "is_default": true, "active": true })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let tax_id = created.json()["id"].as_i64().unwrap();
    assert_eq!(
        created.json(),
        json!({ "id": tax_id, "name": "IVA", "rate": 16.0, "is_default": true, "active": true, "invoice_count": 0 })
    );
    let duplicated = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            Some("es"),
            Some(json!({ "name": "iva", "rate": 1.0, "is_default": false, "active": true })),
        )
        .await;
    assert_eq!(duplicated.status, StatusCode::CONFLICT);
    assert_eq!(
        duplicated.message(),
        "Ya existe un impuesto llamado \"iva\""
    );
    let bad_rate = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            Some("en"),
            Some(json!({ "name": "X", "rate": 101.0, "is_default": false, "active": true })),
        )
        .await;
    assert_eq!(bad_rate.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad_rate.message(), "The rate must be between 0 and 100 %");
    let inactive = app
        .send(
            Method::PUT,
            &format!("{path}/{tax_id}"),
            Some(&owner_token),
            None,
            Some(json!({ "name": "IVA", "rate": 16.0, "is_default": true, "active": false })),
        )
        .await;
    assert_eq!(inactive.status, StatusCode::OK);
    assert_eq!(inactive.json()["is_default"], false);

    let client = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/clients"),
            Some(&owner_token),
            None,
            Some(client_body("A", "J-1")),
        )
        .await
        .json();
    let mut body = invoice_body("1", "2026-01-01", client["id"].as_i64().unwrap());
    body["taxes"] = json!([{ "tax_id": tax_id, "name": "IVA", "rate": 16.0 }]);
    let invoice = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/invoices"),
            Some(&owner_token),
            None,
            Some(body),
        )
        .await
        .json();
    assert_eq!(invoice["taxes"][0]["tax_id"], tax_id);
    let deleted = app
        .send(
            Method::DELETE,
            &format!("{path}/{tax_id}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let after = app
        .send(
            Method::GET,
            &format!("/accounts/{owner_id}/invoices/{}", invoice["id"]),
            Some(&owner_token),
            None,
            None,
        )
        .await
        .json();
    assert_eq!(after["taxes"][0]["tax_id"], Value::Null);
    assert_eq!(after["taxes"][0]["name"], "IVA");
    assert_eq!(after["taxes"][0]["rate"], 16.0);
    assert_eq!(after["total"], 116.0);
    let missing = app
        .send(
            Method::DELETE,
            &format!("{path}/{tax_id}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    app.cleanup().await;
}

#[tokio::test]
async fn a_withholding_on_one_tax_applies_to_that_tax_line_of_the_invoice() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let (other_id, other_token) = app.user(&admin_token, "other").await;
    let send = |method: Method, path: String, token: String, body: Option<Value>| {
        let app = &app;
        async move {
            app.send(method, &path, Some(&token), Some("en"), body)
                .await
        }
    };
    let tax = send(
        Method::POST,
        format!("/accounts/{owner_id}/taxes"),
        token.clone(),
        Some(json!({ "name": "IVA", "rate": 16.0 })),
    )
    .await;
    assert_eq!(tax.status, StatusCode::CREATED, "{:?}", tax.json());
    let tax_id = tax.json()["id"].as_i64().unwrap();
    let foreign_tax = send(
        Method::POST,
        format!("/accounts/{other_id}/taxes"),
        other_token.clone(),
        Some(json!({ "name": "IVA", "rate": 16.0 })),
    )
    .await;
    let foreign_tax_id = foreign_tax.json()["id"].as_i64().unwrap();

    let withholdings = format!("/accounts/{owner_id}/withholdings");
    let missing = send(
        Method::POST,
        withholdings.clone(),
        token.clone(),
        Some(json!({ "name": "Ret. IVA", "rate": 75.0, "base": "tax" })),
    )
    .await;
    assert_eq!(missing.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing.code(), "withholding.base_tax_required");
    let foreign = send(
        Method::POST,
        withholdings.clone(),
        token.clone(),
        Some(json!({ "name": "Ret. IVA", "rate": 75.0, "base": "tax", "base_tax_id": foreign_tax_id })),
    )
    .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    let created = send(
        Method::POST,
        withholdings,
        token.clone(),
        Some(json!({ "name": "Ret. IVA", "rate": 75.0, "base": "tax", "base_tax_id": tax_id })),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    assert_eq!(created.json()["base"], "tax");
    assert_eq!(created.json()["base_tax_id"], tax_id);
    let withholding_id = created.json()["id"].as_i64().unwrap();

    let invoices = format!("/accounts/{owner_id}/invoices");
    let mut body = invoice_body("1", "2026-01-01", client_id);
    body["items"] = json!([{ "description": "Service", "quantity": 1.0, "unit_price": 1000.0 }]);
    body["taxes"] = json!([
        { "tax_id": tax_id, "name": "IVA", "rate": 16.0 },
        { "tax_id": null, "name": "IGTF", "rate": 3.0, "key": "igtf" }
    ]);
    body["withholdings"] = json!([
        { "withholding_id": withholding_id, "name": "Ret. IVA", "rate": 75.0, "base": "tax", "base_tax_key": "t1" }
    ]);
    let issued = send(
        Method::POST,
        invoices.clone(),
        token.clone(),
        Some(body.clone()),
    )
    .await;
    assert_eq!(issued.status, StatusCode::CREATED, "{:?}", issued.json());
    let id = issued.json()["id"].as_i64().unwrap();
    let fetched = send(Method::GET, format!("{invoices}/{id}"), token.clone(), None)
        .await
        .json();
    assert_eq!(fetched["taxes"][0]["key"], "t1");
    assert_eq!(fetched["taxes"][1]["key"], "igtf");
    assert_eq!(fetched["withholdings"][0]["base"], "tax");
    assert_eq!(fetched["withholdings"][0]["base_tax_key"], "t1");
    assert_eq!(fetched["withholdings"][0]["amount"], 120.0);
    assert_eq!(fetched["withholdings_total"], 120.0);
    assert_eq!(fetched["amount_due"], 1190.0 - 120.0);

    body["withholdings"][0]["base_tax_key"] = json!("nope");
    let unknown = send(Method::POST, invoices, token, Some(body)).await;
    assert_eq!(unknown.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown.code(), "invoice.withholding_base_tax_invalid");
    app.cleanup().await;
}

#[tokio::test]
async fn withholdings_follow_the_tax_rules_and_reduce_the_amount_due() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let (other_id, other_token) = app.user(&admin_token, "other").await;
    let path = format!("/accounts/{owner_id}/withholdings");
    let created = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            None,
            Some(json!({ "name": " Ret. IVA ", "rate": 75.0, "base": "taxes", "is_default": true, "active": true })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let withholding_id = created.json()["id"].as_i64().unwrap();
    assert_eq!(
        created.json(),
        json!({ "id": withholding_id, "name": "Ret. IVA", "rate": 75.0, "base": "taxes", "base_tax_id": null, "subtrahend": null, "subtrahend_currency_code": null, "subtrahend_currency_symbol": null, "subtrahend_kind": "none", "subtrahend_factor": null, "is_default": true, "active": true, "invoice_count": 0 })
    );
    let defaulted = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            None,
            Some(json!({ "name": "Ret. ISLR", "rate": 2.0 })),
        )
        .await;
    assert_eq!(defaulted.status, StatusCode::CREATED);
    assert_eq!(defaulted.json()["base"], "subtotal");
    assert_eq!(defaulted.json()["active"], true);
    let duplicated = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            Some("es"),
            Some(json!({ "name": "ret. iva", "rate": 1.0 })),
        )
        .await;
    assert_eq!(duplicated.status, StatusCode::CONFLICT);
    assert_eq!(
        duplicated.message(),
        "Ya existe una retención llamada \"ret. iva\""
    );
    let bad_rate = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            Some("en"),
            Some(json!({ "name": "X", "rate": 101.0 })),
        )
        .await;
    assert_eq!(bad_rate.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad_rate.message(), "The rate must be between 0 and 100 %");
    let bad_base = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            None,
            Some(json!({ "name": "X", "rate": 1.0, "base": "other" })),
        )
        .await;
    assert!(bad_base.status.is_client_error());
    let listed = app
        .send(Method::GET, &path, Some(&owner_token), None, None)
        .await;
    assert_eq!(listed.json().as_array().unwrap().len(), 2);
    let foreign = app
        .send(Method::GET, &path, Some(&other_token), None, None)
        .await;
    assert_eq!(foreign.status, StatusCode::FORBIDDEN);
    let foreign_write = app
        .send(
            Method::POST,
            &format!("/accounts/{other_id}/withholdings"),
            Some(&owner_token),
            None,
            Some(json!({ "name": "X", "rate": 1.0 })),
        )
        .await;
    assert_eq!(foreign_write.status, StatusCode::FORBIDDEN);

    let mut body = invoice_body("1", "2026-01-01", client_id);
    body["withholdings"] = json!([
        { "withholding_id": withholding_id, "name": "Ret. IVA", "rate": 75.0, "base": "taxes" },
        { "withholding_id": null, "name": "Ret. ISLR", "rate": 2.0, "base": "subtotal" }
    ]);
    let invoices = format!("/accounts/{owner_id}/invoices");
    let invoice = app
        .send(
            Method::POST,
            &invoices,
            Some(&owner_token),
            None,
            Some(body),
        )
        .await
        .json();
    assert_eq!(invoice["withholdings"][0]["withholding_id"], withholding_id);
    assert_eq!(invoice["withholdings"][0]["base"], "taxes");
    assert_eq!(invoice["withholdings"][0]["amount"], 12.0);
    assert_eq!(invoice["withholdings"][0]["subtrahend"], Value::Null);
    assert_eq!(
        invoice["withholdings"][0]["subtrahend_converted"],
        Value::Null
    );
    assert_eq!(invoice["withholdings"][1]["base"], "subtotal");
    assert_eq!(invoice["withholdings"][1]["amount"], 2.0);
    assert_eq!(invoice["total"], 116.0);
    assert_eq!(invoice["withholdings_total"], 14.0);
    assert_eq!(invoice["amount_due"], 102.0);
    assert_eq!(invoice["amount_due_in_rate_currency"], 4080.0);

    let bad = app
        .send(
            Method::POST,
            &invoices,
            Some(&owner_token),
            Some("en"),
            Some({
                let mut body = invoice_body("2", "2026-01-02", client_id);
                body["withholdings"] = json!([{ "name": "Z", "rate": 120.0, "base": "taxes" }]);
                body
            }),
        )
        .await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad.message(), "The withholding \"Z\" is not valid");

    let invoice_path = format!("{invoices}/{}", invoice["id"]);
    let mut update = invoice_body("1", "2026-01-01", client_id);
    update["withholdings"] = json!([{ "withholding_id": withholding_id, "name": "Ret. IVA", "rate": 50.0, "base": "taxes" }]);
    let updated = app
        .send(
            Method::PUT,
            &invoice_path,
            Some(&owner_token),
            None,
            Some(update),
        )
        .await
        .json();
    assert_eq!(updated["withholdings"].as_array().unwrap().len(), 1);
    assert_eq!(updated["amount_due"], 108.0);

    let deleted = app
        .send(
            Method::DELETE,
            &format!("{path}/{withholding_id}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let after = app
        .send(Method::GET, &invoice_path, Some(&owner_token), None, None)
        .await
        .json();
    assert_eq!(after["withholdings"][0]["withholding_id"], Value::Null);
    assert_eq!(after["withholdings"][0]["name"], "Ret. IVA");
    assert_eq!(after["withholdings"][0]["rate"], 50.0);
    assert_eq!(after["amount_due"], 108.0);
    let missing = app
        .send(
            Method::DELETE,
            &format!("{path}/{withholding_id}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    let listed_invoices = app
        .send(Method::GET, &invoices, Some(&owner_token), None, None)
        .await
        .json();
    assert_eq!(listed_invoices[0]["withholdings_total"], 8.0);
    app.cleanup().await;
}

#[tokio::test]
async fn withholding_subtrahend_round_trips_converts_and_needs_a_convertible_currency() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let path = format!("/accounts/{owner_id}/withholdings");
    let created = app
        .send(
            Method::POST,
            &path,
            Some(&token),
            None,
            Some(json!({ "name": "Ret. ISLR", "rate": 3.0, "subtrahend": 400.0, "subtrahend_currency_code": "ves", "subtrahend_currency_symbol": "Bs" })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    assert_eq!(created.json()["subtrahend"], 400.0);
    assert_eq!(created.json()["subtrahend_currency_code"], "VES");
    assert_eq!(created.json()["subtrahend_currency_symbol"], "Bs");
    let id = created.json()["id"].as_i64().unwrap();
    let plain = app
        .send(
            Method::POST,
            &path,
            Some(&token),
            None,
            Some(json!({ "name": "Ret. IVA", "rate": 75.0, "subtrahend": 0.0 })),
        )
        .await;
    assert_eq!(plain.json()["subtrahend"], Value::Null);
    assert_eq!(plain.json()["subtrahend_currency_code"], Value::Null);
    assert_eq!(plain.json()["subtrahend_currency_symbol"], Value::Null);
    let missing = app
        .send(
            Method::POST,
            &path,
            Some(&token),
            Some("en"),
            Some(json!({ "name": "Ret. Z", "rate": 1.0, "subtrahend": 5.0, "subtrahend_currency_code": "USD" })),
        )
        .await;
    assert_eq!(missing.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing.code(), "withholding.subtrahend_currency_required");
    let listed = app
        .send(Method::GET, &path, Some(&token), None, None)
        .await
        .json();
    assert_eq!(listed[0]["subtrahend"], 400.0);
    assert_eq!(listed[0]["subtrahend_currency_code"], "VES");
    assert_eq!(listed[1]["subtrahend"], Value::Null);
    for bad in [json!(-1.0), json!("x")] {
        let reply = app
            .send(
                Method::PUT,
                &format!("{path}/{id}"),
                Some(&token),
                Some("en"),
                Some(json!({ "name": "Ret. ISLR", "rate": 3.0, "subtrahend": bad })),
            )
            .await;
        assert!(reply.status.is_client_error(), "{:?}", reply.json());
    }
    let negative = app
        .send(
            Method::PUT,
            &format!("{path}/{id}"),
            Some(&token),
            Some("en"),
            Some(json!({ "name": "Ret. ISLR", "rate": 3.0, "subtrahend": -1.0, "subtrahend_currency_code": "VES", "subtrahend_currency_symbol": "Bs" })),
        )
        .await;
    assert_eq!(negative.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(negative.code(), "withholding.subtrahend_invalid");
    let cleared = app
        .send(
            Method::PUT,
            &format!("{path}/{id}"),
            Some(&token),
            None,
            Some(json!({ "name": "Ret. ISLR", "rate": 3.0, "subtrahend": null })),
        )
        .await;
    assert_eq!(cleared.json()["subtrahend"], Value::Null);

    let invoices = format!("/accounts/{owner_id}/invoices");
    let mut body = invoice_body("1", "2026-01-01", client_id);
    body["taxes"] = json!([]);
    body["items"] = json!([{ "description": "Service", "quantity": 1.0, "unit_price": 1000.0 }]);
    body["withholdings"] = json!([
        { "withholding_id": id, "name": "Ret. ISLR", "rate": 3.0, "base": "subtotal", "subtrahend": 400.0, "subtrahend_currency_code": "VES", "subtrahend_currency_symbol": "Bs" },
        { "withholding_id": null, "name": "Ret. X", "rate": 1.0, "base": "subtotal" }
    ]);
    let invoice = app
        .send(
            Method::POST,
            &invoices,
            Some(&token),
            None,
            Some(body.clone()),
        )
        .await
        .json();
    assert_eq!(invoice["withholdings"][0]["subtrahend"], 400.0);
    assert_eq!(
        invoice["withholdings"][0]["subtrahend_currency_code"],
        "VES"
    );
    assert_eq!(
        invoice["withholdings"][0]["subtrahend_currency_symbol"],
        "Bs"
    );
    assert_eq!(invoice["withholdings"][0]["subtrahend_converted"], 10.0);
    assert_eq!(invoice["withholdings"][0]["amount"], 20.0);
    assert_eq!(invoice["withholdings"][1]["subtrahend"], Value::Null);
    assert_eq!(
        invoice["withholdings"][1]["subtrahend_currency_code"],
        Value::Null
    );
    assert_eq!(
        invoice["withholdings"][1]["subtrahend_currency_symbol"],
        Value::Null
    );
    assert_eq!(
        invoice["withholdings"][1]["subtrahend_converted"],
        Value::Null
    );
    assert_eq!(invoice["withholdings"][1]["amount"], 10.0);
    assert_eq!(invoice["withholdings_total"], 30.0);
    assert_eq!(invoice["amount_due"], 970.0);
    let invoice_path = format!("{invoices}/{}", invoice["id"]);

    let mut repriced = body.clone();
    repriced["exchange_rate"] = json!(0.02);
    let repriced = app
        .send(
            Method::PUT,
            &invoice_path,
            Some(&token),
            None,
            Some(repriced),
        )
        .await
        .json();
    assert_eq!(repriced["withholdings"][0]["subtrahend"], 400.0);
    assert_eq!(repriced["withholdings"][0]["subtrahend_converted"], 8.0);
    assert_eq!(repriced["withholdings"][0]["amount"], 22.0);

    let mut euro = body.clone();
    euro["currency_code"] = json!("USD");
    euro["rate_currency_code"] = json!("EUR");
    euro["withholdings"][0]["subtrahend_currency_code"] = json!("GBP");
    euro["withholdings"][0]["subtrahend_currency_symbol"] = json!("L");
    for (method, target) in [
        (Method::POST, invoices.clone()),
        (Method::PUT, invoice_path.clone()),
    ] {
        let rejected = app
            .send(
                method,
                &target,
                Some(&token),
                Some("en"),
                Some(euro.clone()),
            )
            .await;
        assert_eq!(rejected.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(rejected.code(), "invoice.subtrahend_currency_unavailable");
        assert!(rejected.message().contains("Ret. ISLR"));
        assert!(rejected.message().contains("GBP"));
    }
    let stored = app
        .send(Method::GET, &invoice_path, Some(&token), None, None)
        .await
        .json();
    assert_eq!(stored["withholdings"][0]["subtrahend_converted"], 8.0);

    let mut negative = body.clone();
    negative["withholdings"][0]["subtrahend"] = json!(-5.0);
    let rejected = app
        .send(Method::POST, &invoices, Some(&token), None, Some(negative))
        .await;
    assert_eq!(rejected.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(rejected.code(), "invoice.withholding_invalid");

    let mut no_currency = body.clone();
    no_currency["withholdings"][0]["subtrahend_currency_code"] = Value::Null;
    let rejected = app
        .send(
            Method::POST,
            &invoices,
            Some(&token),
            None,
            Some(no_currency),
        )
        .await;
    assert_eq!(rejected.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(rejected.code(), "invoice.withholding_invalid");

    let mut usd_on_ves = invoice_body("2", "2026-01-02", client_id);
    usd_on_ves["currency_code"] = json!("VES");
    usd_on_ves["currency_symbol"] = json!("Bs");
    usd_on_ves["rate_currency_code"] = json!("USD");
    usd_on_ves["rate_currency_symbol"] = json!("$");
    usd_on_ves["exchange_rate"] = json!(40.0);
    usd_on_ves["taxes"] = json!([]);
    usd_on_ves["items"] =
        json!([{ "description": "Service", "quantity": 1.0, "unit_price": 100000.0 }]);
    usd_on_ves["withholdings"] = json!([
        { "withholding_id": null, "name": "Ret. ISLR", "rate": 3.0, "base": "subtotal", "subtrahend": 10.0, "subtrahend_currency_code": "usd", "subtrahend_currency_symbol": "$" }
    ]);
    let converted = app
        .send(
            Method::POST,
            &invoices,
            Some(&token),
            None,
            Some(usd_on_ves),
        )
        .await;
    assert_eq!(
        converted.status,
        StatusCode::CREATED,
        "{:?}",
        converted.json()
    );
    let converted = converted.json();
    assert_eq!(converted["withholdings"][0]["subtrahend"], 10.0);
    assert_eq!(
        converted["withholdings"][0]["subtrahend_currency_code"],
        "USD"
    );
    assert_eq!(
        converted["withholdings"][0]["subtrahend_currency_symbol"],
        "$"
    );
    assert_eq!(converted["withholdings"][0]["subtrahend_converted"], 400.0);
    assert_eq!(converted["withholdings"][0]["amount"], 2600.0);
    app.cleanup().await;
}

#[tokio::test]
async fn invoices_follow_the_original_rules() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let (other_id, other_token, other_client) =
        owner_with_client(&app, &admin_token, "other").await;
    let path = format!("/accounts/{owner_id}/invoices");

    let empty_next = app
        .send(
            Method::GET,
            &format!("{path}/next-number"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(empty_next.json(), json!({ "invoice_number": "000001" }));
    let no_rate = app
        .send(
            Method::GET,
            &format!("{path}/last-rate?currency_code=USD&rate_currency_code=VES"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(no_rate.json(), json!({ "exchange_rate": null }));

    let created = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            None,
            Some(invoice_body(" 000001 ", "2026-11-20", client_id)),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let invoice = created.json();
    let invoice_id = invoice["id"].as_i64().unwrap();
    assert_eq!(invoice["invoice_number"], "000001");
    assert_eq!(invoice["date"], "2026-11-20");
    assert_eq!(invoice["client_name"], "Acme");
    assert_eq!(invoice["client_document_type"], "RIF");
    assert_eq!(invoice["client_document_number"], "J-123");
    assert_eq!(invoice["items"][0]["subtotal"], 100.0);
    assert_eq!(invoice["taxes"][0]["amount"], 16.0);
    assert_eq!(invoice["subtotal"], 100.0);
    assert_eq!(invoice["taxes_total"], 16.0);
    assert_eq!(invoice["total"], 116.0);
    assert_eq!(invoice["total_in_rate_currency"], 4640.0);
    assert_eq!(invoice["withholdings"], json!([]));
    assert_eq!(invoice["withholdings_total"], 0.0);
    assert_eq!(invoice["amount_due"], 116.0);
    assert_eq!(invoice["amount_due_in_rate_currency"], 4640.0);
    assert_eq!(invoice["attachment_count"], 0);

    // Collection notes are numbered by the server, so a duplicate can only be
    // a payment note's hand-typed number.
    let mut supplier_note = invoice_body("000001", "2026-11-21", client_id);
    supplier_note["direction"] = json!("received");
    supplier_note["supplier_reference"] = json!("000001");
    let received = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            None,
            Some(supplier_note.clone()),
        )
        .await;
    assert_eq!(
        received.status,
        StatusCode::CREATED,
        "{:?}",
        received.json()
    );
    for (language, expected) in [
        (
            "es",
            "Ya existe una nota de pago con la referencia de proveedor \"000001\" para este proveedor",
        ),
        (
            "en",
            "A payment note with supplier reference \"000001\" already exists for this supplier",
        ),
    ] {
        let duplicated = app
            .send(
                Method::POST,
                &path,
                Some(&owner_token),
                Some(language),
                Some(supplier_note.clone()),
            )
            .await;
        assert_eq!(duplicated.status, StatusCode::CONFLICT);
        assert_eq!(duplicated.code(), "invoice.supplier_reference_duplicated");
        assert_eq!(duplicated.message(), expected);
    }

    let foreign_client = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            None,
            Some(invoice_body("000002", "2026-11-21", other_client)),
        )
        .await;
    assert_eq!(foreign_client.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(foreign_client.code(), "invoice.client_invalid");

    let mut same_currency = invoice_body("F0009", "2026-10-01", client_id);
    same_currency["rate_currency_code"] = json!("usd");
    same_currency["exchange_rate"] = json!(0.0);
    same_currency["items"] = json!([
        { "description": "  Kept ", "quantity": 0.333, "unit_price": 10.0 },
        { "description": "   ", "quantity": 0.0, "unit_price": -1.0 }
    ]);
    same_currency["taxes"] = json!([]);
    let second = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            None,
            Some(same_currency),
        )
        .await;
    assert_eq!(second.status, StatusCode::CREATED, "{:?}", second.json());
    let second = second.json();
    assert_eq!(second["exchange_rate"], 1.0);
    assert_eq!(second["rate_currency_code"], "USD");
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(second["items"][0]["description"], "Kept");
    assert_eq!(second["subtotal"], 3.33);

    let next = app
        .send(
            Method::GET,
            &format!("{path}/next-number"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(next.json(), json!({ "invoice_number": "000003" }));
    let rate = app
        .send(
            Method::GET,
            &format!("{path}/last-rate?currency_code=usd&rate_currency_code=ves"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(rate.json(), json!({ "exchange_rate": 0.025 }));

    let listed = app
        .send(Method::GET, &path, Some(&owner_token), None, None)
        .await
        .json();
    let numbers: Vec<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["invoice_number"].as_str().unwrap())
        .collect();
    assert_eq!(numbers, vec!["000001", "000002"]);
    let by_number = app
        .send(
            Method::GET,
            &format!("{path}?number=0002&client_document="),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(by_number.json().as_array().unwrap().len(), 1);
    let by_document = app
        .send(
            Method::GET,
            &format!("{path}?client_document=j.12%203"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(by_document.json().as_array().unwrap().len(), 2);
    let by_dates = app
        .send(
            Method::GET,
            &format!("{path}?date_from=2026-11-01&date_to=2026-11-20"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(by_dates.json().as_array().unwrap().len(), 1);
    let bad_date = app
        .send(
            Method::GET,
            &format!("{path}?date_from=2026-13-01"),
            Some(&owner_token),
            Some("es"),
            None,
        )
        .await;
    assert_eq!(bad_date.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        bad_date.message(),
        "La fecha \"desde\" no es válida (use AAAA-MM-DD)"
    );
    let inverted = app
        .send(
            Method::GET,
            &format!("{path}?date_from=2026-12-01&date_to=2026-01-01"),
            Some(&owner_token),
            Some("en"),
            None,
        )
        .await;
    assert_eq!(inverted.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        inverted.message(),
        "The \"from\" date cannot be after the \"to\" date"
    );

    let mut changed = invoice_body("000001", "2026-11-20", client_id);
    changed["items"] = json!([{ "description": "Other", "quantity": 1.0, "unit_price": 10.0 }]);
    changed["taxes"] = json!([]);
    let updated = app
        .send(
            Method::PUT,
            &format!("{path}/{invoice_id}"),
            Some(&owner_token),
            None,
            Some(changed.clone()),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK);
    assert_eq!(updated.json()["total"], 10.0);
    let items: i64 = sqlx::query_scalar("SELECT count(*) FROM invoice_items WHERE invoice_id = $1")
        .bind(invoice_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let taxes: i64 = sqlx::query_scalar("SELECT count(*) FROM invoice_taxes WHERE invoice_id = $1")
        .bind(invoice_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!((items, taxes), (1, 0));

    let mut empty_items = changed.clone();
    empty_items["items"] = json!([{ "description": " ", "quantity": 1.0, "unit_price": 1.0 }]);
    let rejected = app
        .send(
            Method::PUT,
            &format!("{path}/{invoice_id}"),
            Some(&owner_token),
            Some("es"),
            Some(empty_items),
        )
        .await;
    assert_eq!(rejected.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        rejected.message(),
        "Debe agregar al menos un ítem con descripción"
    );

    let cross_get = app
        .send(
            Method::GET,
            &format!("/accounts/{other_id}/invoices/{invoice_id}"),
            Some(&other_token),
            None,
            None,
        )
        .await;
    assert_eq!(cross_get.status, StatusCode::NOT_FOUND);
    let cross_delete = app
        .send(
            Method::DELETE,
            &format!("/accounts/{other_id}/invoices/{invoice_id}"),
            Some(&other_token),
            None,
            None,
        )
        .await;
    assert_eq!(cross_delete.status, StatusCode::NOT_FOUND);
    let other_next = app
        .send(
            Method::GET,
            &format!("/accounts/{other_id}/invoices/next-number"),
            Some(&other_token),
            None,
            None,
        )
        .await;
    assert_eq!(other_next.json(), json!({ "invoice_number": "000001" }));

    let deleted = app
        .send(
            Method::DELETE,
            &format!("{path}/{invoice_id}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let gone = app
        .send(
            Method::GET,
            &format!("{path}/{invoice_id}"),
            Some(&owner_token),
            Some("en"),
            None,
        )
        .await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    assert_eq!(gone.message(), "The invoice does not exist");
    let leftovers: i64 =
        sqlx::query_scalar("SELECT count(*) FROM invoice_items WHERE invoice_id = $1")
            .bind(invoice_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(leftovers, 0);
    app.cleanup().await;
}

#[tokio::test]
async fn settings_default_and_validate() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token) = app.user(&admin_token, "owner").await;
    let path = format!("/accounts/{owner_id}/settings");
    let defaults = app
        .send(Method::GET, &path, Some(&owner_token), None, None)
        .await;
    assert_eq!(
        defaults.json(),
        json!({
            "currency_code": "USD", "currency_symbol": "$", "theme": "dark", "locale": "es",
            "issuer_name": "", "issuer_document": "", "issuer_address": "", "issuer_phone": "", "issuer_email": ""
        })
    );
    let saved = app
        .send(
            Method::PUT,
            &path,
            Some(&owner_token),
            None,
            Some(json!({
                "currency_code": " ves ", "currency_symbol": " Bs ", "theme": "light", "locale": "en",
                "issuer_name": " Me ", "issuer_document": "", "issuer_address": "", "issuer_phone": "", "issuer_email": ""
            })),
        )
        .await;
    assert_eq!(saved.status, StatusCode::OK);
    assert_eq!(saved.json()["currency_code"], "VES");
    assert_eq!(saved.json()["issuer_name"], "Me");
    assert_eq!(
        app.send(Method::GET, &path, Some(&owner_token), None, None)
            .await
            .json(),
        saved.json()
    );
    for (body, code) in [
        (
            json!({ "currency_code": "", "currency_symbol": "$", "theme": "dark", "locale": "es" }),
            "settings.currency_required",
        ),
        (
            json!({ "currency_code": "USD", "currency_symbol": "$", "theme": "blue", "locale": "es" }),
            "settings.theme_invalid",
        ),
        (
            json!({ "currency_code": "USD", "currency_symbol": "$", "theme": "dark", "locale": "fr" }),
            "settings.locale_invalid",
        ),
    ] {
        let reply = app
            .send(
                Method::PUT,
                &path,
                Some(&owner_token),
                Some("en"),
                Some(body),
            )
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(reply.code(), code);
    }
    app.cleanup().await;
}

#[tokio::test]
async fn attachments_are_stored_scoped_and_cleaned_up() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let (_, reader_token) = app.user(&admin_token, "reader").await;
    app.send(
        Method::POST,
        "/me/grants",
        Some(&owner_token),
        None,
        Some(json!({ "username": app.username("reader") })),
    )
    .await;
    let invoice = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/invoices"),
            Some(&owner_token),
            None,
            Some(invoice_body("1", "2026-11-20", client_id)),
        )
        .await
        .json();
    let invoice_id = invoice["id"].as_i64().unwrap();
    let path = format!("/accounts/{owner_id}/invoices/{invoice_id}/attachments");

    let uploaded = app
        .upload(
            &path,
            &owner_token,
            &[
                ("file", "../receipt.txt", b"hello"),
                ("file", "b.txt", b"bye"),
            ],
        )
        .await;
    assert_eq!(
        uploaded.status,
        StatusCode::CREATED,
        "{:?}",
        uploaded.json()
    );
    let attachments = uploaded.json();
    assert_eq!(attachments.as_array().unwrap().len(), 2);
    assert_eq!(attachments[0]["file_name"], "receipt.txt");
    assert_eq!(attachments[0]["content_type"], "text/plain");
    assert_eq!(attachments[0]["size_bytes"], 5);
    assert_eq!(attachments[0]["invoice_id"], invoice_id);
    assert_eq!(app.stored_files(), 2);
    assert_eq!(attachments[0]["send_by_email"], false);
    let flag_path = format!(
        "{path}/{}/send-by-email",
        attachments[0]["id"].as_i64().unwrap()
    );
    let denied = app
        .send(
            Method::PUT,
            &flag_path,
            Some(&reader_token),
            None,
            Some(json!({ "send_by_email": true })),
        )
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    let flagged = app
        .send(
            Method::PUT,
            &flag_path,
            Some(&owner_token),
            None,
            Some(json!({ "send_by_email": true })),
        )
        .await;
    assert_eq!(flagged.status, StatusCode::OK, "{:?}", flagged.json());
    assert_eq!(flagged.json()["send_by_email"], true);
    assert_eq!(flagged.json()["file_name"], "receipt.txt");
    let missing_flag = app
        .send(
            Method::PUT,
            &format!("{path}/999999/send-by-email"),
            Some(&owner_token),
            None,
            Some(json!({ "send_by_email": true })),
        )
        .await;
    assert_eq!(missing_flag.status, StatusCode::NOT_FOUND);
    let stored_name: String =
        sqlx::query_scalar("SELECT stored_name FROM invoice_attachments WHERE id = $1")
            .bind(attachments[0]["id"].as_i64().unwrap())
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert!(!stored_name.contains("receipt"));

    let counted = app
        .send(
            Method::GET,
            &format!("/accounts/{owner_id}/invoices/{invoice_id}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(counted.json()["attachment_count"], 2);

    let too_large = vec![b'x'; MAX_UPLOAD_BYTES + 1];
    let rejected = app
        .upload(&path, &owner_token, &[("file", "big.bin", &too_large)])
        .await;
    assert_eq!(rejected.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(rejected.code(), "attachment.too_large");
    assert_eq!(app.stored_files(), 2);

    let no_file = app
        .upload(&path, &owner_token, &[("other", "x.txt", b"x")])
        .await;
    assert_eq!(no_file.status, StatusCode::BAD_REQUEST);
    assert_eq!(no_file.code(), "attachment.file_missing");

    let not_multipart = app
        .send(
            Method::POST,
            &path,
            Some(&owner_token),
            None,
            Some(json!({})),
        )
        .await;
    assert_eq!(not_multipart.status, StatusCode::BAD_REQUEST);
    assert_eq!(not_multipart.code(), "request.invalid_multipart");

    let reader_upload = app
        .upload(&path, &reader_token, &[("file", "r.txt", b"r")])
        .await;
    assert_eq!(reader_upload.status, StatusCode::FORBIDDEN);

    let listed = app
        .send(Method::GET, &path, Some(&reader_token), None, None)
        .await;
    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(listed.json().as_array().unwrap().len(), 2);

    let first = attachments[0]["id"].as_i64().unwrap();
    let download = app
        .send(
            Method::GET,
            &format!("{path}/{first}"),
            Some(&reader_token),
            None,
            None,
        )
        .await;
    assert_eq!(download.status, StatusCode::OK);
    assert_eq!(download.bytes, b"hello");
    assert_eq!(download.headers[CONTENT_TYPE], "text/plain");
    assert_eq!(
        download.headers[CONTENT_DISPOSITION],
        "attachment; filename=\"receipt.txt\""
    );

    let reader_delete = app
        .send(
            Method::DELETE,
            &format!("{path}/{first}"),
            Some(&reader_token),
            None,
            None,
        )
        .await;
    assert_eq!(reader_delete.status, StatusCode::FORBIDDEN);
    let deleted = app
        .send(
            Method::DELETE,
            &format!("{path}/{first}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert_eq!(app.stored_files(), 1);
    let missing = app
        .send(
            Method::GET,
            &format!("{path}/{first}"),
            Some(&owner_token),
            Some("en"),
            None,
        )
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.message(), "The attachment does not exist");

    let removed = app
        .send(
            Method::DELETE,
            &format!("/accounts/{owner_id}/invoices/{invoice_id}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    assert_eq!(app.stored_files(), 0);
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM invoice_attachments WHERE invoice_id = $1")
            .bind(invoice_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(rows, 0);
    app.cleanup().await;
}

const ALG_NONE_HEADER: &str = "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0";
const TOKEN_SEPARATOR: char = '.';
const EXPIRED_SECONDS_AGO: i64 = 3600;
const NOSNIFF: &str = "nosniff";
const X_CONTENT_TYPE_OPTIONS: &str = "x-content-type-options";

fn token_parts(token: &str) -> Vec<String> {
    token.split(TOKEN_SEPARATOR).map(str::to_string).collect()
}

#[tokio::test]
async fn forged_and_expired_tokens_are_rejected() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (alice_id, alice_token) = app.user(&admin_token, "alice").await;
    let (_, bob_token) = app.user(&admin_token, "bob").await;
    let alice = token_parts(&alice_token);
    let bob = token_parts(&bob_token);

    let alg_none = format!("{ALG_NONE_HEADER}.{}.", alice[1]);
    let swapped_payload = format!("{}.{}.{}", bob[0], alice[1], bob[2]);
    let now = chrono::Utc::now().timestamp();
    let expired = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &json!({ "sub": alice_id.to_string(), "iat": now - 2 * EXPIRED_SECONDS_AGO, "exp": now - EXPIRED_SECONDS_AGO }),
        &jsonwebtoken::EncodingKey::from_secret(JWT_SECRET.as_bytes()).unwrap(),
    )
    .unwrap();

    for forged in [alg_none, swapped_payload, expired] {
        let reply = app
            .send(Method::GET, "/me", Some(&forged), None, None)
            .await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{forged}");
        assert_eq!(reply.code(), "auth.token_invalid");
    }
    let control = app
        .send(Method::GET, "/me", Some(&alice_token), None, None)
        .await;
    assert_eq!(control.status, StatusCode::OK);
    app.cleanup().await;
}

#[tokio::test]
async fn ids_from_another_account_never_resolve() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (a_id, a_token, a_client) = owner_with_client(&app, &admin_token, "owner-a").await;
    let (b_id, b_token, b_client) = owner_with_client(&app, &admin_token, "owner-b").await;
    let a_invoice = app
        .send(
            Method::POST,
            &format!("/accounts/{a_id}/invoices"),
            Some(&a_token),
            None,
            Some(invoice_body("A1", "2026-11-20", a_client)),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let a_attachment = app
        .upload(
            &format!("/accounts/{a_id}/invoices/{a_invoice}/attachments"),
            &a_token,
            &[("file", "a.txt", b"a")],
        )
        .await
        .json()[0]["id"]
        .as_i64()
        .unwrap();
    let b_invoice = app
        .send(
            Method::POST,
            &format!("/accounts/{b_id}/invoices"),
            Some(&b_token),
            None,
            Some(invoice_body("B1", "2026-11-20", b_client)),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();

    let foreign_attachment = app
        .send(
            Method::GET,
            &format!("/accounts/{b_id}/invoices/{a_invoice}/attachments/{a_attachment}"),
            Some(&b_token),
            None,
            None,
        )
        .await;
    assert_eq!(foreign_attachment.status, StatusCode::NOT_FOUND);
    let attachment_under_own_invoice = app
        .send(
            Method::GET,
            &format!("/accounts/{b_id}/invoices/{b_invoice}/attachments/{a_attachment}"),
            Some(&b_token),
            None,
            None,
        )
        .await;
    assert_eq!(attachment_under_own_invoice.status, StatusCode::NOT_FOUND);
    assert_eq!(attachment_under_own_invoice.code(), "attachment.not_found");

    let foreign_client = app
        .send(
            Method::PUT,
            &format!("/accounts/{b_id}/invoices/{b_invoice}"),
            Some(&b_token),
            None,
            Some(invoice_body("B1", "2026-11-20", a_client)),
        )
        .await;
    assert_eq!(foreign_client.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(foreign_client.code(), "invoice.client_invalid");
    app.cleanup().await;
}

#[tokio::test]
async fn revoked_reader_loses_access_with_the_same_token() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, _) = owner_with_client(&app, &admin_token, "owner").await;
    let (reader_id, reader_token) = app.user(&admin_token, "reader").await;
    app.send(
        Method::POST,
        "/me/grants",
        Some(&owner_token),
        None,
        Some(json!({ "username": app.username("reader") })),
    )
    .await;
    let path = format!("/accounts/{owner_id}/clients");
    let before = app
        .send(Method::GET, &path, Some(&reader_token), None, None)
        .await;
    assert_eq!(before.status, StatusCode::OK);

    let revoked = app
        .send(
            Method::DELETE,
            &format!("/me/grants/{reader_id}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    let after = app
        .send(Method::GET, &path, Some(&reader_token), None, None)
        .await;
    assert_eq!(after.status, StatusCode::FORBIDDEN);
    assert_eq!(after.code(), "access.denied");
    app.cleanup().await;
}

#[tokio::test]
async fn mixed_upload_with_an_oversized_file_stores_nothing() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let invoice_id = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/invoices"),
            Some(&owner_token),
            None,
            Some(invoice_body("1", "2026-11-20", client_id)),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let path = format!("/accounts/{owner_id}/invoices/{invoice_id}/attachments");
    let too_large = vec![b'x'; MAX_UPLOAD_BYTES + 1];

    let rejected = app
        .upload(
            &path,
            &owner_token,
            &[("file", "ok.txt", b"ok"), ("file", "big.bin", &too_large)],
        )
        .await;
    assert_eq!(rejected.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(app.stored_files(), 0);
    let listed = app
        .send(Method::GET, &path, Some(&owner_token), None, None)
        .await;
    assert_eq!(listed.json().as_array().unwrap().len(), 0);
    app.cleanup().await;
}

#[tokio::test]
async fn filters_treat_sql_as_plain_text() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    app.send(
        Method::POST,
        &format!("/accounts/{owner_id}/invoices"),
        Some(&owner_token),
        None,
        Some(invoice_body("1", "2026-11-20", client_id)),
    )
    .await;

    let reply = app
        .send(
            Method::GET,
            &format!("/accounts/{owner_id}/invoices?number=%27%20OR%201%3D1--"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json(), json!([]));
    let all = app
        .send(
            Method::GET,
            &format!("/accounts/{owner_id}/invoices"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(all.json().as_array().unwrap().len(), 1);
    app.cleanup().await;
}

#[tokio::test]
async fn downloads_disable_content_sniffing() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let invoice_id = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/invoices"),
            Some(&owner_token),
            None,
            Some(invoice_body("1", "2026-11-20", client_id)),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let path = format!("/accounts/{owner_id}/invoices/{invoice_id}/attachments");
    let attachment = app
        .upload(&path, &owner_token, &[("file", "page.html", b"<p>x</p>")])
        .await
        .json()[0]["id"]
        .as_i64()
        .unwrap();

    let download = app
        .send(
            Method::GET,
            &format!("{path}/{attachment}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(download.status, StatusCode::OK);
    assert_eq!(download.headers[X_CONTENT_TYPE_OPTIONS], NOSNIFF);
    app.cleanup().await;
}

#[tokio::test]
async fn invoice_pdf_downloads_for_owner_and_readers_only() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let (_, reader_token) = app.user(&admin_token, "reader").await;
    let (_, stranger_token) = app.user(&admin_token, "stranger").await;
    app.send(
        Method::POST,
        "/me/grants",
        Some(&owner_token),
        None,
        Some(json!({ "username": app.username("reader") })),
    )
    .await;
    let mut body = invoice_body("000007", "2026-11-20", client_id);
    body["currency_code"] = json!("VES");
    body["currency_symbol"] = json!("Bs");
    body["exchange_rate"] = json!(40.0);
    body["rate_currency_code"] = json!("USD");
    body["rate_currency_symbol"] = json!("$");
    let created = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/invoices"),
            Some(&owner_token),
            None,
            Some(body),
        )
        .await
        .json();
    assert_eq!(created["total"], 116.0);
    assert_eq!(created["total_in_rate_currency"], 2.9);
    let invoice_id = created["id"].as_i64().unwrap();
    let path = format!("/accounts/{owner_id}/invoices/{invoice_id}/pdf");

    for token in [&owner_token, &reader_token] {
        let pdf = app.send(Method::GET, &path, Some(token), None, None).await;
        assert_eq!(pdf.status, StatusCode::OK);
        assert_eq!(pdf.headers[CONTENT_TYPE], "application/pdf");
        assert_eq!(
            pdf.headers[CONTENT_DISPOSITION],
            "attachment; filename=\"nota-de-cobro-000001.pdf\""
        );
        assert_eq!(pdf.headers[X_CONTENT_TYPE_OPTIONS], NOSNIFF);
        assert!(pdf.bytes.starts_with(b"%PDF-1.4"));
        let content: String = pdf.bytes.iter().map(|byte| char::from(*byte)).collect();
        assert!(content.contains("(Tasa de cambio: 1 USD = 40,00 VES)"));
        assert!(content.contains("($2,90)"));
    }

    let stranger = app
        .send(Method::GET, &path, Some(&stranger_token), None, None)
        .await;
    assert_eq!(stranger.status, StatusCode::FORBIDDEN);
    assert_eq!(stranger.code(), "access.denied");
    let missing = app
        .send(
            Method::GET,
            &format!("/accounts/{owner_id}/invoices/999999999/pdf"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.code(), "invoice.not_found");
    let anonymous = app.send(Method::GET, &path, None, None, None).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    app.cleanup().await;
}

/// Entry names from the central directory of a ZIP archive.
fn zip_names(archive: &[u8]) -> Vec<String> {
    let u16_at = |at: usize| usize::from(u16::from_le_bytes([archive[at], archive[at + 1]]));
    let u32_at = |at: usize| {
        u32::from_le_bytes([
            archive[at],
            archive[at + 1],
            archive[at + 2],
            archive[at + 3],
        ]) as usize
    };
    let end = archive.len() - 22;
    assert_eq!(u32_at(end), 0x0605_4b50, "end of central directory");
    let mut at = u32_at(end + 16);
    (0..u16_at(end + 10))
        .map(|_| {
            assert_eq!(u32_at(at), 0x0201_4b50);
            let length = u16_at(at + 28);
            let name = String::from_utf8(archive[at + 46..at + 46 + length].to_vec()).unwrap();
            at += 46 + length;
            name
        })
        .collect()
}

#[tokio::test]
async fn invoice_status_starts_pending_and_only_the_owner_changes_it() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let (_, reader_token) = app.user(&admin_token, "reader").await;
    app.send(
        Method::POST,
        "/me/grants",
        Some(&owner_token),
        None,
        Some(json!({ "username": app.username("reader") })),
    )
    .await;
    let invoices = format!("/accounts/{owner_id}/invoices");
    let mut body = invoice_body("000001", "2026-11-20", client_id);
    body["status"] = json!("PAGADA");
    let created = app
        .send(
            Method::POST,
            &invoices,
            Some(&owner_token),
            None,
            Some(body),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    assert_eq!(
        created.json()["status"],
        "PENDIENTE",
        "create ignores status"
    );
    let id = created.json()["id"].as_i64().unwrap();
    let status_path = format!("{invoices}/{id}/status");

    let read_only = app
        .send(
            Method::PUT,
            &status_path,
            Some(&reader_token),
            None,
            Some(json!({ "status": "PAGADA" })),
        )
        .await;
    assert_eq!(read_only.status, StatusCode::FORBIDDEN);
    assert_eq!(read_only.code(), "access.read_only");
    for bad in ["pagada", "", "PAID"] {
        let invalid = app
            .send(
                Method::PUT,
                &status_path,
                Some(&owner_token),
                Some("es"),
                Some(json!({ "status": bad })),
            )
            .await;
        assert_eq!(invalid.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(invalid.code(), "invoice.status_invalid");
    }
    let missing = app
        .send(
            Method::PUT,
            &format!("{invoices}/999999999/status"),
            Some(&owner_token),
            None,
            Some(json!({ "status": "PAGADA" })),
        )
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.code(), "invoice.not_found");

    let paid = app
        .send(
            Method::PUT,
            &status_path,
            Some(&owner_token),
            None,
            Some(json!({ "status": "PAGADA" })),
        )
        .await;
    assert_eq!(paid.status, StatusCode::OK);
    assert_eq!(paid.json()["status"], "PAGADA");
    assert_eq!(paid.json()["invoice_number"], "000001");
    let edited = app
        .send(
            Method::PUT,
            &format!("{invoices}/{id}"),
            Some(&owner_token),
            None,
            Some(invoice_body("000001", "2026-11-21", client_id)),
        )
        .await;
    assert_eq!(
        edited.json()["status"],
        "PAGADA",
        "editing keeps the status"
    );
    app.send(
        Method::PUT,
        &status_path,
        Some(&owner_token),
        None,
        Some(json!({ "status": "ANULADA" })),
    )
    .await;
    let listed = app
        .send(Method::GET, &invoices, Some(&reader_token), None, None)
        .await;
    assert_eq!(listed.json()[0]["status"], "ANULADA");
    let stored: String = sqlx::query("SELECT status FROM invoices WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .unwrap()
        .get("status");
    assert_eq!(stored, "ANULADA");
    app.cleanup().await;
}

/// Runs the export worker until the export leaves `processing`. Jobs left
/// queued by other tests or earlier runs may be processed first.
async fn process_until_done(app: &TestApp, path: &str, token: &str) -> Value {
    for _ in 0..200 {
        let export = app
            .send(Method::GET, path, Some(token), None, None)
            .await
            .json();
        if export["status"] != "processing" {
            return export;
        }
        app.services.export_worker.run_once().await.unwrap();
    }
    panic!("export {path} never finished");
}

#[tokio::test]
async fn exports_are_queued_processed_downloaded_and_deleted() {
    let Some(app) = app().await else { return };
    let _queue = support::EXPORT_QUEUE.lock().await;
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, _) = owner_with_client(&app, &admin_token, "owner").await;
    let (_, reader_token) = app.user(&admin_token, "reader").await;
    let (_, stranger_token) = app.user(&admin_token, "stranger").await;
    app.send(
        Method::POST,
        "/me/grants",
        Some(&owner_token),
        None,
        Some(json!({ "username": app.username("reader") })),
    )
    .await;
    let client = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/clients"),
            Some(&owner_token),
            None,
            Some(client_body("Empresa anónima", "J-999")),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let invoices = format!("/accounts/{owner_id}/invoices");
    let mut ids = Vec::new();
    for number in ["000001", "000002"] {
        let created = app
            .send(
                Method::POST,
                &invoices,
                Some(&owner_token),
                None,
                Some(invoice_body(number, "2026-11-20", client)),
            )
            .await;
        ids.push(created.json()["id"].as_i64().unwrap());
    }
    let uploaded = app
        .upload(
            &format!("{invoices}/{}/attachments", ids[0]),
            &owner_token,
            &[("file", "Comprobante pago.png", b"png-bytes")],
        )
        .await;
    assert_eq!(uploaded.status, StatusCode::CREATED);
    let request = format!("{invoices}/export");
    let exports = format!("/accounts/{owner_id}/exports");

    let invalid_movement_export = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/movements/export"),
            Some(&reader_token),
            None,
            Some(json!({ "file_name": "movements.csv" })),
        )
        .await;
    assert_eq!(invalid_movement_export.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_movement_export.code(), "request.malformed_json");

    let queued = app
        .send(
            Method::POST,
            &request,
            Some(&reader_token),
            None,
            Some(json!({
                "invoice_ids": [ids[0], ids[1], ids[0]],
                "local_timestamp": "2026-11-21T08:05:09"
            })),
        )
        .await;
    assert_eq!(queued.status, StatusCode::ACCEPTED);
    let queued = queued.json();
    assert_eq!(queued["status"], "processing");
    assert_eq!(queued["file_name"], "facturador-20261121T080509.zip");
    assert_eq!(queued["invoice_count"], 2);
    assert_eq!(queued["size_bytes"], Value::Null);
    let id = queued["id"].as_i64().unwrap();
    let again = app
        .send(
            Method::POST,
            &request,
            Some(&reader_token),
            None,
            Some(json!({ "invoice_ids": [ids[1], ids[0]] })),
        )
        .await;
    assert_eq!(again.status, StatusCode::ACCEPTED);
    assert_eq!(again.json()["id"], id, "same selection while processing");
    let not_ready = app
        .send(
            Method::GET,
            &format!("{exports}/{id}/download"),
            Some(&reader_token),
            Some("es"),
            None,
        )
        .await;
    assert_eq!(not_ready.status, StatusCode::CONFLICT);
    assert_eq!(not_ready.code(), "export.not_ready");
    assert_eq!(
        not_ready.message(),
        "La exportación todavía se está procesando"
    );

    let done = process_until_done(&app, &format!("{exports}/{id}"), &reader_token).await;
    assert_eq!(done["status"], "finished");
    assert!(done["finished_at"].is_string());
    let listed = app
        .send(Method::GET, &exports, Some(&reader_token), None, None)
        .await
        .json();
    assert_eq!(listed[0]["id"], id);
    let owner_view = app
        .send(
            Method::GET,
            &format!("{exports}/{id}"),
            Some(&owner_token),
            None,
            None,
        )
        .await;
    assert_eq!(owner_view.status, StatusCode::NOT_FOUND);
    assert_eq!(owner_view.code(), "export.not_found");
    let stranger = app
        .send(Method::GET, &exports, Some(&stranger_token), None, None)
        .await;
    assert_eq!(stranger.status, StatusCode::FORBIDDEN);

    let download = app
        .send(
            Method::GET,
            &format!("{exports}/{id}/download"),
            Some(&reader_token),
            None,
            None,
        )
        .await;
    assert_eq!(download.status, StatusCode::OK);
    assert_eq!(download.headers[CONTENT_TYPE], "application/zip");
    assert_eq!(
        download.headers[CONTENT_DISPOSITION],
        "attachment; filename=\"facturador-20261121T080509.zip\""
    );
    assert_eq!(
        download.headers["content-length"].to_str().unwrap(),
        done["size_bytes"].to_string()
    );
    assert_eq!(download.headers[X_CONTENT_TYPE_OPTIONS], NOSNIFF);
    let folder = "000001_20-11-2026_Empresa-anonima";
    assert_eq!(
        zip_names(&download.bytes),
        [
            "facturador-20261121T080509.xlsx".to_string(),
            format!("{folder}/"),
            format!("{folder}/{folder}_nota-de-cobro.pdf"),
            format!("{folder}/{folder}_adjunto-1_Comprobante-pago.png"),
            "000002_20-11-2026_Empresa-anonima/".to_string(),
            "000002_20-11-2026_Empresa-anonima/000002_20-11-2026_Empresa-anonima_nota-de-cobro.pdf"
                .to_string(),
        ]
    );

    let csv = app
        .send(
            Method::POST,
            &request,
            Some(&reader_token),
            None,
            Some(json!({
                "invoice_ids": [ids[0]],
                "kind": "invoice_csv",
                "file_name": "invoices.csv"
            })),
        )
        .await;
    assert_eq!(csv.status, StatusCode::ACCEPTED);
    let csv_id = csv.json()["id"].as_i64().unwrap();
    process_until_done(&app, &format!("{exports}/{csv_id}"), &reader_token).await;
    let csv_download = app
        .send(
            Method::GET,
            &format!("{exports}/{csv_id}/download"),
            Some(&reader_token),
            None,
            None,
        )
        .await;
    assert_eq!(csv_download.status, StatusCode::OK);
    assert_eq!(
        csv_download.headers[CONTENT_TYPE],
        "text/csv; charset=utf-8"
    );
    assert_eq!(
        csv_download.headers[CONTENT_DISPOSITION],
        "attachment; filename=\"invoices.csv\""
    );
    assert!(String::from_utf8_lossy(&csv_download.bytes).contains("000001"));

    let pdf = app
        .send(
            Method::POST,
            &request,
            Some(&reader_token),
            None,
            Some(json!({
                "invoice_ids": [ids[0]],
                "kind": "invoice_pdf",
                "file_name": "invoice.pdf"
            })),
        )
        .await;
    assert_eq!(pdf.status, StatusCode::ACCEPTED);
    let pdf_id = pdf.json()["id"].as_i64().unwrap();
    process_until_done(&app, &format!("{exports}/{pdf_id}"), &reader_token).await;
    let pdf_download = app
        .send(
            Method::GET,
            &format!("{exports}/{pdf_id}/download"),
            Some(&reader_token),
            None,
            None,
        )
        .await;
    assert_eq!(pdf_download.status, StatusCode::OK);
    assert_eq!(pdf_download.headers[CONTENT_TYPE], "application/pdf");
    assert_eq!(
        pdf_download.headers[CONTENT_DISPOSITION],
        "attachment; filename=\"invoice.pdf\""
    );
    assert!(pdf_download.bytes.starts_with(b"%PDF-1.4"));

    app.send(
        Method::PUT,
        &format!("/accounts/{owner_id}/settings"),
        Some(&owner_token),
        None,
        Some(json!({
            "currency_code": "USD", "currency_symbol": "$", "theme": "light", "locale": "en"
        })),
    )
    .await;
    let english = app
        .send(
            Method::POST,
            &request,
            Some(&reader_token),
            None,
            Some(json!({ "invoice_ids": [ids[0]], "local_timestamp": "2026-11-21T09:00:00" })),
        )
        .await
        .json();
    let english_id = english["id"].as_i64().unwrap();
    assert_ne!(english_id, id, "a finished export is not reused");
    process_until_done(&app, &format!("{exports}/{english_id}"), &reader_token).await;
    let english_zip = app
        .send(
            Method::GET,
            &format!("{exports}/{english_id}/download"),
            Some(&reader_token),
            None,
            None,
        )
        .await;
    let folder = "000001_11-20-2026_Empresa-anonima";
    assert_eq!(
        zip_names(&english_zip.bytes),
        [
            "facturador-20261121T090000.xlsx".to_string(),
            format!("{folder}/"),
            format!("{folder}/{folder}_collection-note.pdf"),
            format!("{folder}/{folder}_attachment-1_Comprobante-pago.png"),
        ]
    );

    let english_file = app.exports_dir.join(format!("{english_id}.1.zip"));
    assert!(english_file.exists());
    sqlx::query(
        "UPDATE invoice_exports SET finished_at = now() - interval '48 hours 1 minute' \
         WHERE id = $1",
    )
    .bind(english_id)
    .execute(&app.pool)
    .await
    .unwrap();
    assert!(app.services.export_worker.expire_due().await.unwrap() >= 1);
    let expired = app
        .send(
            Method::GET,
            &format!("{exports}/{english_id}"),
            Some(&reader_token),
            None,
            None,
        )
        .await
        .json();
    assert_eq!(expired["status"], "expired");
    assert!(expired["expires_at"].is_string());
    assert!(
        !english_file.exists(),
        "the expired archive is deleted from disk"
    );
    let gone = app
        .send(
            Method::GET,
            &format!("{exports}/{english_id}/download"),
            Some(&reader_token),
            Some("es"),
            None,
        )
        .await;
    assert_eq!(gone.status, StatusCode::GONE);
    assert_eq!(gone.code(), "export.expired");
    let still_available = app
        .send(
            Method::GET,
            &format!("{exports}/{id}"),
            Some(&reader_token),
            None,
            None,
        )
        .await
        .json();
    assert_eq!(still_available["status"], "finished", "recent exports stay");
    assert!(still_available["expires_at"].is_string());

    let file = app.exports_dir.join(format!("{id}.1.zip"));
    assert!(file.exists());
    let deleted = app
        .send(
            Method::DELETE,
            &format!("{exports}/{id}"),
            Some(&reader_token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert!(!file.exists(), "the archive is removed from disk");
    let gone = app
        .send(
            Method::GET,
            &format!("{exports}/{id}/download"),
            Some(&reader_token),
            None,
            None,
        )
        .await;
    assert_eq!(gone.code(), "export.not_found");

    for (body, code) in [
        (json!({ "invoice_ids": [] }), "invoice.export_empty"),
        (
            json!({ "invoice_ids": (1..=501).collect::<Vec<i64>>() }),
            "invoice.export_too_many",
        ),
        (
            json!({ "invoice_ids": [ids[0], 999999999] }),
            "invoice.not_found",
        ),
        (
            json!({ "invoice_ids": [ids[0]], "local_timestamp": "mañana" }),
            "export.timestamp_invalid",
        ),
    ] {
        let rejected = app
            .send(Method::POST, &request, Some(&owner_token), None, Some(body))
            .await;
        assert_eq!(rejected.code(), code);
    }
    app.cleanup().await;
}

#[tokio::test]
async fn concurrent_requests_and_workers_never_duplicate_work() {
    let Some(app) = app().await else { return };
    let _queue = support::EXPORT_QUEUE.lock().await;
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let invoices = format!("/accounts/{owner_id}/invoices");
    let mut ids = Vec::new();
    for n in 1..=6 {
        let created = app
            .send(
                Method::POST,
                &invoices,
                Some(&owner_token),
                None,
                Some(invoice_body(&format!("{n:06}"), "2026-11-20", client_id)),
            )
            .await;
        ids.push(created.json()["id"].as_i64().unwrap());
    }
    let request = format!("{invoices}/export");

    let same = futures_util::future::join_all((0..8).map(|_| {
        app.send(
            Method::POST,
            &request,
            Some(&owner_token),
            None,
            Some(json!({ "invoice_ids": [ids[0], ids[1]] })),
        )
    }))
    .await;
    let same_ids: std::collections::HashSet<i64> = same
        .iter()
        .map(|reply| {
            assert_eq!(reply.status, StatusCode::ACCEPTED);
            reply.json()["id"].as_i64().unwrap()
        })
        .collect();
    assert_eq!(
        same_ids.len(),
        1,
        "identical concurrent requests share one job"
    );

    let mut mine = vec![*same_ids.iter().next().unwrap()];
    for id in &ids[2..] {
        let reply = app
            .send(
                Method::POST,
                &request,
                Some(&owner_token),
                None,
                Some(json!({ "invoice_ids": [id] })),
            )
            .await;
        mine.push(reply.json()["id"].as_i64().unwrap());
    }
    let workers = (0..4).map(|_| {
        let worker = app.services.export_worker.clone();
        tokio::spawn(async move { while worker.run_once().await.unwrap() {} })
    });
    for handle in futures_util::future::join_all(workers).await {
        handle.unwrap();
    }
    let rows = sqlx::query("SELECT id, state, attempts FROM invoice_exports WHERE id = ANY($1)")
        .bind(&mine)
        .fetch_all(&app.pool)
        .await
        .unwrap();
    assert_eq!(rows.len(), mine.len());
    for row in rows {
        let state: String = row.get("state");
        let attempts: i32 = row.get("attempts");
        assert_eq!(state, "finished");
        assert_eq!(attempts, 1, "each job claimed exactly once");
    }
    let files = std::fs::read_dir(&app.exports_dir)
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".part"))
        .count();
    assert_eq!(files, 0, "no partial files left behind");
    app.cleanup().await;
}

async fn get(app: &TestApp, token: &str, path: &str) -> support::Reply {
    app.send(Method::GET, path, Some(token), None, None).await
}

#[tokio::test]
async fn invoice_direction_scopes_lists_numbers_rates_and_exports() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let invoices = format!("/accounts/{owner_id}/invoices");
    let post = |body: Value| app.send(Method::POST, &invoices, Some(&token), None, Some(body));

    let issued = post(invoice_body("000001", "2026-11-20", client_id)).await;
    assert_eq!(issued.status, StatusCode::CREATED, "{:?}", issued.json());
    assert_eq!(issued.json()["direction"], "issued", "default direction");
    let issued_id = issued.json()["id"].as_i64().unwrap();

    let mut received_body = invoice_body("A-1", "2026-11-21", client_id);
    received_body["direction"] = json!("received");
    received_body["exchange_rate"] = json!(0.05);
    received_body["supplier_reference"] = json!("A-1");
    let received = post(received_body.clone()).await;
    assert_eq!(
        received.status,
        StatusCode::CREATED,
        "{:?}",
        received.json()
    );
    assert_eq!(received.json()["direction"], "received");
    let received_id = received.json()["id"].as_i64().unwrap();

    let duplicate = post(received_body.clone()).await;
    assert_eq!(duplicate.code(), "invoice.supplier_reference_duplicated");
    let mut same_as_issued = invoice_body("000001", "2026-11-22", client_id);
    same_as_issued["direction"] = json!("received");
    same_as_issued["exchange_rate"] = json!(0.05);
    same_as_issued["supplier_reference"] = json!("000001");
    assert_eq!(post(same_as_issued).await.status, StatusCode::CREATED);
    let mut no_number = invoice_body(" ", "2026-11-22", client_id);
    no_number["direction"] = json!("received");
    assert_eq!(
        post(no_number).await.code(),
        "invoice.supplier_reference_required"
    );
    let mut unknown = invoice_body("X-1", "2026-11-22", client_id);
    unknown["direction"] = json!("sideways");
    let rejected = post(unknown).await;
    assert_eq!(rejected.status, StatusCode::BAD_REQUEST);
    assert_eq!(rejected.code(), "request.malformed_json");

    let numbers = |reply: &support::Reply| -> Vec<String> {
        reply
            .json()
            .as_array()
            .unwrap()
            .iter()
            .map(|invoice| invoice["invoice_number"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(numbers(&get(&app, &token, &invoices).await), ["000001"]);
    assert_eq!(
        numbers(&get(&app, &token, &format!("{invoices}?direction=issued")).await),
        ["000001"]
    );
    assert_eq!(
        numbers(&get(&app, &token, &format!("{invoices}?direction=received")).await),
        ["000002", "000001"]
    );

    assert_eq!(
        get(
            &app,
            &token,
            &format!("{invoices}/last-rate?currency_code=USD&rate_currency_code=VES")
        )
        .await
        .json()["exchange_rate"],
        0.025
    );
    assert_eq!(
        get(
            &app,
            &token,
            &format!(
                "{invoices}/last-rate?currency_code=USD&rate_currency_code=VES&direction=received"
            )
        )
        .await
        .json()["exchange_rate"],
        0.05
    );
    let next = app
        .send(
            Method::GET,
            &format!("{invoices}/next-number"),
            Some(&token),
            None,
            None,
        )
        .await;
    assert_eq!(next.json()["invoice_number"], "000002");

    let mut changed = invoice_body("A-1", "2026-11-21", client_id);
    changed["notes"] = json!("changed");
    changed["supplier_reference"] = json!("A-1");
    let updated = app
        .send(
            Method::PUT,
            &format!("{invoices}/{received_id}"),
            Some(&token),
            None,
            Some(changed),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    assert_eq!(
        updated.json()["direction"],
        "received",
        "direction is immutable"
    );

    let export = format!("{invoices}/export");
    let wrong = app
        .send(
            Method::POST,
            &export,
            Some(&token),
            None,
            Some(json!({ "invoice_ids": [issued_id, received_id] })),
        )
        .await;
    assert_eq!(wrong.status, StatusCode::NOT_FOUND);
    assert_eq!(wrong.code(), "invoice.not_found");
    let queued = app
        .send(
            Method::POST,
            &export,
            Some(&token),
            None,
            Some(json!({ "invoice_ids": [received_id], "direction": "received" })),
        )
        .await;
    assert_eq!(queued.status, StatusCode::ACCEPTED, "{:?}", queued.json());
    assert_eq!(queued.json()["direction"], "received");
    let default_export = app
        .send(
            Method::POST,
            &export,
            Some(&token),
            None,
            Some(json!({ "invoice_ids": [issued_id] })),
        )
        .await;
    assert_eq!(default_export.status, StatusCode::ACCEPTED);
    assert_eq!(default_export.json()["direction"], "issued");
    app.cleanup().await;
}

const REFRESH_COOKIE_NAME: &str = "facturador_refresh";

fn set_cookie(reply: &Reply) -> String {
    reply
        .headers
        .get("set-cookie")
        .expect("set-cookie header")
        .to_str()
        .unwrap()
        .to_string()
}

fn cookie_value(cookie: &str) -> String {
    cookie
        .strip_prefix(&format!("{REFRESH_COOKIE_NAME}="))
        .and_then(|rest| rest.split(';').next())
        .unwrap()
        .to_string()
}

async fn session_for(app: &TestApp) -> (String, Value, String) {
    let (admin, _) = app.admin().await;
    let reply = app.login_reply(&admin.username, PASSWORD).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let cookie = set_cookie(&reply);
    (admin.username, reply.json(), cookie)
}

#[tokio::test]
async fn login_returns_a_refresh_token_and_a_hardened_cookie() {
    let Some(app) = app().await else { return };
    let (_, body, cookie) = session_for(&app).await;
    let refresh = body["refresh_token"].as_str().unwrap();
    assert_eq!(refresh.len(), 43);
    assert!(
        body["token"].is_string() && body["expires_at"].is_string() && body["user"].is_object()
    );
    assert_eq!(cookie_value(&cookie), refresh);
    for attribute in ["HttpOnly", "Secure", "SameSite=Strict", "Path=/api/v1/auth"] {
        assert!(cookie.contains(attribute), "{cookie}");
    }
    let max_age: i64 = cookie.split("Max-Age=").nth(1).unwrap().parse().unwrap();
    let thirty_days = 30 * 24 * 3600;
    assert!(
        (thirty_days - 60..=thirty_days).contains(&max_age),
        "{max_age}"
    );
    let expires =
        chrono::DateTime::parse_from_rfc3339(body["expires_at"].as_str().unwrap()).unwrap();
    let ttl = (expires.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_seconds();
    assert!((3500..=3600).contains(&ttl), "{ttl}");
    let stored: (i64, Option<String>) = sqlx::query_as(
        "SELECT count(*), max(client_label) FROM auth_sessions WHERE refresh_token_hash = $1",
    )
    .bind(refresh)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(stored.0, 0, "the refresh token is stored hashed only");
    app.cleanup().await;
}

#[tokio::test]
async fn refresh_rotates_tokens_and_reusing_an_old_one_revokes_the_session() {
    let Some(app) = app().await else { return };
    let (_, first, _) = session_for(&app).await;
    let jwt = first["token"].as_str().unwrap();
    let refresh = first["refresh_token"].as_str().unwrap();
    let rotated = app
        .send(
            Method::POST,
            "/auth/refresh",
            Some(jwt),
            None,
            Some(json!({ "refresh_token": refresh })),
        )
        .await;
    assert_eq!(rotated.status, StatusCode::OK, "{:?}", rotated.json());
    let second = rotated.json();
    assert_ne!(second["refresh_token"], first["refresh_token"]);
    assert_eq!(
        cookie_value(&set_cookie(&rotated)),
        second["refresh_token"].as_str().unwrap()
    );
    assert_eq!(second["user"]["id"], first["user"]["id"]);
    let new_jwt = second["token"].as_str().unwrap();
    let me = app
        .send(Method::GET, "/me", Some(new_jwt), None, None)
        .await;
    assert_eq!(me.status, StatusCode::OK);

    let replay = app
        .send(
            Method::POST,
            "/auth/refresh",
            Some(new_jwt),
            None,
            Some(json!({ "refresh_token": refresh })),
        )
        .await;
    assert_eq!(replay.status, StatusCode::UNAUTHORIZED);
    assert_eq!(replay.code(), "auth.refresh_invalid");
    for token in [jwt, new_jwt] {
        let reply = app.send(Method::GET, "/me", Some(token), None, None).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
        assert_eq!(reply.code(), "auth.token_invalid");
    }
    app.cleanup().await;
}

#[tokio::test]
async fn refresh_accepts_the_cookie_and_rejects_a_missing_or_foreign_token() {
    let Some(app) = app().await else { return };
    let (_, first, cookie) = session_for(&app).await;
    let jwt = first["token"].as_str().unwrap();
    let missing = app
        .send_with_headers(Method::POST, "/auth/refresh", Some(jwt), &[], None)
        .await;
    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);
    assert_eq!(missing.code(), "auth.refresh_invalid");
    let malformed = app
        .send_with_headers(Method::POST, "/auth/refresh", Some(jwt), &[], Some("{"))
        .await;
    assert_eq!(malformed.code(), "request.malformed_json");
    let no_bearer = app
        .send_with_headers(
            Method::POST,
            "/auth/refresh",
            None,
            &[("cookie", &format!("{REFRESH_COOKIE_NAME}=x"))],
            None,
        )
        .await;
    assert_eq!(no_bearer.code(), "auth.token_missing");
    let pair = format!("{REFRESH_COOKIE_NAME}={}", cookie_value(&cookie));
    let ok = app
        .send_with_headers(
            Method::POST,
            "/auth/refresh",
            Some(jwt),
            &[("cookie", &pair)],
            Some("{}"),
        )
        .await;
    assert_eq!(ok.status, StatusCode::OK, "{:?}", ok.json());
    assert_ne!(ok.json()["refresh_token"], first["refresh_token"]);
    app.cleanup().await;
}

#[tokio::test]
async fn refresh_requires_a_non_expired_jwt() {
    let Some(app) = app().await else { return };
    let (_, first, _) = session_for(&app).await;
    let user_id = first["user"]["id"].as_i64().unwrap();
    let sid: i64 = sqlx::query_scalar("SELECT max(id) FROM auth_sessions WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let now = chrono::Utc::now().timestamp();
    let expired = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &json!({ "sub": user_id.to_string(), "sid": sid, "iat": now - 7200, "exp": now - 3600 }),
        &jsonwebtoken::EncodingKey::from_secret(JWT_SECRET.as_bytes()).unwrap(),
    )
    .unwrap();
    let refresh = first["refresh_token"].as_str().unwrap();
    let reply = app
        .send(
            Method::POST,
            "/auth/refresh",
            Some(&expired),
            None,
            Some(json!({ "refresh_token": refresh })),
        )
        .await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert_eq!(reply.code(), "auth.token_expired");
    let on_api = app
        .send(Method::GET, "/me", Some(&expired), None, None)
        .await;
    assert_eq!(on_api.code(), "auth.token_expired");
    let forged = app
        .send(
            Method::POST,
            "/auth/refresh",
            Some("garbage"),
            None,
            Some(json!({ "refresh_token": refresh })),
        )
        .await;
    assert_eq!(forged.code(), "auth.token_invalid");
    sqlx::query("UPDATE auth_sessions SET expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(sid)
        .execute(&app.pool)
        .await
        .unwrap();
    let jwt = first["token"].as_str().unwrap();
    let past_session = app.send(Method::GET, "/me", Some(jwt), None, None).await;
    assert_eq!(past_session.code(), "auth.token_invalid");
    let refresh_past = app
        .send(
            Method::POST,
            "/auth/refresh",
            Some(jwt),
            None,
            Some(json!({ "refresh_token": refresh })),
        )
        .await;
    assert_eq!(refresh_past.code(), "auth.token_invalid");
    app.cleanup().await;
}

#[tokio::test]
async fn logout_revokes_the_session_clears_the_cookie_and_allows_expired_tokens() {
    let Some(app) = app().await else { return };
    let (username, first, _) = session_for(&app).await;
    let jwt = first["token"].as_str().unwrap();
    let refresh = first["refresh_token"].as_str().unwrap();
    let unauthenticated = app
        .send(Method::POST, "/auth/logout", None, None, None)
        .await;
    assert_eq!(unauthenticated.code(), "auth.token_missing");
    let out = app
        .send(Method::POST, "/auth/logout", Some(jwt), None, None)
        .await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    assert!(out.bytes.is_empty());
    let cookie = set_cookie(&out);
    assert!(
        cookie.starts_with(&format!("{REFRESH_COOKIE_NAME}=;")),
        "{cookie}"
    );
    assert!(cookie.contains("Max-Age=0") && cookie.contains("Path=/api/v1/auth"));
    let me = app.send(Method::GET, "/me", Some(jwt), None, None).await;
    assert_eq!(me.status, StatusCode::UNAUTHORIZED);
    assert_eq!(me.code(), "auth.token_invalid");
    let refreshed = app
        .send(
            Method::POST,
            "/auth/refresh",
            Some(jwt),
            None,
            Some(json!({ "refresh_token": refresh })),
        )
        .await;
    assert_eq!(refreshed.status, StatusCode::UNAUTHORIZED);
    let again = app
        .send(Method::POST, "/auth/logout", Some(jwt), None, None)
        .await;
    assert_eq!(again.status, StatusCode::NO_CONTENT);
    let forged = app
        .send(Method::POST, "/auth/logout", Some("garbage"), None, None)
        .await;
    assert_eq!(forged.code(), "auth.token_invalid");

    let second = app.login_reply(&username, PASSWORD).await.json();
    let user_id = second["user"]["id"].as_i64().unwrap();
    let sid: i64 = sqlx::query_scalar("SELECT max(id) FROM auth_sessions WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let now = chrono::Utc::now().timestamp();
    let expired = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &json!({ "sub": user_id.to_string(), "sid": sid, "iat": now - 7200, "exp": now - 3600 }),
        &jsonwebtoken::EncodingKey::from_secret(JWT_SECRET.as_bytes()).unwrap(),
    )
    .unwrap();
    let out = app
        .send(Method::POST, "/auth/logout", Some(&expired), None, None)
        .await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    let revoked: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT revoked_at FROM auth_sessions WHERE id = $1")
            .bind(sid)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert!(revoked.is_some());
    app.cleanup().await;
}

#[tokio::test]
async fn repeated_login_failures_answer_429_with_retry_after_and_reset_on_success() {
    let Some(app) = app().await else { return };
    let (admin, _) = app.admin().await;
    for _ in 0..4 {
        let reply = app.login_reply(&admin.username, "wrong-password").await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(
        app.login_reply(&admin.username, PASSWORD).await.status,
        StatusCode::OK
    );
    for _ in 0..5 {
        let reply = app.login_reply(&admin.username, "wrong-password").await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    }
    let blocked = app.login_reply(&admin.username, PASSWORD).await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.code(), "auth.rate_limited");
    let retry: u64 = blocked
        .headers
        .get("retry-after")
        .unwrap()
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=900).contains(&retry), "{retry}");
    assert!(blocked.message().contains(&retry.to_string()));
    let other_user = app.login_reply(&app.username("someone-else"), "x").await;
    assert_eq!(other_user.status, StatusCode::UNAUTHORIZED);
    app.cleanup().await;
}

async fn failed_login_from(app: &TestApp, username: &str, forwarded: &str) -> StatusCode {
    app.send_with_headers(
        Method::POST,
        "/auth/login",
        None,
        &[("x-forwarded-for", forwarded)],
        Some(&json!({ "username": username, "password": "wrong-password" }).to_string()),
    )
    .await
    .status
}

#[tokio::test]
async fn failures_from_many_addresses_hit_the_per_username_limit() {
    let Some(app) = support::app_with_proxy_trust(true).await else {
        return;
    };
    let (user, _) = app.admin().await;
    for index in 0..20 {
        let forwarded = format!("10.1.0.{index}");
        assert_eq!(
            failed_login_from(&app, &user.username, &forwarded).await,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        failed_login_from(&app, &user.username, "10.1.0.200").await,
        StatusCode::TOO_MANY_REQUESTS
    );
    app.cleanup().await;
}

#[tokio::test]
async fn the_forwarded_address_only_counts_when_proxy_headers_are_trusted() {
    let Some(ignored) = app().await else { return };
    let (user, _) = ignored.admin().await;
    for index in 0..5 {
        let spoofed = format!("9.9.9.{index}");
        assert_eq!(
            failed_login_from(&ignored, &user.username, &spoofed).await,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        failed_login_from(&ignored, &user.username, "9.9.9.200").await,
        StatusCode::TOO_MANY_REQUESTS
    );
    ignored.cleanup().await;

    let Some(trusted) = support::app_with_proxy_trust(true).await else {
        return;
    };
    let (user, _) = trusted.admin().await;
    for _ in 0..5 {
        assert_eq!(
            failed_login_from(&trusted, &user.username, "spoof, 8.8.8.8").await,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        failed_login_from(&trusted, &user.username, "other, 8.8.8.8").await,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        failed_login_from(&trusted, &user.username, "8.8.4.4").await,
        StatusCode::UNAUTHORIZED
    );
    trusted.cleanup().await;
}

#[tokio::test]
async fn an_issued_invoice_keeps_its_tax_and_withholding_after_the_catalog_rows_are_deleted() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner_id, owner_token, client_id) = owner_with_client(&app, &admin_token, "owner").await;
    let tax_id = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/taxes"),
            Some(&owner_token),
            None,
            Some(json!({ "name": "IVA", "rate": 16.0, "active": true })),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let withholding_id = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/withholdings"),
            Some(&owner_token),
            None,
            Some(json!({ "name": "Ret. IVA", "rate": 75.0, "base": "taxes", "active": true })),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();

    let mut body = invoice_body("1", "2026-01-01", client_id);
    body["taxes"] = json!([{ "tax_id": tax_id, "name": "IVA", "rate": 16.0 }]);
    body["withholdings"] = json!([
        { "withholding_id": withholding_id, "name": "Ret. IVA", "rate": 75.0, "base": "taxes" }
    ]);
    let created = app
        .send(
            Method::POST,
            &format!("/accounts/{owner_id}/invoices"),
            Some(&owner_token),
            None,
            Some(body),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    let invoice_path = format!("/accounts/{owner_id}/invoices/{}", created.json()["id"]);

    for path in [
        format!("/accounts/{owner_id}/taxes/{tax_id}"),
        format!("/accounts/{owner_id}/withholdings/{withholding_id}"),
    ] {
        let deleted = app
            .send(Method::DELETE, &path, Some(&owner_token), None, None)
            .await;
        assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{path}");
    }

    let fetched = app
        .send(Method::GET, &invoice_path, Some(&owner_token), None, None)
        .await;
    assert_eq!(fetched.status, StatusCode::OK);
    let invoice = fetched.json();
    assert_eq!(invoice["taxes"].as_array().unwrap().len(), 1);
    assert_eq!(invoice["taxes"][0]["name"], "IVA");
    assert_eq!(invoice["taxes"][0]["rate"], 16.0);
    assert_eq!(invoice["taxes"][0]["tax_id"], Value::Null);
    assert_eq!(invoice["withholdings"].as_array().unwrap().len(), 1);
    assert_eq!(invoice["withholdings"][0]["name"], "Ret. IVA");
    assert_eq!(invoice["withholdings"][0]["rate"], 75.0);
    assert_eq!(invoice["withholdings"][0]["base"], "taxes");
    assert_eq!(invoice["withholdings"][0]["withholding_id"], Value::Null);
    assert_eq!(invoice["withholdings"][0]["amount"], 12.0);
    assert_eq!(invoice["total"], 116.0);
    assert_eq!(invoice["withholdings_total"], 12.0);
    assert_eq!(invoice["amount_due"], 104.0);
}
