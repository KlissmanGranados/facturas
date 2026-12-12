//! `GET /accounts/{id}/invoices/page`: one page of the list with the count,
//! the display totals and the ids of the whole filtered set. Every figure is
//! checked against the answer of the full list (`GET /accounts/{id}/invoices`),
//! which stays the reference: the page holds exactly its elements.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Once};

use axum::http::{Method, StatusCode};
use chrono::NaiveDate;
use serde_json::{Value, json};
use tracing::field::{Field, Visit};
use tracing_subscriber::layer::{Context, SubscriberExt};

use facturas_backend::application::ports::InvoiceRepository;
use facturas_backend::domain::amounts_in::AmountsIn;
use facturas_backend::domain::invoice::{InvoiceDirection, InvoiceDraft, InvoiceItem};
use facturas_backend::domain::money::AmountsVersion;
use facturas_backend::infrastructure::postgres::invoices::PgInvoiceRepository;

use crate::invoice_fixture::{Seeded, line, note, seed, tax};

fn ids_of(list: &Value) -> Vec<i64> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|invoice| invoice["id"].as_i64().unwrap())
        .collect()
}

fn slice(list: &Value, from: usize, count: usize) -> Value {
    Value::Array(
        list.as_array()
            .unwrap()
            .iter()
            .skip(from)
            .take(count)
            .cloned()
            .collect(),
    )
}

/// The display totals of `list` in `code`, worked out in whole cents from the
/// figures each note already carries (the net due in its own currency or in
/// its rate currency): `(converted, others by code as (symbol, amount))`.
pub fn oracle_totals(list: &[Value], code: &str) -> (f64, BTreeMap<String, (String, f64)>) {
    let cents = |value: &Value| (value.as_f64().unwrap() * 100.0).round() as i64;
    let mut converted = 0;
    let mut others: BTreeMap<String, (String, i64)> = BTreeMap::new();
    for invoice in list {
        let own = invoice["currency_code"].as_str().unwrap();
        if own.eq_ignore_ascii_case(code) {
            converted += cents(&invoice["amount_due"]);
        } else if invoice["rate_currency_code"]
            .as_str()
            .unwrap()
            .eq_ignore_ascii_case(code)
        {
            converted += cents(&invoice["amount_due_in_rate_currency"]);
        } else {
            let symbol = invoice["currency_symbol"].as_str().unwrap().to_string();
            others.entry(own.to_uppercase()).or_insert((symbol, 0)).1 +=
                cents(&invoice["amount_due"]);
        }
    }
    (
        converted as f64 / 100.0,
        others
            .into_iter()
            .map(|(code, (symbol, amount))| (code, (symbol, amount as f64 / 100.0)))
            .collect(),
    )
}

fn assert_totals(totals: &Value, list: &[Value], code: &str) {
    let (converted, others) = oracle_totals(list, code);
    assert_eq!(totals["currency_code"], code, "{totals}");
    assert_eq!(totals["converted"].as_f64().unwrap(), converted, "{totals}");
    let listed: BTreeMap<String, (String, f64)> = totals["others"]
        .as_array()
        .unwrap()
        .iter()
        .map(|other| {
            (
                other["code"].as_str().unwrap().to_string(),
                (
                    other["symbol"].as_str().unwrap().to_string(),
                    other["amount"].as_f64().unwrap(),
                ),
            )
        })
        .collect();
    assert_eq!(listed, others, "{totals}");
    // The others are listed in code order.
    let codes: Vec<&str> = totals["others"]
        .as_array()
        .unwrap()
        .iter()
        .map(|other| other["code"].as_str().unwrap())
        .collect();
    let mut sorted = codes.clone();
    sorted.sort();
    assert_eq!(codes, sorted);
}

const FILTERS: [&str; 7] = [
    "",
    "number=NF",
    "client_document=v98765",
    "date_from=2026-02-10&date_to=2026-11-30",
    "direction=received",
    "direction=received&number=000&date_from=2026-02-01",
    "number=NOPE",
];

fn join(filter: &str, extra: &str) -> String {
    let parts: Vec<&str> = [filter, extra]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect();
    format!("?{}", parts.join("&"))
}

#[tokio::test]
async fn a_page_holds_exactly_the_elements_of_the_list_for_that_slice() {
    let Some(s) = seed().await else { return };
    for filter in FILTERS {
        let full = s.get_ok(&join(filter, "")).await;
        let total = full.as_array().unwrap().len();
        for size in [1usize, 2, 3, 100] {
            for page in 1..=(total / size + 2) {
                let answer = s
                    .get_ok(&format!(
                        "/page{}",
                        join(filter, &format!("page={page}&page_size={size}"))
                    ))
                    .await;
                assert_eq!(
                    answer["invoices"],
                    slice(&full, (page - 1) * size, size),
                    "{filter} page {page} of {size}"
                );
                assert_eq!(answer["page"], page);
                assert_eq!(answer["page_size"], size);
            }
        }
    }
    s.finish().await;
}

#[tokio::test]
async fn count_totals_and_ids_describe_the_whole_filtered_set_whatever_the_page() {
    let Some(s) = seed().await else { return };
    for filter in FILTERS {
        let full = s.get_ok(&join(filter, "")).await;
        let list = full.as_array().unwrap();
        for page in 1..=4 {
            let answer = s
                .get_ok(&format!(
                    "/page{}",
                    join(filter, &format!("page={page}&page_size=2"))
                ))
                .await;
            assert_eq!(answer["count"], list.len(), "{filter} page {page}");
            assert_eq!(answer["ids"], json!(ids_of(&full)), "{filter} page {page}");
            assert_eq!(answer["ids_truncated"], false);
            assert_eq!(answer["ids_limit"], 500);
            assert_totals(&answer["totals"], list, "USD");
        }
    }
    s.finish().await;
}

#[tokio::test]
async fn the_totals_are_in_the_currency_of_the_account_settings() {
    let Some(s) = seed().await else { return };
    let settings = format!("/accounts/{}/settings", s.owner_id);
    let current = s
        .app
        .send(Method::GET, &settings, Some(&s.token), None, None)
        .await
        .json();
    let mut body = current.clone();
    body["currency_code"] = json!("VES");
    body["currency_symbol"] = json!("Bs");
    let saved = s
        .app
        .send(Method::PUT, &settings, Some(&s.token), None, Some(body))
        .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    let full = s.get_ok("").await;
    let answer = s.get_ok("/page").await;
    assert_totals(&answer["totals"], full.as_array().unwrap(), "VES");
    s.finish().await;
}

fn ids(answer: &Value) -> Vec<i64> {
    ids_of(&answer["invoices"])
}

#[tokio::test]
async fn each_order_works_both_ways_and_a_tie_is_newest_first_in_both() {
    let Some(s) = seed().await else { return };
    let by = |sort: &'static str| {
        let s = &s;
        async move { ids(&s.get_ok(&format!("/page?sort={sort}")).await) }
    };
    // The fixture: dates 1:01-15, 2 and 3:02-10, 4:03-31, 5:11-30, 6 and 7:12-01.
    assert_eq!(by("date_desc").await, vec![7, 6, 5, 4, 3, 2, 1]);
    // Notes 2 and 3 share a date, and 6 and 7: the id is descending in both orders.
    assert_eq!(by("date_asc").await, vec![1, 3, 2, 4, 5, 7, 6]);
    // Numbers 000001 to 000006, then NF-000001 (note 7).
    assert_eq!(by("number_asc").await, vec![1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(by("number_desc").await, vec![7, 6, 5, 4, 3, 2, 1]);
    // Acme owns 1, 3, 5, 7 and Beta Corp 2, 4, 6.
    // Within a client, newest first whatever the direction.
    assert_eq!(by("client_asc").await, vec![7, 5, 3, 1, 6, 4, 2]);
    assert_eq!(by("client_desc").await, vec![6, 4, 2, 7, 5, 3, 1]);
    // Totals before withholdings: 4:3.04 7:10 2:100 3:115.88 1:124.51 6:1432.09 5:3481.74.
    assert_eq!(by("total_asc").await, vec![4, 7, 2, 3, 1, 6, 5]);
    assert_eq!(by("total_desc").await, vec![5, 6, 1, 3, 2, 7, 4]);
    // The default is the order of the full list.
    let default = s.get_ok("/page").await;
    assert_eq!(ids(&default), ids_of(&s.get_ok("").await));
    // The ids of the whole set follow the requested order, and so do the pages.
    let ordered = s.get_ok("/page?sort=total_asc&page_size=3&page=2").await;
    assert_eq!(ordered["ids"], json!([4, 7, 2, 3, 1, 6, 5]));
    assert_eq!(ids(&ordered), vec![3, 1, 6]);
    let received = s.get_ok("/page?direction=received&sort=date_asc").await;
    assert_eq!(ids(&received), vec![8, 10, 9]);
    s.finish().await;
}

#[tokio::test]
async fn page_and_page_size_default_are_capped_and_out_of_range_pages_are_empty() {
    let Some(s) = seed().await else { return };
    let defaults = s.get_ok("/page").await;
    assert_eq!(
        (defaults["page"].as_i64(), defaults["page_size"].as_i64()),
        (Some(1), Some(25))
    );
    let capped = s.get_ok("/page?page_size=100000").await;
    assert_eq!(capped["page_size"], 100);
    let beyond = s.get_ok("/page?page=9&page_size=5").await;
    assert_eq!(beyond["invoices"], json!([]));
    assert_eq!(beyond["count"], 7);
    assert_eq!(beyond["ids"].as_array().unwrap().len(), 7);
    assert_eq!(beyond["page"], 9);
    for bad in [
        "page=0",
        "page_size=0",
        "page=-1",
        "page=abc",
        "page_size=1.5",
        "sort=price_asc",
        "sort=date",
        "direction=sideways",
    ] {
        let reply = s.get(&format!("/page?{bad}")).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(reply.code(), "request.invalid_query", "{bad}");
    }
    for (bad, code) in [
        ("date_from=nope", "invoice.filter_date_from_invalid"),
        ("date_to=2026-13-01", "invoice.filter_date_to_invalid"),
        (
            "date_from=2026-03-01&date_to=2026-01-01",
            "invoice.filter_date_range_invalid",
        ),
    ] {
        let page = s.get(&format!("/page?{bad}")).await;
        let list = s.get(&format!("?{bad}")).await;
        assert_eq!(
            (page.status, page.code()),
            (list.status, list.code()),
            "{bad}"
        );
        assert_eq!(page.code(), code);
    }
    s.finish().await;
}

fn draft(client_id: i64, day: u32) -> InvoiceDraft {
    InvoiceDraft {
        direction: InvoiceDirection::Issued,
        invoice_number: String::new(),
        supplier_reference: None,
        fiscal: true,
        amounts_in: AmountsIn::default(),
        attach_pdf: false,
        amounts_version: AmountsVersion::CURRENT,
        date: NaiveDate::from_ymd_opt(2027, 1, 1 + day % 28).unwrap(),
        client_id,
        notes: String::new(),
        currency_code: "USD".into(),
        currency_symbol: "$".into(),
        exchange_rate: 1.0,
        exchange_rate_source: None,
        rate_currency_code: "VES".into(),
        rate_currency_symbol: "Bs".into(),
        items: vec![InvoiceItem::new("Service", 1.0, 10.0)],
        taxes: Vec::new(),
        withholdings: Vec::new(),
        recurring_invoice_id: None,
    }
}

/// `count` more issued notes straight through the repository.
async fn add_notes(s: &Seeded, count: u32) {
    let repository = PgInvoiceRepository::new(s.app.pool.clone());
    for day in 0..count {
        repository
            .create(s.owner_id, &draft(s.acme, day))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn the_ids_stop_at_the_cap_and_say_so() {
    let Some(s) = seed().await else { return };
    add_notes(&s, 503).await;
    let answer = s.get_ok("/page?page_size=100&page=6&sort=date_asc").await;
    assert_eq!(answer["count"], 510);
    assert_eq!(answer["ids"].as_array().unwrap().len(), 500);
    assert_eq!(answer["ids_truncated"], true);
    assert_eq!(answer["ids_limit"], 500);
    // The cap cuts the ids, not the pages: the last rows are still reachable.
    assert_eq!(answer["invoices"].as_array().unwrap().len(), 10);
    // Exactly at the cap nothing is cut.
    sqlx::query("DELETE FROM invoices WHERE id IN (SELECT id FROM invoices WHERE owner_id = $1 ORDER BY id DESC LIMIT 10)")
        .bind(s.owner_id)
        .execute(&s.app.pool)
        .await
        .unwrap();
    let exact = s.get_ok("/page?page_size=1").await;
    assert_eq!(exact["count"], 500);
    assert_eq!(exact["ids_truncated"], false);
    assert_eq!(exact["ids"].as_array().unwrap().len(), 500);
    s.finish().await;
}

/// Two notes of 2.90 with 5 % of tax: 3.04 with version 1, 3.05 with version 2.
#[tokio::test]
async fn every_note_contributes_the_figures_of_its_own_rounding_version() {
    let Some(s) = seed().await else { return };
    let half = || {
        note(
            "2030-01-01",
            s.acme,
            "USD",
            "$",
            1.0,
            "USD",
            json!([line("Half", 1.0, 2.90)]),
            json!([tax("IVA", 5.0)]),
            json!([]),
        )
    };
    let old = s.post(half()).await["id"].as_i64().unwrap();
    let new = s.post(half()).await["id"].as_i64().unwrap();
    s.version_1(&[old]).await;
    let answer = s.get_ok("/page?date_from=2030-01-01&sort=total_asc").await;
    assert_eq!(answer["count"], 2);
    assert_eq!(answer["totals"]["converted"], 6.09);
    let versions: Vec<i64> = answer["invoices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|invoice| invoice["amounts_version"].as_i64().unwrap())
        .collect();
    assert_eq!(versions, vec![1, 2]);
    assert_eq!(ids(&answer), vec![old, new]);
    assert_eq!(answer["invoices"][0]["total"], 3.04);
    assert_eq!(answer["invoices"][1]["total"], 3.05);
    s.finish().await;
}

// Statements

#[derive(Clone, Debug)]
struct Statement {
    sql: String,
    rows_returned: Option<u64>,
}

type Sink = Arc<Mutex<Vec<Statement>>>;

thread_local! {
    /// Where the statements run by this thread are collected, while a test
    /// records them (a test runs on one thread of its own).
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
}

/// Hands the statements the pool logs (`tracing` target `sqlx::query`) to the
/// sink of the thread that ran them. Installed once for the whole process, so
/// no test depends on the order of scoped subscribers.
struct Recorder;

#[derive(Default)]
struct Fields {
    summary: String,
    statement: String,
    rows_returned: Option<u64>,
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "summary" => self.summary = value.to_string(),
            "db.statement" => self.statement = value.to_string(),
            _ => {}
        }
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        if field.name() == "rows_returned" {
            self.rows_returned = Some(value);
        }
    }

    fn record_debug(&mut self, _: &Field, _: &dyn std::fmt::Debug) {}
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Recorder {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        if event.metadata().target() != "sqlx::query" {
            return;
        }
        SINK.with(|sink| {
            let Some(sink) = sink.borrow().clone() else {
                return;
            };
            let mut fields = Fields::default();
            event.record(&mut fields);
            sink.lock().unwrap().push(Statement {
                sql: format!("{} {}", fields.summary, fields.statement),
                rows_returned: fields.rows_returned,
            });
        });
    }
}

fn install_recorder() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        tracing::subscriber::set_global_default(tracing_subscriber::registry().with(Recorder))
            .expect("no other subscriber in this test binary");
    });
}

/// The statements `GET .../invoices{tail}` runs.
async fn statements_of(s: &Seeded, tail: &str) -> Vec<Statement> {
    install_recorder();
    let sink = Sink::default();
    SINK.with(|slot| *slot.borrow_mut() = Some(sink.clone()));
    let reply = s.get(tail).await;
    SINK.with(|slot| *slot.borrow_mut() = None);
    assert_eq!(reply.status, StatusCode::OK, "{tail}: {:?}", reply.json());
    sink.lock().unwrap().clone()
}

/// The statement that reads the heavy view of a note (its attachment count is
/// one of the per-row subqueries).
fn is_view(statement: &Statement) -> bool {
    statement.sql.contains("invoice_attachments")
}

#[tokio::test]
async fn a_page_runs_the_same_statements_whatever_the_size_of_the_filtered_set() {
    let Some(s) = seed().await else { return };
    for tail in [
        "/page?page_size=2",
        "/page?page_size=2&sort=total_desc",
        "/page?page_size=2&sort=client_asc&number=0",
    ] {
        let before = statements_of(&s, tail).await;
        assert!(!before.is_empty(), "no statement was recorded: {tail}");
        add_notes(&s, 60).await;
        let after = statements_of(&s, tail).await;
        assert_eq!(before.len(), after.len(), "{tail}: {before:#?} {after:#?}");
        // Fixed work: reading the account, the settings, the set, its lines and the page.
        assert!(after.len() <= 12, "{tail}: {} statements", after.len());
        // The per-row view runs once, for the rows of the page and no others.
        for statements in [&before, &after] {
            let views: Vec<&Statement> = statements.iter().filter(|st| is_view(st)).collect();
            assert_eq!(views.len(), 1, "{tail}: {statements:?}");
            assert_eq!(views[0].rows_returned, Some(2), "{tail}");
        }
        // The set itself is read once, without the view's subqueries.
        let sets: Vec<&Statement> = after
            .iter()
            .filter(|st| st.sql.contains("FROM invoices i JOIN clients c") && !is_view(st))
            .collect();
        assert_eq!(sets.len(), 1, "{tail}");
    }
    s.finish().await;
}

#[tokio::test]
async fn the_full_view_never_runs_for_a_page_beyond_the_end() {
    let Some(s) = seed().await else { return };
    let statements = statements_of(&s, "/page?page=50").await;
    assert!(statements.iter().all(|st| !is_view(st)), "{statements:?}");
    s.finish().await;
}

/// Notes that tie on a column come out newest first (date descending, then
/// id descending) in both directions, as the browser's stable sort left them.
#[tokio::test]
async fn a_tie_comes_out_newest_first_for_the_date_client_and_total_orders_both_ways() {
    let Some(s) = seed().await else { return };
    let tied = |date: &str| {
        note(
            date,
            s.beta,
            "USD",
            "$",
            1.0,
            "USD",
            json!([line("Same", 1.0, 777.0)]),
            json!([]),
            json!([]),
        )
    };
    // Three notes of one client with one total; two share a date.
    let a = s.post(tied("2031-05-01")).await["id"].as_i64().unwrap();
    let b = s.post(tied("2031-05-03")).await["id"].as_i64().unwrap();
    let c = s.post(tied("2031-05-03")).await["id"].as_i64().unwrap();
    let window = "date_from=2031-05-01&date_to=2031-05-31";
    for sort in ["client_asc", "client_desc", "total_asc", "total_desc"] {
        let answer = s.get_ok(&format!("/page?{window}&sort={sort}")).await;
        assert_eq!(ids(&answer), vec![c, b, a], "{sort}");
        assert_eq!(answer["ids"], json!([c, b, a]), "{sort}");
    }
    let asc = s.get_ok(&format!("/page?{window}&sort=date_asc")).await;
    assert_eq!(ids(&asc), vec![a, c, b]);
    let desc = s.get_ok(&format!("/page?{window}&sort=date_desc")).await;
    assert_eq!(ids(&desc), vec![c, b, a]);
    s.finish().await;
}

#[tokio::test]
async fn a_page_or_size_beyond_the_integer_range_is_refused() {
    let Some(s) = seed().await else { return };
    for bad in ["page_size=99999999999", "page=99999999999"] {
        let reply = s.get(&format!("/page?{bad}")).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(reply.code(), "request.invalid_query", "{bad}");
    }
    s.finish().await;
}

#[tokio::test]
async fn names_that_differ_only_by_case_or_accent_page_without_repeating() {
    let Some(s) = seed().await else { return };
    let mut clients = Vec::new();
    // Created out of alphabetical order, with different documents.
    for (position, name) in ["ALVARO", "Álvaro", "alvaro"].into_iter().enumerate() {
        let reply = s
            .app
            .send(
                Method::POST,
                &format!("/accounts/{}/clients", s.owner_id),
                Some(&s.token),
                None,
                Some(crate::client_body(name, &format!("J-77{position}"))),
            )
            .await;
        assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
        clients.push(reply.json()["id"].as_i64().unwrap());
    }
    for (round, client) in clients.iter().cycle().take(6).enumerate() {
        s.post(note(
            &format!("2032-03-{:02}", 1 + round / 2),
            *client,
            "USD",
            "$",
            1.0,
            "USD",
            json!([line("x", 1.0, 5.0)]),
            json!([]),
            json!([]),
        ))
        .await;
    }
    for sort in ["client_asc", "client_desc"] {
        let window = format!("date_from=2032-03-01&date_to=2032-03-31&sort={sort}");
        let whole = s.get_ok(&format!("/page?{window}&page_size=100")).await;
        let expected = ids_of(&json!(
            whole["ids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|id| json!({ "id": id }))
                .collect::<Vec<_>>()
        ));
        assert_eq!(expected.len(), 6);
        let mut walked = Vec::new();
        for page in 1..=7 {
            let answer = s
                .get_ok(&format!("/page?{window}&page_size=1&page={page}"))
                .await;
            walked.extend(ids(&answer));
        }
        assert_eq!(walked, expected, "{sort}");
        let mut unique = walked.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 6, "{sort}: a note repeated or was skipped");
    }
    s.finish().await;
}
