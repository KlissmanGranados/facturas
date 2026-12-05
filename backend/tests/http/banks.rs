use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use facturas_backend::infrastructure::postgres::{MIGRATOR, connect};

use crate::support::{FAKE_PDF_MAGIC, MAX_UPLOAD_BYTES, Reply, TestApp, app};

const BANESCO: &[u8] = include_bytes!("../fixtures/statements/banesco_synthetic.txt");
const BDV: &str = include_str!("../fixtures/statements/bdv_synthetic.txt");

struct Owner {
    id: i64,
    token: String,
    admin_token: String,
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

fn statements_path(owner: &Owner, bank_account_id: i64, query: &str) -> String {
    format!(
        "/accounts/{}/bank-accounts/{bank_account_id}/statements{query}",
        owner.id
    )
}

async fn upload(
    app: &TestApp,
    owner: &Owner,
    bank_account_id: i64,
    query: &str,
    name: &str,
    bytes: &[u8],
) -> Reply {
    app.upload(
        &statements_path(owner, bank_account_id, query),
        &owner.token,
        &[("file", name, bytes)],
    )
    .await
}

fn fake_pdf(text: &str) -> Vec<u8> {
    [FAKE_PDF_MAGIC, text.as_bytes()].concat()
}

async fn movements(app: &TestApp, owner: &Owner, query: &str) -> Vec<Value> {
    let reply = app
        .send(
            Method::GET,
            &format!("/accounts/{}/bank-movements{query}", owner.id),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json().as_array().unwrap().clone()
}

fn references(rows: &[Value]) -> Vec<String> {
    rows.iter()
        .map(|row| row["reference"].as_str().unwrap().to_string())
        .collect()
}

async fn count(app: &TestApp, table: &str, owner_id: i64) -> i64 {
    let sql = match table {
        "bank_movements" => "SELECT count(*) FROM bank_movements WHERE owner_id = $1",
        "statement_imports" => "SELECT count(*) FROM statement_imports WHERE owner_id = $1",
        other => panic!("unexpected table {other}"),
    };
    sqlx::query_scalar(sql)
        .bind(owner_id)
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn bank_accounts_are_validated_scoped_and_protected() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "owner").await;
    let reader = grant_reader(&app, &owner, "reader").await;
    let (_, stranger) = app.user(&owner.admin_token, "stranger").await;
    let path = format!("/accounts/{}/bank-accounts", owner.id);

    for (body, code) in [
        (
            json!({ "bank_code": "13", "alias": "x" }),
            "bank_account.code_invalid",
        ),
        (
            json!({ "bank_code": "0134", "alias": " " }),
            "bank_account.alias_required",
        ),
        (
            json!({ "bank_code": "0134", "alias": "x", "currency_code": "BS1" }),
            "bank_account.currency_invalid",
        ),
    ] {
        let reply = app
            .send(Method::POST, &path, Some(&owner.token), None, Some(body))
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(reply.code(), code);
    }

    let id = bank_account(&app, &owner, "0134", " Main ").await;
    let created = app
        .send(
            Method::GET,
            &format!("{path}/{id}"),
            Some(&owner.token),
            None,
            None,
        )
        .await
        .json();
    assert_eq!(created["alias"], "Main");
    assert_eq!(created["bank_name"], "Banesco");
    assert_eq!(created["currency_code"], "VES");

    let updated = app
        .send(
            Method::PUT,
            &format!("{path}/{id}"),
            Some(&owner.token),
            None,
            Some(json!({ "bank_code": "0102", "alias": "Payroll", "currency_code": "usd" })),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    assert_eq!(updated.json()["bank_name"], "Banco de Venezuela");
    assert_eq!(updated.json()["currency_code"], "USD");

    let listed = app
        .send(Method::GET, &path, Some(&reader), None, None)
        .await;
    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(listed.json().as_array().unwrap().len(), 1);
    let write = app
        .send(
            Method::POST,
            &path,
            Some(&reader),
            None,
            Some(json!({ "bank_code": "0134", "alias": "x" })),
        )
        .await;
    assert_eq!(write.status, StatusCode::FORBIDDEN);
    assert_eq!(write.code(), "access.read_only");
    let denied = app
        .send(Method::GET, &path, Some(&stranger), None, None)
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    assert_eq!(denied.code(), "access.denied");

    // Another owner's account is not found through my own path.
    let other = app.user(&owner.admin_token, "other").await;
    let other_owner = Owner {
        id: other.0,
        token: other.1,
        admin_token: owner.admin_token.clone(),
    };
    let foreign = app
        .send(
            Method::GET,
            &format!("/accounts/{}/bank-accounts/{id}", other_owner.id),
            Some(&other_owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    assert_eq!(foreign.code(), "bank_account.not_found");

    let deleted = app
        .send(
            Method::DELETE,
            &format!("{path}/{id}"),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let gone = app
        .send(
            Method::DELETE,
            &format!("{path}/{id}"),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(gone.code(), "bank_account.not_found");
    app.cleanup().await;
}

#[tokio::test]
async fn a_statement_imports_previews_and_rejects_the_same_file_twice() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "importer").await;
    let account = bank_account(&app, &owner, "0134", "Main").await;

    let preview = upload(&app, &owner, account, "?dry_run=true", "mov.txt", BANESCO).await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json());
    let body = preview.json();
    assert_eq!(body["dry_run"], true);
    assert_eq!(body["format"], "BANESCO_TXT");
    assert_eq!(body["rows_total"], 5);
    assert_eq!(body["rows_new"], 5);
    assert_eq!(body["rows_duplicated"], 0);
    assert_eq!(body["total_credits_cents"], 10_118_100 + 2_000_000);
    assert_eq!(body["opening_balance_cents"], 27_431_808);
    assert_eq!(body["rows"][0]["is_duplicate"], false);
    assert_eq!(body["rows"][0]["amount"], -10200.0);
    assert_eq!(body["rows"][0]["direction"], "debit");
    assert_eq!(count(&app, "statement_imports", owner.id).await, 0);
    assert_eq!(count(&app, "bank_movements", owner.id).await, 0);
    assert_eq!(app.stored_files(), 0);

    let imported = upload(&app, &owner, account, "", "mov.txt", BANESCO).await;
    assert_eq!(
        imported.status,
        StatusCode::CREATED,
        "{:?}",
        imported.json()
    );
    let import = imported.json();
    assert_eq!(import["status"], "COMPLETED");
    assert_eq!(import["format"], "BANESCO_TXT");
    assert_eq!(import["rows_total"], 5);
    assert_eq!(import["rows_inserted"], 5);
    assert_eq!(import["rows_duplicated"], 0);
    assert_eq!(import["period_from"], "2026-09-02");
    assert_eq!(import["period_to"], "2026-09-07");
    assert_eq!(import["closing_balance_cents"], 524_908);
    assert_eq!(app.stored_files(), 1);

    let again = upload(&app, &owner, account, "", "renamed.txt", BANESCO).await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.code(), "statement.already_imported");
    let again_preview = upload(&app, &owner, account, "?dry_run=true", "mov.txt", BANESCO).await;
    assert_eq!(again_preview.code(), "statement.already_imported");
    assert_eq!(app.stored_files(), 1);

    // A later file that overlaps: its first three rows are already stored.
    let text = String::from_utf8(BANESCO.to_vec()).unwrap();
    let mut lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    let header = lines.remove(0);
    let tail = lines.split_off(2);
    let extra = "10/09/2026 100000000005 DEPOSITO +1.000,00 6.249,08";
    let overlapping = format!("{header}\r\n{}\r\n{extra}\r\n", tail.join("\r\n"));
    let preview = upload(
        &app,
        &owner,
        account,
        "?dry_run=true",
        "b.txt",
        overlapping.as_bytes(),
    )
    .await;
    assert_eq!(preview.json()["rows_duplicated"], 3);
    assert_eq!(preview.json()["rows_new"], 1);
    assert_eq!(preview.json()["rows"][0]["is_duplicate"], true);
    assert_eq!(preview.json()["rows"][3]["is_duplicate"], false);
    let second = upload(&app, &owner, account, "", "b.txt", overlapping.as_bytes()).await;
    assert_eq!(second.status, StatusCode::CREATED, "{:?}", second.json());
    assert_eq!(second.json()["rows_total"], 4);
    assert_eq!(second.json()["rows_inserted"], 1);
    assert_eq!(second.json()["rows_duplicated"], 3);
    assert_eq!(count(&app, "bank_movements", owner.id).await, 6);

    let listed = app
        .send(
            Method::GET,
            &statements_path(&owner, account, ""),
            Some(&owner.token),
            None,
            None,
        )
        .await
        .json();
    assert_eq!(listed.as_array().unwrap().len(), 2);
    let id = import["id"].as_i64().unwrap();
    let fetched = app
        .send(
            Method::GET,
            &format!("/accounts/{}/statements/{id}", owner.id),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(fetched.json()["file_name"], "mov.txt");

    // An account with imports cannot be deleted.
    let blocked = app
        .send(
            Method::DELETE,
            &format!("/accounts/{}/bank-accounts/{account}", owner.id),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(blocked.status, StatusCode::CONFLICT);
    assert_eq!(blocked.code(), "bank_account.in_use");
    app.cleanup().await;
}

#[tokio::test]
async fn files_that_do_not_parse_are_recorded_as_failed_without_movements() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "failing").await;
    let account = bank_account(&app, &owner, "0134", "Main").await;
    let text = String::from_utf8(BANESCO.to_vec()).unwrap();

    let garbled = format!("{text}not a movement\r\n");
    let parse = upload(&app, &owner, account, "", "bad.txt", garbled.as_bytes()).await;
    assert_eq!(parse.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(parse.code(), "statement.parse_failed");
    assert!(parse.message().contains('7'), "{}", parse.message());

    let chain = text.replace("365.249,08", "365.249,09");
    let validation = upload(&app, &owner, account, "", "chain.txt", chain.as_bytes()).await;
    assert_eq!(validation.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(validation.code(), "statement.validation_failed");

    let unknown = upload(&app, &owner, account, "", "x.csv", b"a,b\n1,2\n").await;
    assert_eq!(unknown.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown.code(), "statement.unsupported_format");

    // Forcing the wrong format is a parse failure, not a silent import.
    let forced = upload(&app, &owner, account, "?format=BDV_PDF", "mov.txt", BANESCO).await;
    assert_eq!(forced.status, StatusCode::UNPROCESSABLE_ENTITY);
    let bad_format = upload(&app, &owner, account, "?format=OFX", "mov.txt", BANESCO).await;
    assert_eq!(bad_format.code(), "statement.unsupported_format");

    // A dry run never records anything.
    let before = count(&app, "statement_imports", owner.id).await;
    upload(
        &app,
        &owner,
        account,
        "?dry_run=true",
        "bad.txt",
        garbled.as_bytes(),
    )
    .await;
    assert_eq!(count(&app, "statement_imports", owner.id).await, before);

    let imports = app
        .send(
            Method::GET,
            &statements_path(&owner, account, ""),
            Some(&owner.token),
            None,
            None,
        )
        .await
        .json();
    let imports = imports.as_array().unwrap();
    assert_eq!(imports.len(), 4);
    assert!(imports.iter().all(|import| import["status"] == "FAILED"));
    let codes: Vec<&str> = imports
        .iter()
        .map(|import| import["error_code"].as_str().unwrap())
        .collect();
    assert!(codes.contains(&"statement.parse_failed"));
    assert!(codes.contains(&"statement.validation_failed"));
    assert!(codes.contains(&"statement.unsupported_format"));
    let parse_row = imports
        .iter()
        .find(|import| {
            import["error_code"] == "statement.parse_failed" && import["format"] == "BANESCO_TXT"
        })
        .unwrap();
    assert_eq!(parse_row["error_line"], 7);
    assert_eq!(parse_row["rows_total"], 0);
    assert_eq!(count(&app, "bank_movements", owner.id).await, 0);
    assert_eq!(app.stored_files(), 0);

    // A fixed file can be uploaded after its failed attempt.
    let fixed = upload(&app, &owner, account, "", "ok.txt", BANESCO).await;
    assert_eq!(fixed.status, StatusCode::CREATED);
    app.cleanup().await;
}

#[tokio::test]
async fn a_bdv_pdf_is_read_through_the_text_extractor_and_checked_against_its_totals() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "pdf").await;
    let account = bank_account(&app, &owner, "0102", "BDV").await;

    let imported = upload(&app, &owner, account, "", "estado.pdf", &fake_pdf(BDV)).await;
    assert_eq!(
        imported.status,
        StatusCode::CREATED,
        "{:?}",
        imported.json()
    );
    assert_eq!(imported.json()["format"], "BDV_PDF");
    assert_eq!(imported.json()["rows_inserted"], 3);
    assert_eq!(imported.json()["opening_balance_cents"], 100_000);
    assert_eq!(imported.json()["closing_balance_cents"], 169_000);
    let rows = movements(&app, &owner, "").await;
    assert_eq!(rows.len(), 3);
    assert!(rows[0]["bank_tx_code"].as_str().is_some());

    let mismatch = BDV.replace(
        "-310,00            1.000,00            3",
        "-311,00            1.000,00            3",
    );
    let rejected = upload(&app, &owner, account, "", "otro.pdf", &fake_pdf(&mismatch)).await;
    assert_eq!(rejected.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(rejected.code(), "statement.totals_mismatch");

    let unreadable = upload(&app, &owner, account, "", "roto.pdf", b"%PDF-1.4 broken").await;
    assert_eq!(unreadable.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unreadable.code(), "statement.unreadable");
    app.cleanup().await;
}

#[tokio::test]
async fn movements_filter_by_every_documented_criterion() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "filters").await;
    let banesco = bank_account(&app, &owner, "0134", "Banesco").await;
    let bdv = bank_account(&app, &owner, "0102", "BDV").await;
    upload(&app, &owner, banesco, "", "a.txt", BANESCO).await;
    upload(&app, &owner, bdv, "", "b.pdf", &fake_pdf(BDV)).await;
    assert_eq!(movements(&app, &owner, "").await.len(), 8);

    let only_bdv = movements(&app, &owner, &format!("?bank_account_id={bdv}")).await;
    assert_eq!(only_bdv.len(), 3);

    let credits = movements(&app, &owner, "?direction=credit").await;
    assert_eq!(credits.len(), 3);
    assert!(
        credits
            .iter()
            .all(|row| row["amount_cents"].as_i64().unwrap() >= 0)
    );
    assert_eq!(movements(&app, &owner, "?direction=debit").await.len(), 5);

    // Reference: prefix, suffix digits and the shared reference of two rows.
    assert_eq!(movements(&app, &owner, "?q=1000000000").await.len(), 5);
    assert_eq!(
        references(&movements(&app, &owner, "?q=0004").await),
        ["100000000004"]
    );
    assert_eq!(movements(&app, &owner, "?q=100000000002").await.len(), 2);
    // Description is searched case-insensitively; wildcards are literal.
    assert_eq!(movements(&app, &owner, "?q=john%20doe").await.len(), 1);
    assert_eq!(movements(&app, &owner, "?q=%25").await.len(), 0);
    assert_eq!(movements(&app, &owner, "?q=_").await.len(), 0);

    // Amount: decimal without sign matches either direction; with sign, exactly.
    assert_eq!(movements(&app, &owner, "?amount=101181.00").await.len(), 1);
    assert_eq!(movements(&app, &owner, "?amount=101.181,00").await.len(), 1);
    assert_eq!(movements(&app, &owner, "?amount=54").await.len(), 1);
    assert_eq!(movements(&app, &owner, "?amount=%2D54").await.len(), 1);
    assert_eq!(movements(&app, &owner, "?amount=%2B54").await.len(), 0);
    assert_eq!(
        movements(&app, &owner, "?amount_cents=-5400").await.len(),
        1
    );

    let range = movements(&app, &owner, "?from=2026-09-03&to=2026-09-05").await;
    assert_eq!(range.len(), 4);
    assert!(range.iter().all(|row| {
        let date = row["booked_on"].as_str().unwrap();
        ("2026-09-03"..="2026-09-05").contains(&date)
    }));
    let combined = movements(
        &app,
        &owner,
        &format!("?direction=debit&from=2026-09-03&status=UNMATCHED&bank_account_id={banesco}"),
    )
    .await;
    assert_eq!(combined.len(), 2);

    let page = movements(&app, &owner, "?limit=3&offset=0").await;
    let next = movements(&app, &owner, "?limit=3&offset=3").await;
    assert_eq!(page.len(), 3);
    assert_eq!(next.len(), 3);
    assert_ne!(page[0]["id"], next[0]["id"]);
    let dates: Vec<&str> = page
        .iter()
        .map(|row| row["booked_on"].as_str().unwrap())
        .collect();
    assert!(
        dates.windows(2).all(|pair| pair[0] >= pair[1]),
        "newest first"
    );

    let sample = &movements(&app, &owner, "?q=100000000004").await[0];
    assert_eq!(sample["amount"], 20000.0);
    assert_eq!(sample["amount_cents"], 2_000_000);
    assert_eq!(sample["direction"], "credit");
    assert_eq!(sample["reconciliation_status"], "UNMATCHED");

    for (query, code) in [
        ("?status=nope", "bank_movement.status_invalid"),
        ("?status=IGNORED", "bank_movement.status_invalid"),
        ("?direction=sideways", "bank_movement.direction_invalid"),
        ("?amount=abc", "bank_movement.amount_invalid"),
        ("?from=01/09/2026", "bank_movement.date_invalid"),
    ] {
        let reply = app
            .send(
                Method::GET,
                &format!("/accounts/{}/bank-movements{query}", owner.id),
                Some(&owner.token),
                None,
                None,
            )
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{query}");
        assert_eq!(reply.code(), code);
    }
    app.cleanup().await;
}

#[tokio::test]
async fn filtered_movement_exports_are_queued_and_downloaded_as_csv() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "movement-export").await;
    let account = bank_account(&app, &owner, "0134", "Main").await;
    upload(&app, &owner, account, "", "statement.txt", BANESCO).await;

    let request = app
        .send(
            Method::POST,
            &format!("/accounts/{}/movements/export", owner.id),
            Some(&owner.token),
            None,
            Some(json!({
                "filter": { "q": "100000000004" },
                "file_name": "movements.csv"
            })),
        )
        .await;
    assert_eq!(request.status, StatusCode::ACCEPTED, "{:?}", request.json());
    let queued = request.json();
    assert_eq!(queued["kind"], "movement_csv");
    assert_eq!(queued["invoice_count"], 0);
    assert_eq!(queued["record_count"], 0);

    let id = queued["id"].as_i64().unwrap();
    let path = format!("/accounts/{}/exports/{id}", owner.id);
    let done = super::process_until_done(&app, &path, &owner.token).await;
    assert_eq!(done["status"], "finished");
    assert_eq!(done["invoice_count"], 0);
    assert_eq!(done["record_count"], 1);

    let download = app
        .send(
            Method::GET,
            &format!("{path}/download"),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(download.status, StatusCode::OK);
    assert_eq!(download.headers["content-type"], "text/csv; charset=utf-8");
    assert_eq!(
        download.headers["content-disposition"],
        "attachment; filename=\"movements.csv\""
    );
    let csv = String::from_utf8_lossy(&download.bytes);
    assert!(csv.contains("=\"\"100000000004\"\"\""), "{csv}");
    app.cleanup().await;
}

#[tokio::test]
async fn imports_cannot_be_deleted_and_movements_cannot_be_ignored() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "lifecycle").await;
    let account = bank_account(&app, &owner, "0134", "Main").await;
    let import = upload(&app, &owner, account, "", "a.txt", BANESCO)
        .await
        .json();
    let import_id = import["id"].as_i64().unwrap();
    let rows = movements(&app, &owner, "").await;
    let id = rows[0]["id"].as_i64().unwrap();

    let statement_path = format!("/accounts/{}/statements/{import_id}", owner.id);
    let delete = app
        .send(
            Method::DELETE,
            &statement_path,
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(delete.status, StatusCode::METHOD_NOT_ALLOWED);
    let fetched = app
        .send(Method::GET, &statement_path, Some(&owner.token), None, None)
        .await;
    assert_eq!(fetched.status, StatusCode::OK);

    let movement_path = format!("/accounts/{}/bank-movements/{id}", owner.id);
    let patch = app
        .send(
            Method::PATCH,
            &movement_path,
            Some(&owner.token),
            None,
            Some(json!({ "status": "IGNORED" })),
        )
        .await;
    assert_eq!(patch.status, StatusCode::NOT_FOUND);

    assert_eq!(count(&app, "bank_movements", owner.id).await, 5);
    assert_eq!(count(&app, "statement_imports", owner.id).await, 1);
    assert_eq!(app.stored_files(), 1);
    let rows = movements(&app, &owner, "").await;
    assert!(
        rows.iter()
            .all(|row| row["reconciliation_status"] == "UNMATCHED")
    );
    app.cleanup().await;
}

#[tokio::test]
async fn bank_accounts_report_their_movement_count_and_stay_locked_with_movements() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "counter").await;
    let account = bank_account(&app, &owner, "0134", "Main").await;
    let empty = bank_account(&app, &owner, "0102", "Empty").await;
    let list_path = format!("/accounts/{}/bank-accounts", owner.id);
    let get_path = format!("{list_path}/{account}");
    let counts = |rows: Value| -> Vec<(i64, i64)> {
        rows.as_array()
            .unwrap()
            .iter()
            .map(|row| {
                (
                    row["id"].as_i64().unwrap(),
                    row["movement_count"].as_i64().unwrap(),
                )
            })
            .collect()
    };

    let listed = app
        .send(Method::GET, &list_path, Some(&owner.token), None, None)
        .await;
    assert_eq!(counts(listed.json()), vec![(empty, 0), (account, 0)]);
    let fetched = app
        .send(Method::GET, &get_path, Some(&owner.token), None, None)
        .await;
    assert_eq!(fetched.json()["movement_count"], 0);

    let imported = upload(&app, &owner, account, "", "a.txt", BANESCO).await;
    assert_eq!(imported.status, StatusCode::CREATED);
    let listed = app
        .send(Method::GET, &list_path, Some(&owner.token), None, None)
        .await;
    assert_eq!(counts(listed.json()), vec![(empty, 0), (account, 5)]);
    let fetched = app
        .send(Method::GET, &get_path, Some(&owner.token), None, None)
        .await;
    assert_eq!(fetched.json()["movement_count"], 5);

    let blocked = app
        .send(Method::DELETE, &get_path, Some(&owner.token), None, None)
        .await;
    assert_eq!(blocked.status, StatusCode::CONFLICT);
    assert_eq!(blocked.code(), "bank_account.in_use");
    assert_eq!(count(&app, "bank_movements", owner.id).await, 5);
    let free = app
        .send(
            Method::DELETE,
            &format!("{list_path}/{empty}"),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(free.status, StatusCode::NO_CONTENT);
    app.cleanup().await;
}

#[tokio::test]
async fn statement_access_follows_the_account_grants() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "access").await;
    let reader = grant_reader(&app, &owner, "areader").await;
    let (_, stranger) = app.user(&owner.admin_token, "astranger").await;
    let account = bank_account(&app, &owner, "0134", "Main").await;
    upload(&app, &owner, account, "", "a.txt", BANESCO).await;

    let path = statements_path(&owner, account, "");
    let read = app
        .send(Method::GET, &path, Some(&reader), None, None)
        .await;
    assert_eq!(read.status, StatusCode::OK);
    let reader_rows = app
        .send(
            Method::GET,
            &format!("/accounts/{}/bank-movements", owner.id),
            Some(&reader),
            None,
            None,
        )
        .await;
    assert_eq!(reader_rows.json().as_array().unwrap().len(), 5);

    let import = app
        .upload(&path, &reader, &[("file", "b.txt", BANESCO)])
        .await;
    assert_eq!(import.status, StatusCode::FORBIDDEN);
    assert_eq!(import.code(), "access.read_only");
    for method in [Method::GET, Method::POST] {
        let reply = if method == Method::GET {
            app.send(method, &path, Some(&stranger), None, None).await
        } else {
            app.upload(&path, &stranger, &[("file", "b.txt", BANESCO)])
                .await
        };
        assert_eq!(reply.status, StatusCode::FORBIDDEN);
        assert_eq!(reply.code(), "access.denied");
    }
    let rows = app
        .send(
            Method::GET,
            &format!("/accounts/{}/bank-movements", owner.id),
            Some(&stranger),
            None,
            None,
        )
        .await;
    assert_eq!(rows.status, StatusCode::FORBIDDEN);

    let unknown_account = upload(&app, &owner, 999_999_999, "", "a.txt", BANESCO).await;
    assert_eq!(unknown_account.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown_account.code(), "bank_account.not_found");

    let too_large = vec![b'x'; MAX_UPLOAD_BYTES + 1];
    let large = upload(&app, &owner, account, "", "big.txt", &too_large).await;
    assert_eq!(large.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(large.code(), "attachment.too_large");
    let no_file = app
        .upload(&path, &owner.token, &[("other", "x.txt", b"x")])
        .await;
    assert_eq!(no_file.status, StatusCode::BAD_REQUEST);
    assert_eq!(no_file.code(), "attachment.file_missing");
    app.cleanup().await;
}

#[tokio::test]
async fn migration_0028_moves_ignored_movements_to_unmatched_and_forbids_the_status() {
    let Ok(url) = std::env::var(crate::support::TEST_DATABASE_URL) else {
        eprintln!("skipping Postgres migration test: TEST_DATABASE_URL is not set");
        return;
    };
    let admin = connect(&url, 2).await.expect("test database");
    let name = format!("ignored_{}", uuid::Uuid::new_v4().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&admin)
        .await
        .expect("create database");
    let (base, _) = url.rsplit_once('/').expect("database url");
    let pool = connect(&format!("{base}/{name}"), 4)
        .await
        .expect("fresh database");
    MIGRATOR
        .run_to(27, &pool)
        .await
        .expect("migrations up to 0027");
    let owner: i64 = sqlx::query_scalar(
        "INSERT INTO users (username, display_name, password_hash, role) \
         VALUES ('legacy', 'legacy', 'x', 'user') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let account: i64 = sqlx::query_scalar(
        "INSERT INTO bank_accounts (owner_id, bank_code, alias, account_mask, currency_code) \
         VALUES ($1, '0134', 'Main', '0134****0001', 'VES') RETURNING id",
    )
    .bind(owner)
    .fetch_one(&pool)
    .await
    .unwrap();
    let import: i64 = sqlx::query_scalar(
        "INSERT INTO statement_imports (owner_id, bank_account_id, file_name, file_sha256, \
         format, status) VALUES ($1, $2, 'a.txt', 'abc', 'BANESCO_TXT', 'COMPLETED') RETURNING id",
    )
    .bind(owner)
    .bind(account)
    .fetch_one(&pool)
    .await
    .unwrap();
    let insert = "INSERT INTO bank_movements (owner_id, bank_account_id, import_id, booked_on, \
         reference, description, amount_cents, line_no, fingerprint, reconciliation_status) \
         VALUES ($1, $2, $3, '2026-01-01', 'R', 'D', 100, 1, $4, $5)";
    for (fingerprint, status) in [("f-ignored", "IGNORED"), ("f-matched", "MATCHED")] {
        sqlx::query(insert)
            .bind(owner)
            .bind(account)
            .bind(import)
            .bind(fingerprint)
            .bind(status)
            .execute(&pool)
            .await
            .expect("pre-0028 movement");
    }

    MIGRATOR.run(&pool).await.expect("migrations 0028+");
    let statuses: Vec<String> = sqlx::query_scalar(
        "SELECT reconciliation_status FROM bank_movements ORDER BY line_no, reconciliation_status",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        statuses,
        vec!["MATCHED".to_string(), "UNMATCHED".to_string()]
    );
    let rejected = sqlx::query(insert)
        .bind(owner)
        .bind(account)
        .bind(import)
        .bind("f-new")
        .bind("IGNORED")
        .execute(&pool)
        .await
        .unwrap_err();
    assert!(
        rejected.to_string().contains("bank_movements_status_check"),
        "{rejected}"
    );

    pool.close().await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {name} WITH (FORCE)"
    )))
    .execute(&admin)
    .await
    .expect("drop database");
}

#[tokio::test]
async fn bank_sync_imports_are_stored_and_listed_as_bdv_online() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "online").await;
    let account = bank_account(&app, &owner, "0102", "BDV").await;
    sqlx::query(
        "INSERT INTO statement_imports (owner_id, bank_account_id, file_name, file_sha256, \
         format, status) VALUES ($1, $2, 'movimientos.tsv', 'abc', 'BDV_ONLINE', 'COMPLETED')",
    )
    .bind(owner.id)
    .bind(account)
    .execute(&app.pool)
    .await
    .expect("BDV_ONLINE passes statement_imports_format_check");
    let rejected = sqlx::query(
        "INSERT INTO statement_imports (owner_id, bank_account_id, file_name, file_sha256, \
         format, status) VALUES ($1, $2, 'x.ofx', 'def', 'OFX', 'COMPLETED')",
    )
    .bind(owner.id)
    .bind(account)
    .execute(&app.pool)
    .await
    .unwrap_err();
    assert!(
        rejected
            .to_string()
            .contains("statement_imports_format_check"),
        "{rejected}"
    );
    // BDV_ONLINE only arrives from bank-sync: it is not an upload format.
    let sync_only = upload(
        &app,
        &owner,
        account,
        "?format=BDV_ONLINE",
        "mov.txt",
        BANESCO,
    )
    .await;
    assert_eq!(sync_only.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(sync_only.code(), "statement.unsupported_format");
    assert_eq!(count(&app, "bank_movements", owner.id).await, 0);

    let imports = app
        .send(
            Method::GET,
            &statements_path(&owner, account, ""),
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(imports.status, StatusCode::OK, "{:?}", imports.json());
    let imports = imports.json();
    let completed: Vec<&Value> = imports
        .as_array()
        .unwrap()
        .iter()
        .filter(|import| import["status"] == "COMPLETED")
        .collect();
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0]["format"], "BDV_ONLINE");
    assert_eq!(completed[0]["file_name"], "movimientos.tsv");
    app.cleanup().await;
}

#[tokio::test]
async fn mercantil_online_passes_database_constraints_but_is_not_a_manual_upload_format() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "mercantilonline").await;
    let account = bank_account(&app, &owner, "0105", "Mercantil").await;
    sqlx::query(
        "INSERT INTO statement_imports (owner_id, bank_account_id, file_name, file_sha256, \
         format, status) VALUES ($1, $2, 'movimientos.tsv', 'mercantil', 'MERCANTIL_ONLINE', 'COMPLETED')",
    )
    .bind(owner.id)
    .bind(account)
    .execute(&app.pool)
    .await
    .expect("MERCANTIL_ONLINE passes statement_imports_format_check");

    let sync_only = upload(
        &app,
        &owner,
        account,
        "?format=MERCANTIL_ONLINE",
        "mov.txt",
        BANESCO,
    )
    .await;
    assert_eq!(sync_only.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(sync_only.code(), "statement.unsupported_format");
    app.cleanup().await;
}

#[tokio::test]
async fn a_binance_account_is_a_usdt_pseudo_bank_synced_as_binance_api() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "binance").await;
    let account = bank_account(&app, &owner, "9901", "Binance").await;
    sqlx::query(
        "INSERT INTO statement_imports (owner_id, bank_account_id, file_name, file_sha256, \
         format, status) VALUES ($1, $2, 'binance.jsonl', 'bin', 'BINANCE_API', 'COMPLETED')",
    )
    .bind(owner.id)
    .bind(account)
    .execute(&app.pool)
    .await
    .expect("BINANCE_API passes statement_imports_format_check");
    sqlx::query(
        "INSERT INTO bank_sync_configs (owner_id, bank_account_id, provider, credentials_sealed, \
         account_suffix) VALUES ($1, $2, 'binance', '\\x01', 'USDT')",
    )
    .bind(owner.id)
    .bind(account)
    .execute(&app.pool)
    .await
    .expect("'binance' passes bank_sync_configs_provider_check");
    // BINANCE_API only arrives from bank-sync: it is not an upload format.
    let sync_only = upload(
        &app,
        &owner,
        account,
        "?format=BINANCE_API",
        "mov.txt",
        BANESCO,
    )
    .await;
    assert_eq!(sync_only.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(sync_only.code(), "statement.unsupported_format");
    app.cleanup().await;
}

#[tokio::test]
async fn the_latest_movement_reference_is_the_newest_booked_row_of_the_account() {
    use facturas_backend::application::ports::StatementRepository;
    use facturas_backend::infrastructure::postgres::statements::PgStatementRepository;

    let Some(app) = app().await else { return };
    let owner = owner(&app, "latestref").await;
    let (stranger_id, _) = app.user(&owner.admin_token, "latestref2").await;
    let account = bank_account(&app, &owner, "0134", "Latest").await;
    let empty = bank_account(&app, &owner, "0134", "Empty").await;
    let repository = PgStatementRepository::new(app.pool.clone());
    assert_eq!(
        repository
            .latest_movement_reference(owner.id, account)
            .await
            .unwrap(),
        None
    );
    let reply = upload(&app, &owner, account, "", "estado.txt", BANESCO).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    assert_eq!(
        repository
            .latest_movement_reference(owner.id, account)
            .await
            .unwrap()
            .as_deref(),
        Some("100000000004")
    );
    // A movement without a reference (an interest credit) is skipped.
    sqlx::query("UPDATE bank_movements SET reference = '' WHERE bank_account_id = $1 AND reference = '100000000004'")
        .bind(account)
        .execute(&app.pool)
        .await
        .unwrap();
    assert_eq!(
        repository
            .latest_movement_reference(owner.id, account)
            .await
            .unwrap()
            .as_deref(),
        Some("100000000003")
    );
    assert_eq!(
        repository
            .latest_movement_reference(owner.id, empty)
            .await
            .unwrap(),
        None
    );
    // Scoped by owner: another user's id never sees this account's rows.
    assert_eq!(
        repository
            .latest_movement_reference(stranger_id, account)
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn a_movement_listed_in_another_order_with_other_balances_is_not_imported_twice() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "reorder").await;
    let account = bank_account(&app, &owner, "0134", "Main").await;
    let header = "Fecha Referencia Descripción Monto Saldo";
    let morning = format!(
        "{header}\r\n\
         24/11/2026 100000000001 PAGO UNO -1,00 9,00\r\n\
         24/11/2026 100000000002 PAGO DOS -2,00 7,00\r\n\
         24/11/2026 100000000003 MOVISTAR -3,00 4,00\r\n\
         24/11/2026 100000000003 MOVISTAR -3,00 1,00\r\n"
    );
    let evening = format!(
        "{header}\r\n\
         24/11/2026 100000000002 PAGO DOS 4508 -2,00 8,00\r\n\
         24/11/2026 100000000001 PAGO UNO -1,00 7,00\r\n\
         24/11/2026 100000000003 MOVISTAR -3,00 4,00\r\n\
         24/11/2026 100000000003 MOVISTAR -3,00 1,00\r\n\
         24/11/2026 100000000004 PAGO TRES -1,00 0,00\r\n"
    );
    let first = upload(&app, &owner, account, "", "am.txt", morning.as_bytes()).await;
    assert_eq!(first.status, StatusCode::CREATED, "{:?}", first.json());
    assert_eq!(first.json()["rows_inserted"], 4);

    let preview = upload(
        &app,
        &owner,
        account,
        "?dry_run=true",
        "pm.txt",
        evening.as_bytes(),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json());
    assert_eq!(preview.json()["rows_duplicated"], 4);
    assert_eq!(preview.json()["rows"][0]["is_duplicate"], true);
    assert_eq!(preview.json()["rows"][4]["is_duplicate"], false);

    let second = upload(&app, &owner, account, "", "pm.txt", evening.as_bytes()).await;
    assert_eq!(second.status, StatusCode::CREATED, "{:?}", second.json());
    assert_eq!(second.json()["rows_inserted"], 1);
    assert_eq!(second.json()["rows_duplicated"], 4);
    assert_eq!(count(&app, "bank_movements", owner.id).await, 5);
    let same_day_repeats: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM bank_movements WHERE owner_id = $1 AND reference = '100000000003'",
    )
    .bind(owner.id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(same_day_repeats, 2);
    app.cleanup().await;
}

struct Scratch {
    admin: sqlx::PgPool,
    pool: sqlx::PgPool,
    name: String,
    url: String,
    owner: i64,
    account: i64,
}

impl Scratch {
    async fn at_0033() -> Option<Scratch> {
        let url = std::env::var(crate::support::TEST_DATABASE_URL).ok()?;
        let admin = connect(&url, 2).await.expect("test database");
        let name = format!("fingerprint_{}", uuid::Uuid::new_v4().simple());
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&admin)
            .await
            .expect("create database");
        let (base, _) = url.rsplit_once('/').expect("database url");
        let pool = connect(&format!("{base}/{name}"), 4)
            .await
            .expect("fresh database");
        MIGRATOR
            .run_to(33, &pool)
            .await
            .expect("migrations up to 0033");
        let owner: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, display_name, password_hash, role) \
             VALUES ('legacy', 'legacy', 'x', 'user') RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let account: i64 = sqlx::query_scalar(
            "INSERT INTO bank_accounts (owner_id, bank_code, alias, account_mask, currency_code) \
             VALUES ($1, '0134', 'Main', '0134****0001', 'VES') RETURNING id",
        )
        .bind(owner)
        .fetch_one(&pool)
        .await
        .unwrap();
        Some(Scratch {
            admin,
            pool,
            url: format!("{base}/{name}"),
            name,
            owner,
            account,
        })
    }

    /// An import with its rows `(day, reference, amount_cents, balance_cents)`,
    /// stored the way the old code did (old fingerprints are opaque here).
    async fn import(&self, rows: &[(&str, &str, i64, i64)]) -> i64 {
        let import: i64 = sqlx::query_scalar(
            "INSERT INTO statement_imports (owner_id, bank_account_id, file_name, file_sha256, \
             format, status, rows_total, rows_inserted) \
             VALUES ($1, $2, 'a.txt', gen_random_uuid()::text, 'BANESCO_TXT', 'COMPLETED', $3, $3) \
             RETURNING id",
        )
        .bind(self.owner)
        .bind(self.account)
        .bind(rows.len() as i32)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        for (index, (day, reference, amount, balance)) in rows.iter().enumerate() {
            sqlx::query(
                "INSERT INTO bank_movements (owner_id, bank_account_id, import_id, booked_on, \
                 reference, description, amount_cents, balance_cents, line_no, fingerprint) \
                 VALUES ($1, $2, $3, $4::date, $5, 'D', $6, $7, $8, gen_random_uuid()::text)",
            )
            .bind(self.owner)
            .bind(self.account)
            .bind(import)
            .bind(day)
            .bind(reference)
            .bind(amount)
            .bind(balance)
            .bind(index as i32 + 1)
            .execute(&self.pool)
            .await
            .unwrap();
        }
        import
    }

    /// Runs the pending migrations on their own connection: a failed run
    /// leaves the migrator's advisory lock on its session, so the next run
    /// needs a new one.
    async fn migrate(&self) -> Result<(), sqlx::migrate::MigrateError> {
        let pool = connect(&self.url, 2).await.expect("migration pool");
        let result = MIGRATOR.run(&pool).await;
        pool.close().await;
        result
    }

    async fn close(self) {
        self.pool.close().await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE {} WITH (FORCE)",
            self.name
        )))
        .execute(&self.admin)
        .await
        .expect("drop database");
    }
}

fn rust_fingerprint(rows: &[(&str, &str, i64, i64)], position: usize) -> String {
    use facturas_backend::domain::statement::{ParsedRow, ParsedStatement, StatementFormat};
    let statement = ParsedStatement {
        format: StatementFormat::BanescoTxt,
        period_from: None,
        period_to: None,
        opening_balance_cents: None,
        closing_balance_cents: None,
        declared: None,
        rows: rows
            .iter()
            .enumerate()
            .map(|(index, (day, reference, amount, balance))| ParsedRow {
                line_no: index + 1,
                booked_on: day.parse().unwrap(),
                reference: (*reference).into(),
                description: "D".into(),
                amount_cents: *amount,
                balance_cents: Some(*balance),
                bank_tx_code: None,
                raw_line: String::new(),
            })
            .collect(),
    };
    statement.fingerprints()[position].clone()
}

#[tokio::test]
async fn migration_0039_drops_cross_import_duplicates_and_rewrites_fingerprints_like_rust() {
    let Some(db) = Scratch::at_0033().await else {
        eprintln!("skipping Postgres migration test: TEST_DATABASE_URL is not set");
        return;
    };
    let d = "2026-11-24";
    // Import 1: a manual upload. The MOVISTAR pair is two real charges.
    let first = [
        (d, "R1", -100, 900),
        (d, "R2", -200, 700),
        ("2026-01-08", "MOV", -20_000, 56_477),
        ("2026-01-08", "MOV", -20_000, 36_477),
    ];
    // Import 2: the same day pulled later, reordered balances; R3 is new and
    // the MOV pair appears again plus a third charge.
    let second = [
        (d, "R2", -200, 800),
        (d, "R1", -100, 600),
        (d, "R3", -300, 300),
        ("2026-01-08", "MOV", -20_000, 10),
        ("2026-01-08", "MOV", -20_000, 11),
        ("2026-01-08", "MOV", -20_000, 12),
    ];
    // Import 3: repeats R3 and R1 again.
    let third = [(d, "R3", -300, 50), (d, "R1", -100, 1)];
    let one = db.import(&first).await;
    let two = db.import(&second).await;
    let three = db.import(&third).await;
    // An old fingerprint that equals a new one (balance 0 stood in for the
    // occurrence) must not trip the UNIQUE constraint mid-migration.
    sqlx::query(
        "UPDATE bank_movements SET fingerprint = $1 WHERE import_id = $2 AND reference = 'R3'",
    )
    .bind(facturas_backend::domain::statement::hash_hex(
        "2026-11-24|R1|-100|0",
    ))
    .bind(two)
    .execute(&db.pool)
    .await
    .unwrap();

    db.migrate().await.expect("migration 0039");

    // Survivors: all of import 1; import 2 keeps R3 and the third MOV; import 3 none.
    let survivors: Vec<(i64, String, i32, String)> = sqlx::query_as(
        "SELECT import_id, reference, line_no, fingerprint FROM bank_movements \
         ORDER BY import_id, line_no",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    let shape: Vec<(i64, &str, i32)> = survivors
        .iter()
        .map(|(import, reference, line, _)| (*import, reference.as_str(), *line))
        .collect();
    assert_eq!(
        shape,
        vec![
            (one, "R1", 1),
            (one, "R2", 2),
            (one, "MOV", 3),
            (one, "MOV", 4),
            (two, "R3", 3),
            (two, "MOV", 6),
        ]
    );
    let _ = three;
    let expected = [
        rust_fingerprint(&first, 0),
        rust_fingerprint(&first, 1),
        rust_fingerprint(&first, 2),
        rust_fingerprint(&first, 3),
        rust_fingerprint(&second, 2),
        rust_fingerprint(&second, 5),
    ];
    let actual: Vec<&String> = survivors.iter().map(|row| &row.3).collect();
    assert_eq!(actual, expected.iter().collect::<Vec<_>>());

    let counters: Vec<(i64, i32, i32, i32)> = sqlx::query_as(
        "SELECT id, rows_total, rows_inserted, rows_duplicated FROM statement_imports ORDER BY id",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        counters,
        vec![(one, 4, 4, 0), (two, 6, 2, 4), (three, 2, 0, 2)]
    );
    db.close().await;
}

#[tokio::test]
async fn migration_0039_aborts_when_a_duplicate_to_delete_is_matched_or_linked() {
    let Some(db) = Scratch::at_0033().await else {
        eprintln!("skipping Postgres migration test: TEST_DATABASE_URL is not set");
        return;
    };
    let rows = [("2026-11-24", "R1", -100, 900)];
    db.import(&rows).await;
    let later = db.import(&[("2026-11-24", "R1", -100, 5)]).await;

    sqlx::query("UPDATE bank_movements SET reconciliation_status = 'MATCHED' WHERE import_id = $1")
        .bind(later)
        .execute(&db.pool)
        .await
        .unwrap();
    let matched = db.migrate().await.unwrap_err();
    assert!(
        matched.to_string().contains("matched or linked"),
        "{matched}"
    );

    // Linked while still UNMATCHED: the link alone blocks the delete.
    sqlx::query(
        "UPDATE bank_movements SET reconciliation_status = 'UNMATCHED' WHERE import_id = $1",
    )
    .bind(later)
    .execute(&db.pool)
    .await
    .unwrap();
    let client: i64 = sqlx::query_scalar(
        "INSERT INTO clients (owner_id, name, document_type, document_number) \
         VALUES ($1, 'C', 'V', '1') RETURNING id",
    )
    .bind(db.owner)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let invoice: i64 = sqlx::query_scalar(
        "INSERT INTO invoices (owner_id, invoice_number, date, client_id, currency_code, \
         currency_symbol, exchange_rate, rate_currency_code, rate_currency_symbol) \
         VALUES ($1, 'F-1', '2026-11-24', $2, 'VES', 'Bs', 1, 'USD', '$') RETURNING id",
    )
    .bind(db.owner)
    .bind(client)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO invoice_bank_links (owner_id, invoice_id, bank_movement_id) \
         SELECT $1, $2, id FROM bank_movements WHERE import_id = $3",
    )
    .bind(db.owner)
    .bind(invoice)
    .bind(later)
    .execute(&db.pool)
    .await
    .unwrap();
    let linked = db.migrate().await.unwrap_err();
    assert!(linked.to_string().contains("matched or linked"), "{linked}");

    let untouched: i64 = sqlx::query_scalar("SELECT count(*) FROM bank_movements")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(untouched, 2);
    db.close().await;
}
