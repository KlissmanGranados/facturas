//! The Binance account adapter against a local axum stub: request signing,
//! the mapping of each endpoint, the read-only check and the error paths.
//! Nothing here touches the network.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::IntoResponse;
use chrono::{DateTime, TimeZone, Utc};
use facturas_backend::application::ports::BinanceAccountClient;
use facturas_backend::domain::binance::{
    BinanceError, BinanceKey, BinanceMovement, BinanceMovementKind,
};
use facturas_backend::infrastructure::binance::{HttpBinanceClient, sign};
use serde_json::json;

const API_KEY: &str = "AKEY-visible-nowhere-1234";
const API_SECRET: &str = "ASECRET-visible-nowhere-5678";

type Reply = (u16, String, Vec<(&'static str, String)>);
type Seen = Arc<Mutex<Vec<(String, String, Option<String>)>>>;
type Handler = dyn Fn(&str, &HashMap<String, String>, usize) -> Reply + Send + Sync;

#[derive(Clone)]
struct Shared {
    handler: Arc<Handler>,
    /// (path, raw query, X-MBX-APIKEY) of every request.
    seen: Seen,
}

struct Stub {
    url: String,
    seen: Seen,
}

impl Stub {
    async fn serve(
        handler: impl Fn(&str, &HashMap<String, String>, usize) -> Reply + Send + Sync + 'static,
    ) -> Self {
        async fn answer(
            State(shared): State<Shared>,
            uri: Uri,
            headers: HeaderMap,
            Query(query): Query<HashMap<String, String>>,
        ) -> impl IntoResponse {
            let nth = {
                let mut seen = shared.seen.lock().unwrap();
                seen.push((
                    uri.path().to_string(),
                    uri.query().unwrap_or_default().to_string(),
                    headers
                        .get("X-MBX-APIKEY")
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_string),
                ));
                seen.iter().filter(|(path, ..)| path == uri.path()).count()
            };
            let (status, body, extra) = (shared.handler)(uri.path(), &query, nth);
            let mut response = (StatusCode::from_u16(status).unwrap(), body).into_response();
            for (name, value) in extra {
                response.headers_mut().insert(name, value.parse().unwrap());
            }
            response
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let app = Router::new().fallback(answer).with_state(Shared {
            handler: Arc::new(handler),
            seen: seen.clone(),
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { url, seen }
    }

    fn client(&self) -> HttpBinanceClient {
        HttpBinanceClient::new(&self.url, Duration::from_secs(2))
            .unwrap()
            .with_backoff(Duration::from_millis(5))
    }

    fn requests(&self) -> Vec<(String, String, Option<String>)> {
        self.seen.lock().unwrap().clone()
    }

    fn count(&self, path: &str) -> usize {
        self.requests().iter().filter(|(p, ..)| p == path).count()
    }
}

fn key() -> BinanceKey {
    BinanceKey {
        api_key: API_KEY.into(),
        api_secret: API_SECRET.into(),
    }
}

fn ok(body: serde_json::Value) -> Reply {
    (200, body.to_string(), Vec::new())
}

fn read_only_body() -> serde_json::Value {
    json!({"enableReading": true, "enableWithdrawals": false, "enableInternalTransfer": false,
        "permitsUniversalTransfer": false, "enableSpotAndMarginTrading": false,
        "enableMargin": false, "enableFutures": false})
}

fn at(day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, day, 0, 0, 0).unwrap()
}

const RESTRICTIONS: &str = "/sapi/v1/account/apiRestrictions";
const DEPOSITS: &str = "/sapi/v1/capital/deposit/hisrec";
const WITHDRAWALS: &str = "/sapi/v1/capital/withdraw/history";
const PAY: &str = "/sapi/v1/pay/transactions";
const C2C: &str = "/sapi/v1/c2c/orderMatch/listUserOrderHistory";

#[test]
fn the_signature_matches_the_binance_documentation_vector() {
    let secret = "NhqPtmdSJYdKjVHjA7PZj4Mge3R5YNiP1e3UZjInClVN65XAbvqqM6A7H5fATj0j";
    let query = "symbol=LTCBTC&side=BUY&type=LIMIT&timeInForce=GTC&quantity=1&price=0.1&recvWindow=5000&timestamp=1499827319559";
    assert_eq!(
        sign(secret, query),
        "c8db56825ae71d6d79447849e617115f4a920fa2acdcab2b053c4b2838bd6b71"
    );
}

#[tokio::test]
async fn every_request_is_signed_and_carries_the_key_header() {
    let stub = Stub::serve(|_, _, _| ok(json!({"enableReading": true}))).await;
    stub.client().api_restrictions(&key()).await.unwrap();
    let requests = stub.requests();
    let (path, query, header) = &requests[0];
    assert_eq!(path, RESTRICTIONS);
    assert_eq!(header.as_deref(), Some(API_KEY));
    let (signed, signature) = query.rsplit_once("&signature=").unwrap();
    assert_eq!(signature, sign(API_SECRET, signed));
    assert!(signed.contains("recvWindow=10000"));
    assert!(signed.contains("timestamp="));
    assert!(!query.contains(API_SECRET) && !query.contains(API_KEY));
}

#[tokio::test]
async fn a_key_with_withdrawals_or_trading_enabled_is_reported_with_each_permission() {
    let stub = Stub::serve(|_, _, _| {
        ok(
            json!({"enableReading": true, "enableWithdrawals": true, "enableFutures": true,
            "enableSpotAndMarginTrading": true, "enableInternalTransfer": true,
            "permitsUniversalTransfer": true, "enableMargin": true}),
        )
    })
    .await;
    let restrictions = stub.client().api_restrictions(&key()).await.unwrap();
    assert!(!restrictions.is_read_only());
    assert_eq!(restrictions.violations().len(), 6);
}

#[tokio::test]
async fn a_read_only_key_is_accepted() {
    let stub = Stub::serve(|_, _, _| {
        ok(
            json!({"ipRestrict": true, "enableReading": true, "enableWithdrawals": false,
            "enableInternalTransfer": false, "permitsUniversalTransfer": false,
            "enableSpotAndMarginTrading": false, "enableMargin": false, "enableFutures": false}),
        )
    })
    .await;
    assert!(
        stub.client()
            .api_restrictions(&key())
            .await
            .unwrap()
            .is_read_only()
    );
}

#[tokio::test]
async fn a_missing_null_or_non_boolean_permission_flag_counts_as_enabled() {
    let all_off = json!({"enableWithdrawals": false, "enableInternalTransfer": false,
        "permitsUniversalTransfer": false, "enableSpotAndMarginTrading": false,
        "enableMargin": false, "enableFutures": false});
    for (flag, replacement) in [
        ("enableWithdrawals", None),
        ("enableFutures", Some(json!(null))),
        ("enableMargin", Some(json!("false"))),
        ("permitsUniversalTransfer", Some(json!(0))),
    ] {
        let mut body = all_off.clone();
        match replacement {
            None => {
                body.as_object_mut().unwrap().remove(flag);
            }
            Some(value) => body[flag] = value,
        }
        let stub = Stub::serve(move |_, _, _| ok(body.clone())).await;
        let restrictions = stub.client().api_restrictions(&key()).await.unwrap();
        assert!(!restrictions.is_read_only(), "{flag}");
        assert_eq!(restrictions.violations(), vec![flag], "{flag}");
    }
}

#[tokio::test]
async fn a_401_or_code_2015_means_the_key_is_invalid() {
    for (status, body) in [
        (
            401,
            json!({"code": -2015, "msg": "Invalid API-key, IP, or permissions for action."}),
        ),
        (401, json!({})),
        (400, json!({"code": -2015, "msg": "Invalid API-key"})),
        (
            400,
            json!({"code": -2014, "msg": "API-key format invalid."}),
        ),
    ] {
        let stub = Stub::serve(move |_, _, _| (status, body.to_string(), Vec::new())).await;
        assert_eq!(
            stub.client().api_restrictions(&key()).await.unwrap_err(),
            BinanceError::KeyInvalid,
            "{status}"
        );
    }
}

#[tokio::test]
async fn server_errors_and_unreadable_bodies_are_unavailable_or_malformed() {
    let stub = Stub::serve(|_, _, _| (503, "down".into(), Vec::new())).await;
    assert!(matches!(
        stub.client().api_restrictions(&key()).await.unwrap_err(),
        BinanceError::Unavailable(_)
    ));
    let stub = Stub::serve(|_, _, _| (200, "<html>".into(), Vec::new())).await;
    assert!(matches!(
        stub.client().api_restrictions(&key()).await.unwrap_err(),
        BinanceError::Malformed(_)
    ));
    let unreachable =
        HttpBinanceClient::new("http://127.0.0.1:1", Duration::from_millis(500)).unwrap();
    assert!(matches!(
        unreachable.api_restrictions(&key()).await.unwrap_err(),
        BinanceError::Unavailable(_)
    ));
}

#[tokio::test]
async fn a_429_is_retried_with_backoff_and_a_418_never_is() {
    let stub = Stub::serve(|_, _, nth| {
        if nth < 3 {
            (429, "{}".into(), vec![("retry-after", "0".into())])
        } else {
            ok(read_only_body())
        }
    })
    .await;
    assert!(
        stub.client()
            .api_restrictions(&key())
            .await
            .unwrap()
            .is_read_only()
    );
    assert_eq!(stub.count(RESTRICTIONS), 3);

    let stub = Stub::serve(|_, _, _| (429, "{}".into(), Vec::new())).await;
    assert!(matches!(
        stub.client().api_restrictions(&key()).await.unwrap_err(),
        BinanceError::Unavailable(_)
    ));
    assert_eq!(stub.count(RESTRICTIONS), 4, "first try plus three retries");

    let stub = Stub::serve(|_, _, _| (418, "{}".into(), Vec::new())).await;
    assert!(matches!(
        stub.client().api_restrictions(&key()).await.unwrap_err(),
        BinanceError::Unavailable(_)
    ));
    assert_eq!(stub.count(RESTRICTIONS), 1);
}

#[tokio::test]
async fn errors_never_contain_the_key_the_secret_or_the_signature() {
    let stub = Stub::serve(|_, _, _| (500, "boom".into(), Vec::new())).await;
    let error = stub.client().api_restrictions(&key()).await.unwrap_err();
    let signature = stub.requests()[0]
        .1
        .rsplit_once("&signature=")
        .unwrap()
        .1
        .to_string();
    for text in [error.to_string(), format!("{error:?}")] {
        for secret in [API_KEY, API_SECRET, signature.as_str()] {
            assert!(!text.contains(secret), "{text}");
        }
    }
    let unreachable =
        HttpBinanceClient::new("http://127.0.0.1:1", Duration::from_millis(500)).unwrap();
    let text = unreachable
        .api_restrictions(&key())
        .await
        .unwrap_err()
        .to_string();
    assert!(
        !text.contains(API_SECRET) && !text.contains("signature") && !text.contains("127.0.0.1")
    );
}

fn route(path: &str, query: &HashMap<String, String>) -> Reply {
    match path {
        DEPOSITS => ok(json!([
            {"id": "d1", "amount": "100.00000000", "coin": "USDT", "network": "TRX", "status": 1,
             "txId": "0xabc", "insertTime": 1767225600000_i64},
            {"id": "d2", "amount": "5.5", "coin": "USDT", "status": 1, "txId": "",
             "insertTime": 1767229200000_i64},
            {"id": "d3", "amount": "9", "coin": "USDT", "status": 0, "txId": "0xpending",
             "insertTime": 1767225600000_i64},
            {"id": "d4", "amount": "1", "coin": "BTC", "status": 1, "txId": "0xbtc",
             "insertTime": 1767225600000_i64}
        ])),
        WITHDRAWALS => ok(json!([
            {"id": "w1", "amount": "8.91000000", "transactionFee": "0.09000000", "coin": "USDT",
             "status": 6, "txId": "0xw", "applyTime": "2026-01-02 09:00:00",
             "completeTime": "2026-01-02 10:30:00"},
            {"id": "w2", "amount": "4", "transactionFee": "1", "coin": "USDT", "status": 4,
             "applyTime": "2026-01-02 09:00:00"},
            {"id": "w3", "amount": "4", "coin": "ETH", "status": 6,
             "applyTime": "2026-01-02 09:00:00"}
        ])),
        PAY => ok(
            json!({"code": "000000", "message": "success", "success": true, "data": [
                {"orderId": "po1", "transactionId": "pt1", "amount": "-12.50000000",
                 "currency": "USDT", "transactionTime": 1767312000000_i64},
                {"transactionId": "pt2", "amount": "30", "currency": "USDT",
                 "transactionTime": 1767315600000_i64},
                {"orderId": "po3", "amount": "99", "currency": "BNB",
                 "transactionTime": 1767312000000_i64}
            ]}),
        ),
        C2C => {
            let sell = query.get("tradeType").map(String::as_str) == Some("SELL");
            let (orders, trade) = if sell {
                (
                    json!([
                        {"orderNumber": "s1", "tradeType": "SELL", "asset": "USDT", "fiat": "VES",
                         "amount": "100.00000000", "unitPrice": "1084.5", "totalPrice": "108450",
                         "orderStatus": "COMPLETED", "createTime": 1767398400000_i64},
                        {"orderNumber": "s2", "tradeType": "SELL", "asset": "USDT", "fiat": "VES",
                         "amount": "10", "unitPrice": "1000", "orderStatus": "CANCELLED",
                         "createTime": 1767398400000_i64}
                    ]),
                    "SELL",
                )
            } else {
                (
                    json!([
                        {"orderNumber": "b1", "tradeType": "BUY", "asset": "USDT", "fiat": "VES",
                         "amount": "50", "unitPrice": "1090.00", "orderStatus": "COMPLETED",
                         "createTime": 1767402000000_i64},
                        {"orderNumber": "b2", "tradeType": "BUY", "asset": "BTC", "fiat": "VES",
                         "amount": "1", "unitPrice": "1", "orderStatus": "COMPLETED",
                         "createTime": 1767402000000_i64}
                    ]),
                    "BUY",
                )
            };
            let _ = trade;
            ok(json!({"code": "000000", "message": "success", "success": true, "data": orders}))
        }
        _ => (404, "{}".into(), Vec::new()),
    }
}

fn find<'a>(movements: &'a [BinanceMovement], reference: &str) -> &'a BinanceMovement {
    movements
        .iter()
        .find(|movement| movement.reference == reference)
        .unwrap_or_else(|| panic!("no movement {reference}: {movements:?}"))
}

#[tokio::test]
async fn each_endpoint_maps_sign_reference_and_filters() {
    let stub = Stub::serve(|path, query, _| route(path, query)).await;
    let movements = stub
        .client()
        .usdt_movements(&key(), at(1), at(10))
        .await
        .unwrap();

    // Deposits: success + USDT only; txId, falling back to id; credits.
    let d1 = find(&movements, "0xabc");
    assert_eq!(
        (d1.kind, d1.amount_cents),
        (BinanceMovementKind::Deposit, 10_000)
    );
    assert_eq!(d1.booked_at, at(1));
    assert_eq!(find(&movements, "d2").amount_cents, 550);
    assert!(
        movements
            .iter()
            .all(|m| !["0xpending", "0xbtc", "d3", "d4"].contains(&m.reference.as_str()))
    );

    // Withdrawals: completed + USDT only; one debit of amount plus fee.
    let w1 = find(&movements, "w1");
    assert_eq!(
        (w1.kind, w1.amount_cents),
        (BinanceMovementKind::Withdrawal, -900)
    );
    assert_eq!(
        w1.booked_at,
        Utc.with_ymd_and_hms(2026, 1, 2, 10, 30, 0).unwrap()
    );
    assert!(
        movements
            .iter()
            .all(|m| m.reference != "w2" && m.reference != "w3")
    );

    // Pay: USDT only; the sign follows the amount; orderId, else transactionId.
    let po1 = find(&movements, "po1");
    assert_eq!(
        (po1.kind, po1.amount_cents),
        (BinanceMovementKind::Pay, -1_250)
    );
    assert_eq!(find(&movements, "pt2").amount_cents, 3_000);
    assert!(movements.iter().all(|m| m.reference != "po3"));

    // P2P: completed + USDT only; BUY credits, SELL debits the USDT amount.
    let s1 = find(&movements, "s1");
    assert_eq!(
        (s1.kind, s1.amount_cents),
        (BinanceMovementKind::P2pSell, -10_000)
    );
    assert_eq!(s1.description, "P2P SELL 100 USDT @ 1084.50 VES");
    let b1 = find(&movements, "b1");
    assert_eq!(
        (b1.kind, b1.amount_cents),
        (BinanceMovementKind::P2pBuy, 5_000)
    );
    assert_eq!(b1.description, "P2P BUY 50 USDT @ 1090.00 VES");
    assert!(
        movements
            .iter()
            .all(|m| m.reference != "s2" && m.reference != "b2")
    );
    assert_eq!(movements.len(), 7);

    // Query parameters.
    let queries: HashMap<String, String> = stub
        .requests()
        .into_iter()
        .map(|(path, query, _)| (path, query))
        .collect();
    assert!(queries[DEPOSITS].contains("coin=USDT") && queries[DEPOSITS].contains("status=1"));
    assert!(
        queries[WITHDRAWALS].contains("coin=USDT") && queries[WITHDRAWALS].contains("status=6")
    );
    assert_eq!(stub.count(C2C), 2, "BUY and SELL");
}

#[tokio::test]
async fn long_windows_are_cut_and_pages_are_followed() {
    let stub = Stub::serve(|path, query, _| match path {
        DEPOSITS => {
            let offset: usize = query["offset"].parse().unwrap();
            let rows: Vec<_> = (offset..(offset + 2).min(5))
                .map(|n| {
                    json!({"id": format!("d{n}"), "amount": "1", "coin": "USDT", "status": 1,
                        "txId": format!("tx{n}"), "insertTime": 1767225600000_i64 + n as i64})
                })
                .collect();
            ok(json!(rows))
        }
        WITHDRAWALS => ok(json!([])),
        PAY | C2C => ok(json!({"code": "000000", "data": []})),
        _ => (404, "{}".into(), Vec::new()),
    })
    .await;
    // 100 days: two wallet windows (90 days) and four C2C windows (30 days).
    let from = Utc.with_ymd_and_hms(2025, 10, 1, 0, 0, 0).unwrap();
    let to = Utc.with_ymd_and_hms(2026, 1, 9, 0, 0, 0).unwrap();
    let movements = stub
        .client()
        .with_page_size(2)
        .usdt_movements(&key(), from, to)
        .await
        .unwrap();
    // Five rows per window, read in pages of two (2, 2, 1).
    assert_eq!(movements.len(), 10);
    assert_eq!(stub.count(DEPOSITS), 6);
    assert_eq!(stub.count(C2C), 8);
}
