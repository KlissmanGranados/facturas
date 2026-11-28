//! Email templates over HTTP and Postgres: the CRUD and default rules, the
//! variables and preview endpoints, the in-use guard and the send selection.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::recurring::{
    GENERATOR, Setup, base as recurring_base, create as create_template, drain, generated_body,
    invoice_view, invoices_of, make_due, reader, set_billing, setup,
};
use super::support::{TestApp, app};
use crate::{client_body, owner_with_client};

const BILLING: &str = "billing@acme.test";
const SUBJECT: &str = "{{client_name}} Factura {{invoice_number}} : {{invoice_date}}";
const BODY: &str = "Hola, aquí le estoy dejando la factura de {{invoice_month}}";

fn list_path(id: i64) -> String {
    format!("/accounts/{id}/mail-templates")
}

fn item_path(id: i64, template: i64, tail: &str) -> String {
    format!("/accounts/{id}/mail-templates/{template}{tail}")
}

fn template_body(name: &str, subject: &str) -> Value {
    json!({ "name": name, "subject": subject, "body": BODY })
}

async fn add(app: &TestApp, s: &Setup, name: &str, subject: &str) -> i64 {
    let reply = app
        .send(
            Method::POST,
            &list_path(s.id),
            Some(&s.token),
            None,
            Some(template_body(name, subject)),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()["id"].as_i64().unwrap()
}

async fn templates(app: &TestApp, s: &Setup) -> Vec<Value> {
    let reply = app
        .send(Method::GET, &list_path(s.id), Some(&s.token), None, None)
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()["templates"].as_array().unwrap().clone()
}

fn names(list: &[Value]) -> Vec<String> {
    list.iter()
        .map(|item| item["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn the_first_template_is_the_default_and_the_list_puts_it_first_then_by_name() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    assert!(templates(&app, &s).await.is_empty());
    let zeta = add(&app, &s, "Zeta", SUBJECT).await;
    add(&app, &s, "Beta", SUBJECT).await;
    add(&app, &s, "Alfa", SUBJECT).await;
    let list = templates(&app, &s).await;
    assert_eq!(names(&list), ["Zeta", "Alfa", "Beta"]);
    assert_eq!(list[0]["id"], zeta);
    let flags: Vec<bool> = list
        .iter()
        .map(|item| item["is_default"].as_bool().unwrap())
        .collect();
    assert_eq!(flags, [true, false, false]);
    assert_eq!(list[0]["subject"], SUBJECT);
    assert_eq!(list[0]["body"], BODY);
}

#[tokio::test]
async fn update_default_and_delete_rules() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let first = add(&app, &s, "Uno", "a").await;
    let second = add(&app, &s, "Dos", "b").await;
    let third = add(&app, &s, "Tres", "c").await;

    let updated = app
        .send(
            Method::PUT,
            &item_path(s.id, second, ""),
            Some(&s.token),
            None,
            Some(template_body(" Dos bis ", "nuevo {{invoice_year}}")),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    assert_eq!(updated.json()["name"], "Dos bis");
    assert_eq!(updated.json()["is_default"], false);

    let promoted = app
        .send(
            Method::PUT,
            &item_path(s.id, third, "/default"),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(promoted.status, StatusCode::OK);
    assert_eq!(promoted.json()["is_default"], true);
    let list = templates(&app, &s).await;
    assert_eq!(list.iter().filter(|t| t["is_default"] == true).count(), 1);
    assert_eq!(list[0]["id"], third);

    // Deleting the default promotes the oldest remaining one.
    let deleted = app
        .send(
            Method::DELETE,
            &item_path(s.id, third, ""),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let list = templates(&app, &s).await;
    assert_eq!(list[0]["id"], first);
    assert_eq!(list[0]["is_default"], true);
    assert_eq!(list.len(), 2);

    for method in [Method::PUT, Method::DELETE] {
        let missing = app
            .send(
                method.clone(),
                &item_path(s.id, third, ""),
                Some(&s.token),
                None,
                Some(template_body("x", "y")),
            )
            .await;
        assert_eq!(missing.status, StatusCode::NOT_FOUND, "{method}");
        assert_eq!(missing.code(), "mail_template.not_found");
    }
    let missing = app
        .send(
            Method::PUT,
            &item_path(s.id, third, "/default"),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn concurrent_set_default_leaves_exactly_one_default() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let mut ids = Vec::new();
    for name in ["A", "B", "C", "D", "E"] {
        ids.push(add(&app, &s, name, "s").await);
    }
    let calls = ids.iter().map(|id| {
        app.send(
            Method::PUT,
            item_path(s.id, *id, "/default").leak(),
            Some(&s.token),
            None,
            None,
        )
    });
    for reply in futures_util::future::join_all(calls).await {
        assert_eq!(reply.status, StatusCode::OK);
    }
    let defaults = templates(&app, &s)
        .await
        .iter()
        .filter(|t| t["is_default"] == true)
        .count();
    assert_eq!(defaults, 1);
}

#[tokio::test]
async fn validation_names_the_unknown_variable_in_both_languages() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    for (language, expected) in [
        ("es", "La variable «client_nme» no existe"),
        ("en", "The variable \"client_nme\" does not exist"),
    ] {
        let reply = app
            .send(
                Method::POST,
                &list_path(s.id),
                Some(&s.token),
                Some(language),
                Some(template_body("n", "Hola {{ client_nme }}")),
            )
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(reply.code(), "mail_template.unknown_variable");
        assert_eq!(reply.message(), expected);
    }
    // The unknown variable may be in the body too.
    let in_body = app
        .send(
            Method::POST,
            &list_path(s.id),
            Some(&s.token),
            None,
            Some(json!({ "name": "n", "subject": "ok", "body": "{{nope}}" })),
        )
        .await;
    assert_eq!(in_body.code(), "mail_template.unknown_variable");
    let blank = app
        .send(
            Method::POST,
            &list_path(s.id),
            Some(&s.token),
            None,
            Some(template_body("  ", "s")),
        )
        .await;
    assert_eq!(blank.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(blank.code(), "mail_template.name_required");
    let no_subject = app
        .send(
            Method::POST,
            &list_path(s.id),
            Some(&s.token),
            None,
            Some(template_body("n", " ")),
        )
        .await;
    assert_eq!(no_subject.code(), "mail_template.subject_required");
    assert!(templates(&app, &s).await.is_empty());
}

#[tokio::test]
async fn variables_are_listed_localized() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let path = format!("{}/variables", list_path(s.id));
    let es = app
        .send(Method::GET, &path, Some(&s.token), Some("es"), None)
        .await;
    assert_eq!(es.status, StatusCode::OK, "{:?}", es.json());
    let en = app
        .send(Method::GET, &path, Some(&s.token), Some("en"), None)
        .await;
    let (es, en) = (es.json(), en.json());
    let es = es["variables"].as_array().unwrap();
    let en = en["variables"].as_array().unwrap();
    let listed: Vec<&str> = es.iter().map(|v| v["name"].as_str().unwrap()).collect();
    assert_eq!(
        listed,
        [
            "client_name",
            "client_document",
            "invoice_number",
            "invoice_date",
            "invoice_month",
            "invoice_year",
            "invoice_total",
            "invoice_currency",
            "issuer_name",
            "sender_name"
        ]
    );
    let month = |list: &[Value]| {
        list.iter()
            .find(|v| v["name"] == "invoice_month")
            .unwrap()
            .clone()
    };
    assert_eq!(month(es)["example"], "noviembre 2026");
    assert_eq!(month(en)["example"], "November 2026");
    assert_ne!(month(es)["description"], month(en)["description"]);
    assert!(
        es.iter()
            .all(|v| !v["description"].as_str().unwrap().is_empty())
    );
}

#[tokio::test]
async fn a_reader_can_list_and_preview_but_not_write() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let template = add(&app, &s, "Uno", SUBJECT).await;
    let token = reader(&app, &s).await;
    let list = app
        .send(Method::GET, &list_path(s.id), Some(&token), None, None)
        .await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.json()["templates"].as_array().unwrap().len(), 1);
    let variables = app
        .send(
            Method::GET,
            &format!("{}/variables", list_path(s.id)),
            Some(&token),
            None,
            None,
        )
        .await;
    assert_eq!(variables.status, StatusCode::OK);
    let preview = app
        .send(
            Method::POST,
            &format!("{}/preview", list_path(s.id)),
            Some(&token),
            None,
            Some(template_body("x", SUBJECT)),
        )
        .await;
    assert_eq!(preview.status, StatusCode::OK);
    for (method, path, body) in [
        (Method::POST, list_path(s.id), Some(template_body("n", "s"))),
        (
            Method::PUT,
            item_path(s.id, template, ""),
            Some(template_body("n", "s")),
        ),
        (Method::DELETE, item_path(s.id, template, ""), None),
        (Method::PUT, item_path(s.id, template, "/default"), None),
    ] {
        let denied = app
            .send(method.clone(), &path, Some(&token), None, body)
            .await;
        assert_eq!(denied.status, StatusCode::FORBIDDEN, "{method} {path}");
    }
    assert_eq!(templates(&app, &s).await[0]["name"], "Uno");
}

async fn generated_invoice(app: &TestApp, s: &Setup, template: i64) -> Value {
    let reply = app
        .send(
            Method::POST,
            &format!("{}/{template}/generate", recurring_base(s)),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()["invoice"].clone()
}

/// `2026-11-26` as `26/11/2026`.
fn spanish_date(iso: &str) -> String {
    let parts: Vec<&str> = iso.split('-').collect();
    format!("{}/{}/{}", parts[2], parts[1], parts[0])
}

#[tokio::test]
async fn preview_renders_examples_or_a_real_invoice_and_refuses_foreign_ones() {
    let Some(app) = app().await else { return };
    let _guard = GENERATOR.lock().await;
    let s = setup(&app).await;
    app.bcv.answer(Ok(44.0));
    let preview_path = format!("{}/preview", list_path(s.id));
    let examples = app
        .send(
            Method::POST,
            &preview_path,
            Some(&s.token),
            None,
            Some(json!({ "subject": SUBJECT, "body": BODY })),
        )
        .await;
    assert_eq!(examples.status, StatusCode::OK, "{:?}", examples.json());
    assert_eq!(
        examples.json()["subject"],
        "Acme C.A. Factura 000123 : 26/11/2026"
    );
    assert_eq!(
        examples.json()["body"],
        "Hola, aquí le estoy dejando la factura de noviembre 2026"
    );

    let recurring = create_template(&app, &s, generated_body(s.client_id, "QTA")).await;
    let invoice = generated_invoice(&app, &s, recurring["id"].as_i64().unwrap()).await;
    let real = app
        .send(
            Method::POST,
            &preview_path,
            Some(&s.token),
            None,
            Some(json!({
                "subject": "{{ client_name }}|{{invoice_number}}|{{invoice_date}}|{{invoice_total}}",
                "body": "{{invoice_currency}} {{client_document}}",
                "invoice_id": invoice["id"]
            })),
        )
        .await;
    assert_eq!(real.status, StatusCode::OK, "{:?}", real.json());
    let date = spanish_date(invoice["date"].as_str().unwrap());
    let number = invoice["invoice_number"].as_str().unwrap();
    // 2 x 50 + 16% IVA, no withholdings.
    assert_eq!(
        real.json()["subject"],
        format!("Acme|{number}|{date}|$116,00")
    );
    assert_eq!(real.json()["body"], "QTA RIF J-123");

    let unknown = app
        .send(
            Method::POST,
            &preview_path,
            Some(&s.token),
            None,
            Some(json!({ "subject": "{{bogus}}", "body": "" })),
        )
        .await;
    assert_eq!(unknown.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown.code(), "mail_template.unknown_variable");

    // Another account's invoice (or a missing one) is a 404.
    let (other_id, other_token, _) = owner_with_client(&app, &s.admin_token, "stranger").await;
    let foreign = app
        .send(
            Method::POST,
            &list_path(other_id),
            Some(&other_token),
            None,
            Some(template_body("x", "y")),
        )
        .await;
    assert_eq!(foreign.status, StatusCode::CREATED);
    let stolen = app
        .send(
            Method::POST,
            &format!("{}/preview", list_path(other_id)),
            Some(&other_token),
            None,
            Some(json!({ "subject": "s", "body": "", "invoice_id": invoice["id"] })),
        )
        .await;
    assert_eq!(stolen.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_template_in_use_by_a_recurring_template_cannot_be_deleted() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let template = add(&app, &s, "Mensual", SUBJECT).await;
    let spare = add(&app, &s, "Otra", SUBJECT).await;
    let mut payload = generated_body(s.client_id, "QTB");
    payload["mail_template_id"] = json!(template);
    let recurring = create_template(&app, &s, payload).await;
    assert_eq!(recurring["mail_template_id"], template);

    for (language, expected) in [("es", "factura"), ("en", "recurring invoices")] {
        let blocked = app
            .send(
                Method::DELETE,
                &item_path(s.id, template, ""),
                Some(&s.token),
                Some(language),
                None,
            )
            .await;
        assert_eq!(blocked.status, StatusCode::CONFLICT);
        assert_eq!(blocked.code(), "mail_template.in_use");
        assert!(blocked.message().contains("Monthly retainer"), "names");
        assert!(blocked.message().contains(expected));
    }
    assert_eq!(templates(&app, &s).await.len(), 2);
    // An unused one goes.
    let deleted = app
        .send(
            Method::DELETE,
            &item_path(s.id, spare, ""),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);

    // Round trip: update keeps it, null clears it, then it can be deleted.
    let id = recurring["id"].as_i64().unwrap();
    let mut cleared = generated_body(s.client_id, "QTB");
    cleared["mail_template_id"] = Value::Null;
    let updated = app
        .send(
            Method::PUT,
            &format!("{}/{id}", recurring_base(&s)),
            Some(&s.token),
            None,
            Some(cleared),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    assert!(updated.json()["mail_template_id"].is_null());
    let deleted = app
        .send(
            Method::DELETE,
            &item_path(s.id, template, ""),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_recurring_template_cannot_use_another_accounts_mail_template() {
    let Some(app) = app().await else { return };
    let s = setup(&app).await;
    let (other_id, other_token, _) = owner_with_client(&app, &s.admin_token, "stranger").await;
    let foreign = app
        .send(
            Method::POST,
            &list_path(other_id),
            Some(&other_token),
            None,
            Some(template_body("Ajena", "s")),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let mut payload = generated_body(s.client_id, "QTC");
    payload["mail_template_id"] = json!(foreign);
    let reply = app
        .send(
            Method::POST,
            &recurring_base(&s),
            Some(&s.token),
            None,
            Some(payload),
        )
        .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{:?}", reply.json());
    assert_eq!(reply.code(), "mail_template.not_found");
    // Nor can it be reached through the other account's paths.
    let reach = app
        .send(
            Method::PUT,
            &item_path(s.id, foreign, ""),
            Some(&s.token),
            None,
            Some(template_body("x", "y")),
        )
        .await;
    assert_eq!(reach.status, StatusCode::NOT_FOUND);
}

async fn send_email(app: &TestApp, s: &Setup, invoice: &Value, body: Option<Value>) -> Value {
    let reply = app
        .send(
            Method::POST,
            &format!("/accounts/{}/invoices/{}/email", s.id, invoice["id"]),
            Some(&s.token),
            None,
            body,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

#[tokio::test]
async fn manual_sends_pick_explicit_then_recurring_then_default_then_the_generic_text() {
    let Some(app) = app().await else { return };
    let _guard = GENERATOR.lock().await;
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    app.bcv.answer(Ok(44.0));

    let mut hand = generated_body(s.client_id, "QTD");
    let plain_recurring = create_template(&app, &s, hand.clone()).await;
    let plain = generated_invoice(&app, &s, plain_recurring["id"].as_i64().unwrap()).await;
    // No template at all: the generic text, nothing recorded.
    let sent = send_email(&app, &s, &plain, None).await;
    let mail = app.mailer.last();
    assert_eq!(
        mail.subject,
        format!(
            "Nota de cobro {}",
            plain["invoice_number"].as_str().unwrap()
        )
    );
    assert!(mail.body.starts_with("Adjuntamos la nota de cobro"));
    assert!(sent["emailed_template"].is_null());

    let default = add(&app, &s, "Principal", "D {{invoice_number}}").await;
    let linked = add(&app, &s, "Del recurrente", "R {{invoice_number}}").await;
    let explicit = add(&app, &s, "Explícita", SUBJECT).await;
    hand["mail_template_id"] = json!(linked);
    let linked_recurring = create_template(&app, &s, hand).await;
    let lid = linked_recurring["id"].as_i64().unwrap();

    // The account default applies to an invoice without a template.
    let second = generated_invoice(&app, &s, plain_recurring["id"].as_i64().unwrap()).await;
    assert!(second["email_template_id"].is_null());
    let sent = send_email(&app, &s, &second, None).await;
    assert_eq!(
        app.mailer.last().subject,
        format!("D {}", second["invoice_number"].as_str().unwrap())
    );
    assert_eq!(sent["emailed_template"], "Principal");
    let _ = default;

    // The recurring template's wins over the default and is announced.
    let third = generated_invoice(&app, &s, lid).await;
    assert_eq!(third["email_template_id"], linked);
    let sent = send_email(&app, &s, &third, None).await;
    assert_eq!(
        app.mailer.last().subject,
        format!("R {}", third["invoice_number"].as_str().unwrap())
    );
    assert_eq!(sent["emailed_template"], "Del recurrente");

    // The explicit one wins over both; the example renders as requested.
    let fourth = generated_invoice(&app, &s, lid).await;
    let sent = send_email(
        &app,
        &s,
        &fourth,
        Some(json!({ "mail_template_id": explicit })),
    )
    .await;
    let mail = app.mailer.last();
    let date = spanish_date(fourth["date"].as_str().unwrap());
    assert_eq!(
        mail.subject,
        format!(
            "Acme Factura {} : {date}",
            fourth["invoice_number"].as_str().unwrap()
        )
    );
    assert!(
        mail.body
            .starts_with("Hola, aquí le estoy dejando la factura de ")
    );
    assert!(mail.body.ends_with(&date[6..]));
    assert_eq!(sent["emailed_template"], "Explícita");
    // It is in the list view too, and survives the template's deletion as null.
    let listed = invoices_of(&app, &s).await;
    let row = listed.iter().find(|i| i["id"] == fourth["id"]).unwrap();
    assert_eq!(row["emailed_template"], "Explícita");

    // Another account's template is a 404 and nothing is sent.
    let (other_id, other_token, _) = owner_with_client(&app, &s.admin_token, "stranger").await;
    let foreign = app
        .send(
            Method::POST,
            &list_path(other_id),
            Some(&other_token),
            None,
            Some(template_body("Ajena", "s")),
        )
        .await
        .json()["id"]
        .as_i64()
        .unwrap();
    let fifth = generated_invoice(&app, &s, lid).await;
    let count = app.mailer.messages().len();
    let denied = app
        .send(
            Method::POST,
            &format!("/accounts/{}/invoices/{}/email", s.id, fifth["id"]),
            Some(&s.token),
            None,
            Some(json!({ "mail_template_id": foreign })),
        )
        .await;
    assert_eq!(denied.status, StatusCode::NOT_FOUND);
    assert_eq!(denied.code(), "mail_template.not_found");
    assert_eq!(app.mailer.messages().len(), count);
    assert!(invoice_view(&app, &s, fifth["id"].as_i64().unwrap()).await["emailed_at"].is_null());

    // Deleting the explicit template clears the recorded name only.
    let deleted = app
        .send(
            Method::DELETE,
            &item_path(s.id, explicit, ""),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let view = invoice_view(&app, &s, fourth["id"].as_i64().unwrap()).await;
    assert!(view["emailed_template"].is_null());
    assert!(view["emailed_at"].is_string());
}

#[tokio::test]
async fn the_automatic_send_uses_the_recurring_template_else_the_default() {
    let Some(app) = app().await else { return };
    let _guard = GENERATOR.lock().await;
    let s = setup(&app).await;
    set_billing(&app, &s, BILLING).await;
    app.bcv.answer(Ok(44.0));
    add(&app, &s, "Principal", "D {{invoice_number}}").await;
    let chosen = add(&app, &s, "Elegida", "E {{invoice_number}}").await;

    let mut with_template = generated_body(s.client_id, "QTE");
    with_template["auto_send"] = json!(true);
    with_template["mail_template_id"] = json!(chosen);
    let a = create_template(&app, &s, with_template).await;
    let mut without = generated_body(s.client_id, "QTF");
    without["auto_send"] = json!(true);
    let b = create_template(&app, &s, without).await;
    for template in [&a, &b] {
        make_due(&app, template["id"].as_i64().unwrap()).await;
    }
    drain(&app).await;
    let invoices = invoices_of(&app, &s).await;
    let used = |template: &Value| {
        invoices
            .iter()
            .find(|i| i["recurring_invoice_id"] == template["id"])
            .map(|i| i["emailed_template"].clone())
            .unwrap()
    };
    assert_eq!(used(&a), "Elegida");
    assert_eq!(used(&b), "Principal");
    assert!(invoices.iter().all(|i| i["email_mode"] == "automatic"));
    let _ = client_body;
}
