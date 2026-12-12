//! `GET /accounts/{id}/invoices/summary`: the figures of the dashboard, worked
//! out on the server with the rules the browser applied, and the usage counts
//! of taxes and withholdings. The figures are checked against an oracle that
//! works in whole cents from the full lists of both directions; the rule by
//! rule cases of the browser's tests are in `domain::invoice_page`.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::invoice_fixture::{Seeded, line, note, seed, tax, withholding};
use crate::invoice_pages::oracle_totals;

async fn summary(s: &Seeded, code: &str, today: &str) -> Value {
    s.get_ok(&format!("/summary?display_currency={code}&today={today}"))
        .await
}

async fn lists(s: &Seeded) -> (Vec<Value>, Vec<Value>) {
    let issued = s.get_ok("").await.as_array().unwrap().clone();
    let received = s
        .get_ok("?direction=received")
        .await
        .as_array()
        .unwrap()
        .clone();
    (issued, received)
}

fn counted(list: &[Value]) -> Vec<Value> {
    list.iter()
        .filter(|invoice| invoice["status"] != "ANULADA")
        .cloned()
        .collect()
}

fn in_month(list: &[Value], prefix: &str) -> Vec<Value> {
    list.iter()
        .filter(|invoice| invoice["date"].as_str().unwrap().starts_with(prefix))
        .cloned()
        .collect()
}

fn assert_totals(totals: &Value, list: &[Value], code: &str) {
    let (converted, others) = oracle_totals(list, code);
    assert_eq!(totals["currency_code"], code, "{totals}");
    assert_eq!(totals["converted"].as_f64().unwrap(), converted, "{totals}");
    let listed: Vec<(String, String, f64)> = totals["others"]
        .as_array()
        .unwrap()
        .iter()
        .map(|other| {
            (
                other["code"].as_str().unwrap().to_string(),
                other["symbol"].as_str().unwrap().to_string(),
                other["amount"].as_f64().unwrap(),
            )
        })
        .collect();
    let expected: Vec<(String, String, f64)> = others
        .into_iter()
        .map(|(code, (symbol, amount))| (code, symbol, amount))
        .collect();
    assert_eq!(listed, expected, "{totals}");
}

/// The summary of one direction as the browser's rules give it, from the
/// full list of that direction.
fn assert_direction(figures: &Value, list: &[Value], code: &str, today: &str) {
    let month = &today[..7];
    let live = counted(list);
    assert_eq!(figures["count"], list.len());
    assert_eq!(figures["month_count"], in_month(&live, month).len());
    assert_totals(&figures["month"], &in_month(&live, month), code);
    assert_totals(&figures["total"], &live, code);
    let pending: Vec<Value> = live
        .iter()
        .filter(|invoice| invoice["status"] == "PENDIENTE")
        .cloned()
        .collect();
    assert_totals(&figures["pending"], &pending, code);
    let year: i32 = today[..4].parse().unwrap();
    let current: i32 = today[5..7].parse().unwrap();
    let months = figures["monthly"].as_array().unwrap();
    assert_eq!(months.len(), 6);
    for (position, entry) in months.iter().enumerate() {
        let index = year * 12 + (current - 1) - (5 - position as i32);
        let (y, m) = (index.div_euclid(12), index.rem_euclid(12) + 1);
        assert_eq!(
            (entry["year"].as_i64(), entry["month"].as_i64()),
            (Some(y as i64), Some(m as i64))
        );
        let prefix = format!("{y}-{m:02}");
        let (converted, _) = oracle_totals(
            &in_month(&live, &prefix)
                .into_iter()
                .filter(|invoice| {
                    [&invoice["currency_code"], &invoice["rate_currency_code"]]
                        .iter()
                        .any(|c| c.as_str().unwrap().eq_ignore_ascii_case(code))
                })
                .collect::<Vec<_>>(),
            code,
        );
        assert_eq!(entry["total"].as_f64().unwrap(), converted, "{prefix}");
    }
}

fn latest(lists: &[&Vec<Value>]) -> Vec<Value> {
    let mut all: Vec<Value> = lists.iter().flat_map(|list| list.iter().cloned()).collect();
    all.sort_by(|a, b| {
        b["date"]
            .as_str()
            .cmp(&a["date"].as_str())
            .then(b["id"].as_i64().cmp(&a["id"].as_i64()))
    });
    all.truncate(6);
    all
}

#[tokio::test]
async fn the_summary_gives_the_figures_the_browser_computes_to_the_cent() {
    let Some(s) = seed().await else { return };
    let (issued, received) = lists(&s).await;
    for (code, today) in [
        ("USD", "2026-12-12"),
        ("USD", "2026-11-30"),
        ("EUR", "2026-12-12"),
        ("VES", "2026-03-31"),
        ("USD", "2027-06-01"),
    ] {
        let answer = summary(&s, code, today).await;
        assert_eq!(answer["display_currency"], code);
        assert_eq!(answer["today"], today);
        assert_direction(&answer["issued"], &issued, code, today);
        assert_direction(&answer["received"], &received, code, today);
        let live: Vec<Value> = counted(&issued)
            .into_iter()
            .chain(counted(&received))
            .collect();
        let partly = live.iter().any(|invoice| {
            ![&invoice["currency_code"], &invoice["rate_currency_code"]]
                .iter()
                .any(|c| c.as_str().unwrap().eq_ignore_ascii_case(code))
        });
        assert_eq!(answer["partly_converted"], partly, "{code} {today}");
        let (receivable, _) = oracle_totals(&counted(&issued), code);
        let (payable, _) = oracle_totals(&counted(&received), code);
        let net = ((receivable - payable) * 100.0).round() / 100.0;
        assert_eq!(
            answer["net_balance"].as_f64().unwrap(),
            net,
            "{code} {today}"
        );
    }
    s.finish().await;
}

#[tokio::test]
async fn the_fixture_figures_in_dollars_as_a_person_would_read_them() {
    let Some(s) = seed().await else { return };
    let answer = summary(&s, "USD", "2026-12-12").await;
    // Issued: 7 notes, the one of March voided. December holds notes 6 and 7.
    assert_eq!(answer["issued"]["count"], 7);
    assert_eq!(answer["issued"]["month_count"], 2);
    assert_eq!(answer["issued"]["month"]["converted"], 1442.09);
    // Voided notes are out of the total (1432.09 + 10 + 44749.45 + 107.3 + 97 + 124.51).
    assert_eq!(answer["issued"]["total"]["converted"], 46520.35);
    // Pending: every counted note but the paid euro one (107.3).
    assert_eq!(answer["issued"]["pending"]["converted"], 46413.05);
    // Received: the voided one is out; 46.4 pending and 17.98 paid.
    assert_eq!(answer["received"]["count"], 3);
    assert_eq!(answer["received"]["total"]["converted"], 64.38);
    assert_eq!(answer["received"]["pending"]["converted"], 46.4);
    assert_eq!(answer["net_balance"], 46455.97);
    assert_eq!(answer["partly_converted"], false);
    let months: Vec<(i64, i64)> = answer["issued"]["monthly"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["year"].as_i64().unwrap(), m["month"].as_i64().unwrap()))
        .collect();
    assert_eq!(
        months,
        vec![
            (2026, 7),
            (2026, 8),
            (2026, 9),
            (2026, 10),
            (2026, 11),
            (2026, 12)
        ]
    );
    s.finish().await;
}

#[tokio::test]
async fn the_month_and_the_window_follow_the_date_the_caller_sends() {
    let Some(s) = seed().await else { return };
    // The last day of December and the first of January: the month of today
    // changes, and so does the window of six months.
    let december = summary(&s, "USD", "2026-12-31").await;
    assert_eq!(december["issued"]["month_count"], 2);
    assert_eq!(december["issued"]["monthly"][5]["month"], 12);
    assert_eq!(december["issued"]["monthly"][5]["total"], 1442.09);
    assert_eq!(december["issued"]["monthly"][0]["month"], 7);
    let january = summary(&s, "USD", "2027-01-01").await;
    assert_eq!(january["issued"]["month_count"], 0);
    assert_eq!(january["issued"]["month"]["converted"], 0.0);
    assert_eq!(january["issued"]["monthly"][5]["year"], 2027);
    assert_eq!(january["issued"]["monthly"][5]["month"], 1);
    assert_eq!(january["issued"]["monthly"][5]["total"], 0.0);
    assert_eq!(january["issued"]["monthly"][4]["total"], 1442.09);
    assert_eq!(january["issued"]["monthly"][0]["year"], 2026);
    assert_eq!(january["issued"]["monthly"][0]["month"], 8);
    // The first and the last day of a month belong to it; the figures that are
    // not about the month do not move.
    let first = summary(&s, "USD", "2026-11-01").await;
    let last = summary(&s, "USD", "2026-11-30").await;
    assert_eq!(first["issued"]["month_count"], 1);
    assert_eq!(first["issued"]["month"], last["issued"]["month"]);
    assert_eq!(first["issued"]["total"], last["issued"]["total"]);
    // A year boundary backwards: the window of March spans two years.
    let march = summary(&s, "USD", "2026-03-31").await;
    let window: Vec<(i64, i64)> = march["received"]["monthly"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["year"].as_i64().unwrap(), m["month"].as_i64().unwrap()))
        .collect();
    assert_eq!(
        window,
        vec![
            (2025, 10),
            (2025, 11),
            (2025, 12),
            (2026, 1),
            (2026, 2),
            (2026, 3)
        ]
    );
    s.finish().await;
}

#[tokio::test]
async fn a_note_in_another_currency_converts_only_through_its_own_rate_else_it_stays_apart() {
    let Some(s) = seed().await else { return };
    // Display in euros: the euro note converts as itself; the dollar notes
    // (rate currency bolivares) and the bolivares note (rate currency dollars)
    // have no rate to euros and are listed by currency.
    let euros = summary(&s, "EUR", "2026-12-12").await;
    assert_eq!(euros["partly_converted"], true);
    assert_eq!(euros["issued"]["total"]["converted"], 115.88);
    let others: Vec<&str> = euros["issued"]["total"]["others"]
        .as_array()
        .unwrap()
        .iter()
        .map(|other| other["code"].as_str().unwrap())
        .collect();
    assert_eq!(others, vec!["USD", "VES"]);
    // Display in bolivares: dollar notes convert with their own 36.5.
    let bolivares = summary(&s, "VES", "2026-12-12").await;
    let list = s.get_ok("").await;
    let usd_note = list
        .as_array()
        .unwrap()
        .iter()
        .find(|invoice| invoice["id"] == 6)
        .unwrap();
    assert_eq!(usd_note["amount_due_in_rate_currency"], 39.24);
    assert_eq!(bolivares["issued"]["month"]["others"], json!([]));
    // A usable rate lets a euro note convert too when its rate currency is the display one.
    let eur_note = note(
        "2026-12-05",
        s.acme,
        "EUR",
        "€",
        0.02,
        "VES",
        json!([line("Euro", 1.0, 2.0)]),
        json!([]),
        json!([]),
    );
    let id = s.post(eur_note).await["id"].as_i64().unwrap();
    let again = summary(&s, "VES", "2026-12-12").await;
    let (issued, _) = lists(&s).await;
    let added = issued.iter().find(|invoice| invoice["id"] == id).unwrap();
    assert_eq!(added["amount_due_in_rate_currency"], 100.0);
    assert_direction(&again["issued"], &issued, "VES", "2026-12-12");
    s.finish().await;
}

#[tokio::test]
async fn the_six_latest_notes_come_newest_first_with_ties_by_id_overall_and_by_direction() {
    let Some(s) = seed().await else { return };
    let (issued, received) = lists(&s).await;
    let answer = summary(&s, "USD", "2026-12-12").await;
    let ids = |value: &Value| -> Vec<i64> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|invoice| invoice["id"].as_i64().unwrap())
            .collect()
    };
    // Both directions: 10 and 9 (received, 12-01), 7 and 6 (12-01), 5, 4.
    assert_eq!(ids(&answer["recent"]), vec![10, 9, 7, 6, 5, 4]);
    assert_eq!(ids(&answer["issued"]["recent"]), vec![7, 6, 5, 4, 3, 2]);
    assert_eq!(ids(&answer["received"]["recent"]), vec![10, 9, 8]);
    // Voided notes are listed (note 4 and note 10 are voided).
    assert_eq!(answer["recent"], json!(latest(&[&issued, &received])));
    // Each element is the note exactly as the list answers it.
    for note in answer["issued"]["recent"].as_array().unwrap() {
        let listed = issued
            .iter()
            .find(|invoice| invoice["id"] == note["id"])
            .unwrap();
        assert_eq!(note, listed);
    }
    s.finish().await;
}

#[tokio::test]
async fn the_summary_is_refused_without_a_currency_or_a_date_and_for_a_bad_one() {
    let Some(s) = seed().await else { return };
    for tail in [
        "/summary",
        "/summary?display_currency=USD",
        "/summary?today=2026-12-12",
        "/summary?display_currency=&today=2026-12-12",
        "/summary?display_currency=%20&today=2026-12-12",
        "/summary?display_currency=USD&today=",
        "/summary?display_currency=USD&today=12/12/2026",
        "/summary?display_currency=USD&today=2026-13-01",
        "/summary?display_currency=USD&today=2026-02-30",
    ] {
        let reply = s.get(tail).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{tail}");
        assert_eq!(reply.code(), "request.invalid_query", "{tail}");
    }
    s.finish().await;
}

// The guards of the list are the guards of the page and of the summary.

#[tokio::test]
async fn the_page_and_the_summary_answer_who_cannot_read_the_list_exactly_as_the_list_does() {
    let Some(s) = seed().await else { return };
    let admin = s.admin_token.clone();
    let (_, stranger) = s.app.user(&admin, "stranger").await;
    let (_, reader) = s.app.user(&admin, "reader").await;
    let granted = s
        .app
        .send(
            Method::POST,
            "/me/grants",
            Some(&s.token),
            None,
            Some(json!({ "username": s.app.username("reader") })),
        )
        .await;
    assert_eq!(granted.status, StatusCode::CREATED, "{:?}", granted.json());
    let tails = [
        ("", ""),
        ("/page", ""),
        ("/summary", "?display_currency=USD&today=2026-12-12"),
    ];
    let call = |tail: String, token: Option<String>| {
        let s = &s;
        async move {
            let reply = s
                .app
                .send(Method::GET, &s.path(&tail), token.as_deref(), None, None)
                .await;
            (reply.status, reply.code())
        }
    };
    // No token and a user with no access: the same answer as the list.
    for token in [None, Some(stranger.clone())] {
        let reference = call(String::new(), token.clone()).await;
        assert_ne!(reference.0, StatusCode::OK);
        for (tail, query) in tails {
            assert_eq!(
                call(format!("{tail}{query}"), token.clone()).await,
                reference,
                "{tail} with {:?}",
                token.is_some()
            );
        }
    }
    // A reader reads all three; the owner too.
    for token in [reader.clone(), s.token.clone()] {
        for (tail, query) in tails {
            let (status, _) = call(format!("{tail}{query}"), Some(token.clone())).await;
            assert_eq!(status, StatusCode::OK, "{tail}");
        }
    }
    // Revoking the grant takes all three away at once.
    let grant = granted.json()["reader"]["id"].as_i64().unwrap();
    let revoked = s
        .app
        .send(
            Method::DELETE,
            &format!("/me/grants/{grant}"),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    let reference = call(String::new(), Some(reader.clone())).await;
    assert_ne!(reference.0, StatusCode::OK);
    for (tail, query) in tails {
        assert_eq!(
            call(format!("{tail}{query}"), Some(reader.clone())).await,
            reference,
            "{tail} after the revoke"
        );
    }
    s.finish().await;
}

// Usage counts

async fn catalog(s: &Seeded, kind: &str, body: Value) -> Value {
    let reply = s
        .app
        .send(
            Method::POST,
            &format!("/accounts/{}/{kind}", s.owner_id),
            Some(&s.token),
            None,
            Some(body),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
    reply.json()
}

async fn counts(s: &Seeded, kind: &str) -> Vec<(i64, i64)> {
    let reply = s
        .app
        .send(
            Method::GET,
            &format!("/accounts/{}/{kind}", s.owner_id),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    reply
        .json()
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["id"].as_i64().unwrap(),
                row["invoice_count"].as_i64().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn taxes_and_withholdings_say_how_many_invoices_use_them() {
    let Some(s) = seed().await else { return };
    let iva = catalog(&s, "taxes", json!({ "name": "IVA 16", "rate": 16.0 })).await;
    let unused = catalog(&s, "taxes", json!({ "name": "Unused", "rate": 1.0 })).await;
    let islr = catalog(
        &s,
        "withholdings",
        json!({ "name": "ISLR 3", "rate": 3.0, "base": "subtotal" }),
    )
    .await;
    let never = catalog(
        &s,
        "withholdings",
        json!({ "name": "Never", "rate": 1.0, "base": "subtotal" }),
    )
    .await;
    // A fresh catalog entry counts none, in the answer that creates it too.
    for created in [&iva, &unused, &islr, &never] {
        assert_eq!(created["invoice_count"], 0, "{created}");
    }
    let (iva_id, unused_id) = (iva["id"].as_i64().unwrap(), unused["id"].as_i64().unwrap());
    let (islr_id, never_id) = (islr["id"].as_i64().unwrap(), never["id"].as_i64().unwrap());
    assert_eq!(counts(&s, "taxes").await, vec![(iva_id, 0), (unused_id, 0)]);

    let with = |tax_id: i64, withholding_id: Option<i64>, date: &str| {
        let mut body = note(
            date,
            s.acme,
            "USD",
            "$",
            1.0,
            "USD",
            json!([line("x", 1.0, 100.0)]),
            // The same tax twice in one note: the note counts once.
            json!([
                { "tax_id": tax_id, "name": "IVA 16", "rate": 16.0 },
                { "tax_id": tax_id, "name": "IVA 16 again", "rate": 16.0 }
            ]),
            match withholding_id {
                Some(id) => {
                    json!([{ "withholding_id": id, "name": "ISLR 3", "rate": 3.0, "base": "subtotal" }])
                }
                None => json!([]),
            },
        );
        body["notes"] = json!("usage");
        body
    };
    let one = s.post(with(iva_id, Some(islr_id), "2026-12-02")).await["id"]
        .as_i64()
        .unwrap();
    s.post(with(iva_id, None, "2026-12-03")).await;
    let mut received = with(iva_id, Some(islr_id), "2026-12-04");
    received["direction"] = json!("received");
    received["supplier_reference"] = json!("U-1");
    received["client_id"] = json!(s.supplier);
    let third = s.post(received).await["id"].as_i64().unwrap();
    // A note that uses neither, and notes that use a tax by name only.
    s.post(note(
        "2026-12-05",
        s.acme,
        "USD",
        "$",
        1.0,
        "USD",
        json!([line("x", 1.0, 1.0)]),
        json!([tax("IVA 16", 16.0)]),
        json!([withholding("ISLR 3", 3.0)]),
    ))
    .await;
    assert_eq!(counts(&s, "taxes").await, vec![(iva_id, 3), (unused_id, 0)]);
    assert_eq!(
        counts(&s, "withholdings").await,
        vec![(islr_id, 2), (never_id, 0)]
    );

    // A voided note still counts, as it does for the count of a client.
    s.set_status(one, "ANULADA").await;
    assert_eq!(counts(&s, "taxes").await, vec![(iva_id, 3), (unused_id, 0)]);
    assert_eq!(
        counts(&s, "withholdings").await,
        vec![(islr_id, 2), (never_id, 0)]
    );
    let client = s
        .app
        .send(
            Method::GET,
            &format!("/accounts/{}/clients", s.owner_id),
            Some(&s.token),
            None,
            None,
        )
        .await
        .json();
    let acme = client
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == s.acme)
        .unwrap();
    assert!(acme["invoice_count"].as_i64().unwrap() >= 1);

    // Deleting a note lowers the count.
    let deleted = s
        .app
        .send(
            Method::DELETE,
            &s.path(&format!("/{third}")),
            Some(&s.token),
            None,
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert_eq!(counts(&s, "taxes").await, vec![(iva_id, 2), (unused_id, 0)]);
    assert_eq!(
        counts(&s, "withholdings").await,
        vec![(islr_id, 1), (never_id, 0)]
    );

    // The answer of an update carries the count too.
    let updated = s
        .app
        .send(
            Method::PUT,
            &format!("/accounts/{}/taxes/{iva_id}", s.owner_id),
            Some(&s.token),
            None,
            Some(json!({ "name": "IVA 16", "rate": 16.0, "is_default": false, "active": true })),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    assert_eq!(updated.json()["invoice_count"], 2);
    let updated = s
        .app
        .send(
            Method::PUT,
            &format!("/accounts/{}/withholdings/{islr_id}", s.owner_id),
            Some(&s.token),
            None,
            Some(json!({ "name": "ISLR 3", "rate": 3.0, "base": "subtotal", "active": true })),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json());
    assert_eq!(updated.json()["invoice_count"], 1);
    s.finish().await;
}

#[tokio::test]
async fn the_summary_refuses_a_today_that_is_not_a_day() {
    let Some(s) = seed().await else { return };
    for today in ["2026-02-30", "2026-12-12T10:00", "abc"] {
        let reply = s
            .get(&format!("/summary?display_currency=USD&today={today}"))
            .await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{today}");
        assert_eq!(reply.code(), "request.invalid_query", "{today}");
    }
    s.finish().await;
}

#[tokio::test]
async fn another_account_never_leaks_into_a_page_or_a_summary() {
    let Some(s) = seed().await else { return };
    let before_page = s.get_ok("/page?page_size=100").await;
    let before_received = s.get_ok("/page?direction=received").await;
    let before_summary = summary(&s, "USD", "2026-12-12").await;
    let before_taxes = counts(&s, "taxes").await;

    // A second owner with a client, a tax and notes that use it.
    let (other_id, other_token) = s.app.user(&s.admin_token, "other").await;
    let post = |path: String, body: Value| {
        let (s, token) = (&s, other_token.clone());
        async move {
            let reply = s
                .app
                .send(Method::POST, &path, Some(&token), None, Some(body))
                .await;
            assert_eq!(reply.status, StatusCode::CREATED, "{:?}", reply.json());
            reply.json()
        }
    };
    let client = post(
        format!("/accounts/{other_id}/clients"),
        json!({ "name": "Zzz Other", "document_type": "RIF", "document_number": "J-999",
                "email": "", "phone": "", "address": "", "city": "" }),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let other_tax = post(
        format!("/accounts/{other_id}/taxes"),
        json!({ "name": "Other tax", "rate": 9.0 }),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let mut other_ids = Vec::new();
    for (day, direction) in [("2026-12-10", "issued"), ("2026-12-11", "received")] {
        let mut body = note(
            day,
            client,
            "USD",
            "$",
            1.0,
            "USD",
            json!([line("Secret", 1.0, 99999.0)]),
            json!([{ "tax_id": other_tax, "name": "Other tax", "rate": 9.0 }]),
            json!([]),
        );
        body["direction"] = json!(direction);
        body["supplier_reference"] = json!("OTHER-1");
        other_ids.push(
            post(format!("/accounts/{other_id}/invoices"), body).await["id"]
                .as_i64()
                .unwrap(),
        );
    }

    // The first owner's figures are exactly what they were.
    assert_eq!(s.get_ok("/page?page_size=100").await, before_page);
    assert_eq!(s.get_ok("/page?direction=received").await, before_received);
    assert_eq!(summary(&s, "USD", "2026-12-12").await, before_summary);
    assert_eq!(counts(&s, "taxes").await, before_taxes);
    let answer = s.get_ok("/page?page_size=100").await;
    let seen = serde_json::to_string(&answer).unwrap();
    for id in &other_ids {
        assert!(!answer["ids"].as_array().unwrap().iter().any(|i| i == id));
    }
    assert!(!seen.contains("Secret") && !seen.contains("Zzz Other"));
    let summary_text = serde_json::to_string(&summary(&s, "USD", "2026-12-12").await).unwrap();
    assert!(!summary_text.contains("Secret") && !summary_text.contains("Zzz Other"));
    s.finish().await;
}

#[tokio::test]
async fn the_same_tax_twice_on_a_note_counts_the_note_once() {
    let Some(s) = seed().await else { return };
    let iva = catalog(&s, "taxes", json!({ "name": "Twice", "rate": 5.0 })).await["id"]
        .as_i64()
        .unwrap();
    s.post(note(
        "2026-12-02",
        s.acme,
        "USD",
        "$",
        1.0,
        "USD",
        json!([line("x", 1.0, 10.0)]),
        json!([
            { "tax_id": iva, "name": "Twice", "rate": 5.0 },
            { "tax_id": iva, "name": "Twice again", "rate": 5.0 }
        ]),
        json!([]),
    ))
    .await;
    assert_eq!(counts(&s, "taxes").await, vec![(iva, 1)]);
    s.finish().await;
}
