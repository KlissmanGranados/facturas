//! Characterization of `GET /accounts/{id}/invoices`: the full JSON answer
//! for every filter the endpoint has, recorded before the shared query code
//! was touched for the paged list and the summary. Not to be changed.

use axum::http::StatusCode;
use serde_json::Value;

use crate::invoice_fixture::{Seeded, seed};
use crate::invoice_list_golden::{ISSUED, RECEIVED};

/// The elements of the recorded answer with these ids, in this order.
fn recorded(answer: &str, ids: &[i64]) -> Value {
    let all: Vec<Value> = serde_json::from_str(answer).unwrap();
    Value::Array(
        ids.iter()
            .map(|id| {
                all.iter()
                    .find(|invoice| invoice["id"] == *id)
                    .unwrap_or_else(|| panic!("no recorded note {id}"))
                    .clone()
            })
            .collect(),
    )
}

async fn expect(s: &Seeded, query: &str, golden: &str, ids: &[i64]) {
    assert_eq!(
        s.get_ok(query).await,
        recorded(golden, ids),
        "GET invoices{query}"
    );
}

#[tokio::test]
async fn the_unfiltered_list_is_the_recorded_answer_in_full() {
    let Some(s) = seed().await else { return };
    let issued: Value = serde_json::from_str(ISSUED).unwrap();
    let received: Value = serde_json::from_str(RECEIVED).unwrap();
    assert_eq!(s.get_ok("").await, issued);
    assert_eq!(s.get_ok("?direction=issued").await, issued);
    assert_eq!(s.get_ok("?direction=received").await, received);
    s.finish().await;
}

#[tokio::test]
async fn each_filter_of_the_list_answers_the_recorded_elements_in_the_recorded_order() {
    let Some(s) = seed().await else { return };
    expect(&s, "?number=NF", ISSUED, &[7]).await;
    expect(&s, "?number=00000", ISSUED, &[7, 6, 5, 4, 3, 2, 1]).await;
    expect(&s, "?number=000003", ISSUED, &[3]).await;
    expect(&s, "?direction=received&number=B-2", RECEIVED, &[9]).await;
    expect(&s, "?direction=received&number=000", RECEIVED, &[10, 9, 8]).await;
    expect(&s, "?client_document=v98765", ISSUED, &[6, 4, 2]).await;
    expect(&s, "?client_document=J-123", ISSUED, &[7, 5, 3, 1]).await;
    expect(
        &s,
        "?direction=received&client_document=j555",
        RECEIVED,
        &[10, 9, 8],
    )
    .await;
    expect(&s, "?date_from=2026-02-10", ISSUED, &[7, 6, 5, 4, 3, 2]).await;
    expect(&s, "?date_to=2026-02-10", ISSUED, &[3, 2, 1]).await;
    expect(
        &s,
        "?date_from=2026-02-10&date_to=2026-02-10",
        ISSUED,
        &[3, 2],
    )
    .await;
    expect(
        &s,
        "?date_from=2026-03-01&date_to=2026-11-30",
        ISSUED,
        &[5, 4],
    )
    .await;
    expect(
        &s,
        "?direction=received&date_from=2026-12-01",
        RECEIVED,
        &[10, 9],
    )
    .await;
    expect(
        &s,
        "?client_document=v98765&date_from=2026-03-01",
        ISSUED,
        &[6, 4],
    )
    .await;
    expect(
        &s,
        "?number=0000&client_document=j123",
        ISSUED,
        &[7, 5, 3, 1],
    )
    .await;
    expect(&s, "?number=NOPE", ISSUED, &[]).await;
    s.finish().await;
}

#[tokio::test]
async fn the_list_refuses_the_filters_it_always_refused() {
    let Some(s) = seed().await else { return };
    let code = |tail: &'static str| {
        let s = &s;
        async move {
            let reply = s.get(tail).await;
            (reply.status, reply.code())
        }
    };
    assert_eq!(
        code("?date_from=nope").await,
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            "invoice.filter_date_from_invalid".into()
        )
    );
    assert_eq!(
        code("?date_to=2026-13-01").await,
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            "invoice.filter_date_to_invalid".into()
        )
    );
    assert_eq!(
        code("?date_from=2026-03-01&date_to=2026-01-01").await,
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            "invoice.filter_date_range_invalid".into()
        )
    );
    assert_eq!(
        code("?direction=sideways").await,
        (StatusCode::BAD_REQUEST, "request.invalid_query".into())
    );
    s.finish().await;
}
