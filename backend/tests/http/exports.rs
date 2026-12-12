//! Export reads against PostgreSQL: the validation answers, the batched
//! queries (scoped to the account owner) and the keyset paging of filtered
//! movement exports.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use facturas_backend::application::exports::{ExportWorker, MAX_EXPORT_INVOICES};
use facturas_backend::application::ports::{
    AttachmentRepository, BankAccountRepository, ClientRepository, ExportArchiver, ExportBundle,
    InvoiceRepository, MovementExportWriter,
};
use facturas_backend::domain::bank::BankAccount;
use facturas_backend::domain::error::DomainResult;
use facturas_backend::domain::invoice::InvoiceDirection;
use facturas_backend::infrastructure::postgres::attachments::PgAttachmentRepository;
use facturas_backend::infrastructure::postgres::bank_accounts::PgBankAccountRepository;
use facturas_backend::infrastructure::postgres::clients::PgClientRepository;
use facturas_backend::infrastructure::postgres::exports::PgExportRepository;
use facturas_backend::infrastructure::postgres::invoices::PgInvoiceRepository;
use facturas_backend::infrastructure::postgres::settings::PgSettingsRepository;
use facturas_backend::infrastructure::postgres::statements::PgStatementRepository;

use facturas_backend::infrastructure::microsoft::UnavailableMicrosoft;

use crate::support::{AppOptions, ScratchDatabase, TestApp, app, app_on_pool};
use crate::{invoice_body, owner_with_client};

/// The export worker claims queued jobs of every account, and other tests'
/// workers (the shared `process_until_done`) claim this test's job too: tests
/// that run a worker or leave a job queued get a database of their own.
async fn scratch_app() -> Option<(ScratchDatabase, TestApp)> {
    let (scratch, pool) = ScratchDatabase::create().await?;
    let app = app_on_pool(pool, AppOptions::default(), Arc::new(UnavailableMicrosoft)).await;
    Some((scratch, app))
}

async fn finish_scratch(scratch: ScratchDatabase, app: TestApp) {
    let pool = app.pool.clone();
    app.cleanup().await;
    scratch.drop(pool).await;
}

async fn create_invoice(app: &TestApp, owner: i64, token: &str, number: &str, client: i64) -> i64 {
    let created = app
        .send(
            Method::POST,
            &format!("/accounts/{owner}/invoices"),
            Some(token),
            None,
            Some(invoice_body(number, "2026-11-20", client)),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.json());
    created.json()["id"].as_i64().unwrap()
}

async fn request_export(
    app: &TestApp,
    owner: i64,
    token: &str,
    body: Value,
) -> (StatusCode, String) {
    let reply = app
        .send(
            Method::POST,
            &format!("/accounts/{owner}/invoices/export"),
            Some(token),
            None,
            Some(body),
        )
        .await;
    let code = reply.code();
    (reply.status, code)
}

#[tokio::test]
async fn export_validation_answers_do_not_change() {
    let Some((scratch, app)) = scratch_app().await else {
        return;
    };
    let (_, admin_token) = app.admin().await;
    let (owner, token, client) = owner_with_client(&app, &admin_token, "exp-val").await;
    let (other, other_token, other_client) =
        owner_with_client(&app, &admin_token, "exp-val-other").await;
    let mine = create_invoice(&app, owner, &token, "000001", client).await;
    let theirs = create_invoice(&app, other, &other_token, "000001", other_client).await;

    let ok = request_export(&app, owner, &token, json!({ "invoice_ids": [mine] })).await;
    assert_eq!(ok.0, StatusCode::ACCEPTED);

    let empty = request_export(&app, owner, &token, json!({ "invoice_ids": [] })).await;
    assert_eq!(empty.1, "invoice.export_empty");
    let ids: Vec<i64> = (1..=i64::try_from(MAX_EXPORT_INVOICES).unwrap() + 1).collect();
    let many = request_export(&app, owner, &token, json!({ "invoice_ids": ids })).await;
    assert_eq!(many.1, "invoice.export_too_many");
    let unknown = request_export(
        &app,
        owner,
        &token,
        json!({ "invoice_ids": [mine, 999_999_999] }),
    )
    .await;
    assert_eq!(
        (unknown.0, unknown.1.as_str()),
        (StatusCode::NOT_FOUND, "invoice.not_found")
    );
    let foreign = request_export(
        &app,
        owner,
        &token,
        json!({ "invoice_ids": [mine, theirs] }),
    )
    .await;
    assert_eq!(foreign.1, "invoice.not_found", "another account's invoice");
    let wrong_direction = request_export(
        &app,
        owner,
        &token,
        json!({ "invoice_ids": [mine], "direction": "received" }),
    )
    .await;
    assert_eq!(wrong_direction.1, "invoice.not_found", "direction check");
    finish_scratch(scratch, app).await;
}

#[tokio::test]
async fn batched_export_reads_refuse_another_owners_rows() {
    let Some(app) = app().await else { return };
    let (_, admin_token) = app.admin().await;
    let (owner, token, client) = owner_with_client(&app, &admin_token, "batch-own").await;
    let (stranger, _, _) = owner_with_client(&app, &admin_token, "batch-str").await;
    let invoice = create_invoice(&app, owner, &token, "000001", client).await;
    let uploaded = app
        .upload(
            &format!("/accounts/{owner}/invoices/{invoice}/attachments"),
            &token,
            &[("file", "proof.png", b"png-bytes")],
        )
        .await;
    assert_eq!(uploaded.status, StatusCode::CREATED);
    let account = bank_account(&app, owner, &token).await;

    let invoices = PgInvoiceRepository::new(app.pool.clone());
    let attachments = PgAttachmentRepository::new(app.pool.clone());
    let clients = PgClientRepository::new(app.pool.clone());
    let accounts = PgBankAccountRepository::new(app.pool.clone());

    let directions = invoices.directions_of(owner, &[invoice]).await.unwrap();
    assert_eq!(directions.get(&invoice), Some(&InvoiceDirection::Issued));
    assert!(
        invoices
            .directions_of(stranger, &[invoice])
            .await
            .unwrap()
            .is_empty()
    );
    assert!(invoices.directions_of(owner, &[]).await.unwrap().is_empty());

    let stored = attachments
        .list_stored_many(owner, &[invoice])
        .await
        .unwrap();
    assert_eq!(stored[&invoice].len(), 1);
    assert_eq!(stored[&invoice][0].attachment.file_name, "proof.png");
    assert!(
        attachments
            .list_stored_many(stranger, &[invoice])
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        attachments
            .list_stored_many(owner, &[])
            .await
            .unwrap()
            .is_empty()
    );

    assert_eq!(clients.find_many(owner, &[client]).await.unwrap().len(), 1);
    assert!(
        clients
            .find_many(stranger, &[client])
            .await
            .unwrap()
            .is_empty()
    );
    assert!(clients.find_many(owner, &[]).await.unwrap().is_empty());

    assert_eq!(
        accounts.find_many(owner, &[account]).await.unwrap().len(),
        1
    );
    assert!(
        accounts
            .find_many(stranger, &[account])
            .await
            .unwrap()
            .is_empty()
    );
    assert!(accounts.find_many(owner, &[]).await.unwrap().is_empty());
    app.cleanup().await;
}

async fn bank_account(app: &TestApp, owner: i64, token: &str) -> i64 {
    let reply = app
        .send(
            Method::POST,
            &format!("/accounts/{owner}/bank-accounts"),
            Some(token),
            None,
            Some(json!({ "bank_code": "0134", "alias": "Main", "account_mask": "0134****0001" })),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()["id"].as_i64().unwrap()
}

/// Inserts one movement; `fingerprint` only has to be unique per account.
async fn insert_movement(
    pool: &PgPool,
    owner: i64,
    account: i64,
    import: i64,
    day: u32,
    line: i32,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO bank_movements (owner_id, bank_account_id, import_id, booked_on, reference, \
         amount_cents, line_no, fingerprint) \
         VALUES ($1, $2, $3, make_date(2026, 10, $4::int), $5, 1000, $6, $5) RETURNING id",
    )
    .bind(owner)
    .bind(account)
    .bind(import)
    .bind(i32::try_from(day).unwrap())
    .bind(format!("ref-{import}-{day}-{line}"))
    .bind(line)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn insert_import(pool: &PgPool, owner: i64, account: i64, tag: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO statement_imports (owner_id, bank_account_id, file_name, file_sha256, status) \
         VALUES ($1, $2, $3, $3, 'COMPLETED') RETURNING id",
    )
    .bind(owner)
    .bind(account)
    .bind(tag)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Records every page the worker writes and runs `after_page` once each page
/// is written: the moment a statement import or a sync could insert rows.
#[derive(Clone)]
struct HookedArchiver {
    pages: Arc<Mutex<Vec<Vec<i64>>>>,
    pool: PgPool,
    owner: i64,
    account: i64,
    import: i64,
}

struct HookedWriter {
    archiver: HookedArchiver,
}

#[async_trait]
impl ExportArchiver for HookedArchiver {
    async fn write(&self, _bundle: ExportBundle) -> DomainResult<i64> {
        Ok(1)
    }
    async fn begin_movement_csv(
        &self,
        _bundle: ExportBundle,
    ) -> DomainResult<Box<dyn MovementExportWriter>> {
        Ok(Box::new(HookedWriter {
            archiver: self.clone(),
        }))
    }
    async fn remove_attempt(&self, _: i64, _: i32) -> DomainResult<()> {
        Ok(())
    }
    async fn remove(&self, _: i64) -> DomainResult<()> {
        Ok(())
    }
    async fn sweep_partials(&self) -> DomainResult<usize> {
        Ok(0)
    }
}

#[async_trait]
impl MovementExportWriter for HookedWriter {
    async fn write_page(
        &mut self,
        movements: &[facturas_backend::domain::statement::BankMovement],
        _: &[BankAccount],
    ) -> DomainResult<()> {
        let archiver = &self.archiver;
        let page = {
            let mut pages = archiver.pages.lock().unwrap();
            pages.push(movements.iter().map(|m| m.id).collect());
            pages.len()
        };
        let (pool, owner, account, import) = (
            &archiver.pool,
            archiver.owner,
            archiver.account,
            archiver.import,
        );
        match page {
            1 => {
                // Newer than everything read, sorting before the first page.
                insert_movement(pool, owner, account, import, 20, 1).await;
                // Same day as an already read row, newer import: sorts before it.
                insert_movement(pool, owner, account, import, 6, 1).await;
                // Older than the cursor: lands among the unread rows.
                insert_movement(pool, owner, account, import, 4, 9).await;
            }
            2 => {
                insert_movement(pool, owner, account, import, 21, 1).await;
                insert_movement(pool, owner, account, import, 2, 9).await;
            }
            _ => {}
        }
        Ok(())
    }
    async fn finish(self: Box<Self>) -> DomainResult<i64> {
        Ok(1)
    }
    async fn abort(self: Box<Self>) -> DomainResult<()> {
        Ok(())
    }
}

#[tokio::test]
async fn a_filtered_movement_export_reads_each_movement_once_while_rows_are_inserted() {
    let Some((scratch, app)) = scratch_app().await else {
        return;
    };
    let (_, admin_token) = app.admin().await;
    let (owner, token, _) = owner_with_client(&app, &admin_token, "keyset").await;
    let account = bank_account(&app, owner, &token).await;
    let first_import = insert_import(&app.pool, owner, account, "first").await;
    let later_import = insert_import(&app.pool, owner, account, "later").await;

    // Seven movements at the start, listed newest first: days 7 down to 1.
    let mut originals = Vec::new();
    for day in 1..=7 {
        originals.push(insert_movement(&app.pool, owner, account, first_import, day, 1).await);
    }
    originals.reverse();

    let queued = app
        .send(
            Method::POST,
            &format!("/accounts/{owner}/movements/export"),
            Some(&token),
            None,
            Some(json!({ "filter": {}, "file_name": "m.csv" })),
        )
        .await;
    assert_eq!(queued.status, StatusCode::ACCEPTED, "{:?}", queued.json());

    let pages = Arc::new(Mutex::new(Vec::new()));
    let archiver = HookedArchiver {
        pages: pages.clone(),
        pool: app.pool.clone(),
        owner,
        account,
        import: later_import,
    };
    let pool = app.pool.clone();
    let worker = ExportWorker::new(
        Arc::new(PgExportRepository::new(pool.clone())),
        Arc::new(PgInvoiceRepository::new(pool.clone())),
        Arc::new(PgClientRepository::new(pool.clone())),
        Arc::new(PgSettingsRepository::new(pool.clone())),
        Arc::new(PgAttachmentRepository::new(pool.clone())),
        Arc::new(PgBankAccountRepository::new(pool.clone())),
        Arc::new(PgStatementRepository::new(pool.clone())),
        Arc::new(archiver),
    )
    .with_page_size(3);
    assert!(worker.run_once().await.unwrap());

    let written: Vec<i64> = pages.lock().unwrap().iter().flatten().copied().collect();
    let mut seen = written.clone();
    seen.sort();
    seen.dedup();
    assert_eq!(
        seen.len(),
        written.len(),
        "no movement is written twice: {written:?}"
    );
    let kept: Vec<i64> = written
        .iter()
        .copied()
        .filter(|id| originals.contains(id))
        .collect();
    assert_eq!(
        kept, originals,
        "every movement present at the start, once and in order: written={written:?} originals={originals:?}"
    );
    finish_scratch(scratch, app).await;
}
