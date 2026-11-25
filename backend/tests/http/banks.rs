use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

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
async fn movements_can_be_ignored_restored_and_deleted_with_their_statement() {
    let Some(app) = app().await else { return };
    let owner = owner(&app, "lifecycle").await;
    let reader = grant_reader(&app, &owner, "lreader").await;
    let account = bank_account(&app, &owner, "0134", "Main").await;
    let import = upload(&app, &owner, account, "", "a.txt", BANESCO)
        .await
        .json();
    let import_id = import["id"].as_i64().unwrap();
    let rows = movements(&app, &owner, "").await;
    let id = rows[0]["id"].as_i64().unwrap();
    let path = format!("/accounts/{}/bank-movements/{id}", owner.id);

    let ignored = app
        .send(
            Method::PATCH,
            &path,
            Some(&owner.token),
            None,
            Some(json!({ "status": "IGNORED" })),
        )
        .await;
    assert_eq!(ignored.status, StatusCode::OK, "{:?}", ignored.json());
    assert_eq!(ignored.json()["reconciliation_status"], "IGNORED");
    assert_eq!(movements(&app, &owner, "?status=IGNORED").await.len(), 1);
    let restored = app
        .send(
            Method::PATCH,
            &path,
            Some(&owner.token),
            None,
            Some(json!({ "status": "UNMATCHED" })),
        )
        .await;
    assert_eq!(restored.json()["reconciliation_status"], "UNMATCHED");

    for status in ["MATCHED", "nope", ""] {
        let rejected = app
            .send(
                Method::PATCH,
                &path,
                Some(&owner.token),
                None,
                Some(json!({ "status": status })),
            )
            .await;
        assert_eq!(
            rejected.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{status}"
        );
        assert_eq!(rejected.code(), "bank_movement.status_invalid");
    }
    let read_only = app
        .send(
            Method::PATCH,
            &path,
            Some(&reader),
            None,
            Some(json!({ "status": "IGNORED" })),
        )
        .await;
    assert_eq!(read_only.status, StatusCode::FORBIDDEN);
    let missing = app
        .send(
            Method::PATCH,
            &format!("/accounts/{}/bank-movements/999999999", owner.id),
            Some(&owner.token),
            None,
            Some(json!({ "status": "IGNORED" })),
        )
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.code(), "bank_movement.not_found");

    // A reconciled movement can neither change state nor lose its statement.
    sqlx::query("UPDATE bank_movements SET reconciliation_status = 'MATCHED' WHERE id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .unwrap();
    let matched = app
        .send(
            Method::PATCH,
            &path,
            Some(&owner.token),
            None,
            Some(json!({ "status": "IGNORED" })),
        )
        .await;
    assert_eq!(matched.status, StatusCode::CONFLICT);
    assert_eq!(matched.code(), "bank_movement.matched");
    let statement_path = format!("/accounts/{}/statements/{import_id}", owner.id);
    let blocked = app
        .send(
            Method::DELETE,
            &statement_path,
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(blocked.status, StatusCode::CONFLICT);
    assert_eq!(blocked.code(), "statement.has_matched_movements");
    assert_eq!(count(&app, "bank_movements", owner.id).await, 5);
    assert_eq!(app.stored_files(), 1);

    sqlx::query("UPDATE bank_movements SET reconciliation_status = 'UNMATCHED' WHERE id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .unwrap();
    let denied = app
        .send(Method::DELETE, &statement_path, Some(&reader), None, None)
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    let deleted = app
        .send(
            Method::DELETE,
            &statement_path,
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert_eq!(count(&app, "bank_movements", owner.id).await, 0);
    assert_eq!(count(&app, "statement_imports", owner.id).await, 0);
    assert_eq!(app.stored_files(), 0);
    let gone = app
        .send(
            Method::DELETE,
            &statement_path,
            Some(&owner.token),
            None,
            None,
        )
        .await;
    assert_eq!(gone.code(), "statement.not_found");

    // The same file can be imported again once its statement is gone.
    let again = upload(&app, &owner, account, "", "a.txt", BANESCO).await;
    assert_eq!(again.status, StatusCode::CREATED);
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
