use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::response::IntoResponse;
use facturas_backend::application::ports::RateProvider;
use facturas_backend::domain::exchange_rate::RateError;
use facturas_backend::infrastructure::exchange_rates::bcv::{parse_amount, parse_rate};
use facturas_backend::infrastructure::exchange_rates::frankfurter::parse_latest;
use facturas_backend::infrastructure::exchange_rates::{BcvRateProvider, FrankfurterRateProvider};

const BCV_FIXTURE: &str = include_str!("../fixtures/bcv.html");
const TIMEOUT: Duration = Duration::from_millis(300);

/// A local HTTP server that answers every request the same way.
struct Stub {
    url: String,
    hits: Arc<AtomicUsize>,
    last_uri: Arc<Mutex<String>>,
}

impl Stub {
    async fn serve(status: u16, body: &str, delay: Duration) -> Self {
        #[derive(Clone)]
        struct Reply {
            status: u16,
            body: String,
            delay: Duration,
            hits: Arc<AtomicUsize>,
            last_uri: Arc<Mutex<String>>,
        }
        async fn answer(State(reply): State<Reply>, uri: Uri) -> impl IntoResponse {
            reply.hits.fetch_add(1, Ordering::SeqCst);
            *reply.last_uri.lock().unwrap() = uri.to_string();
            tokio::time::sleep(reply.delay).await;
            (StatusCode::from_u16(reply.status).unwrap(), reply.body)
        }
        let hits = Arc::new(AtomicUsize::new(0));
        let last_uri = Arc::new(Mutex::new(String::new()));
        let app = Router::new().fallback(answer).with_state(Reply {
            status,
            body: body.to_string(),
            delay,
            hits: hits.clone(),
            last_uri: last_uri.clone(),
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            url,
            hits,
            last_uri,
        }
    }

    async fn ok(body: &str) -> Self {
        Self::serve(200, body, Duration::ZERO).await
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
}

fn bcv(stub: &Stub) -> BcvRateProvider {
    BcvRateProvider::new(&stub.url, TIMEOUT).unwrap()
}

fn frankfurter(stub: &Stub) -> FrankfurterRateProvider {
    FrankfurterRateProvider::new(&stub.url, TIMEOUT).unwrap()
}

#[test]
fn bcv_amounts_use_a_decimal_comma() {
    assert_eq!(parse_amount("36,50120000"), Some(36.5012));
    assert_eq!(parse_amount(" 922,5637 "), Some(922.5637));
    assert_eq!(parse_amount("1.012,21844036"), Some(1012.21844036));
    assert_eq!(parse_amount("36"), Some(36.0));
}

#[test]
fn bcv_amounts_that_are_not_positive_numbers_are_rejected() {
    for bad in [
        "",
        "n/d",
        "0",
        "0,00000000",
        "-5,2",
        "NaN",
        "inf",
        "1,2,3",
        "abc,de",
    ] {
        assert_eq!(parse_amount(bad), None, "{bad:?}");
    }
}

#[test]
fn every_published_currency_is_read_from_its_container() {
    let expected = [
        ("USD", 922.5637),
        ("EUR", 1012.21844036),
        ("CNY", 138.4503189),
        ("RUB", 11.23538982),
        ("TRY", 18.22441646),
    ];
    for (code, rate) in expected {
        assert_eq!(parse_rate(BCV_FIXTURE, code), Some(rate), "{code}");
    }
    assert_eq!(parse_rate(BCV_FIXTURE, "JPY"), None);
}

#[test]
fn a_missing_or_empty_container_is_not_a_rate() {
    let without_usd = BCV_FIXTURE.replace("id=\"dolar\"", "id=\"other\"");
    assert_eq!(parse_rate(&without_usd, "USD"), None);
    let empty = r#"<div id="dolar"><strong></strong></div>"#;
    assert_eq!(parse_rate(empty, "USD"), None);
    let zero = r#"<div id="dolar"><strong>0,00000000</strong></div>"#;
    assert_eq!(parse_rate(zero, "USD"), None);
    assert_eq!(
        parse_rate("<html><body>maintenance</body></html>", "USD"),
        None
    );
}

#[tokio::test]
async fn bcv_returns_the_published_value_for_foreign_to_ves() {
    let stub = Stub::ok(BCV_FIXTURE).await;
    let quote = bcv(&stub).fetch("USD", "VES").await.unwrap();
    assert_eq!((quote.from.as_str(), quote.to.as_str()), ("USD", "VES"));
    assert_eq!(quote.rate, 922.5637);
    assert_eq!(quote.source, "BCV");
    assert_eq!(quote.source_url, stub.url);
}

#[tokio::test]
async fn bcv_inverts_the_value_for_ves_to_foreign() {
    let stub = Stub::ok(BCV_FIXTURE).await;
    let quote = bcv(&stub).fetch("VES", "EUR").await.unwrap();
    assert_eq!(quote.rate, 0.000987929048);
    assert_eq!((quote.from.as_str(), quote.to.as_str()), ("VES", "EUR"));
}

#[tokio::test]
async fn bcv_pairs_it_does_not_publish_are_unsupported_without_a_request() {
    let stub = Stub::ok(BCV_FIXTURE).await;
    let provider = bcv(&stub);
    assert_eq!(
        provider.fetch("VES", "JPY").await.unwrap_err(),
        RateError::UnsupportedPair
    );
    assert_eq!(
        provider.fetch("JPY", "VES").await.unwrap_err(),
        RateError::UnsupportedPair
    );
    assert_eq!(
        provider.fetch("USD", "EUR").await.unwrap_err(),
        RateError::UnsupportedPair
    );
    assert_eq!(stub.hits(), 0);
}

#[tokio::test]
async fn bcv_failures_are_source_unavailable() {
    let unexpected = Stub::ok("<html><body><h1>Sitio en mantenimiento</h1></body></html>").await;
    let server_error = Stub::serve(500, "boom", Duration::ZERO).await;
    let blocked = Stub::serve(403, "forbidden", Duration::ZERO).await;
    let slow = Stub::serve(200, BCV_FIXTURE, Duration::from_secs(2)).await;
    let garbage = Stub::ok(&BCV_FIXTURE.replace("922,56370000", "n/d")).await;
    let refused = {
        // A port nothing listens on.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        BcvRateProvider::new(&url, TIMEOUT).unwrap()
    };
    for (name, provider) in [
        ("unexpected html", bcv(&unexpected)),
        ("http 500", bcv(&server_error)),
        ("http 403", bcv(&blocked)),
        ("timeout", bcv(&slow)),
        ("garbage value", bcv(&garbage)),
        ("connection refused", refused),
    ] {
        assert_eq!(
            provider.fetch("USD", "VES").await.unwrap_err(),
            RateError::SourceUnavailable,
            "{name}"
        );
    }
}

#[test]
fn frankfurter_reads_the_requested_currency() {
    let body = br#"{"amount":1.0,"base":"USD","date":"2026-11-25","rates":{"EUR":0.91449}}"#;
    assert_eq!(parse_latest(body, "EUR"), Some(0.91449));
    assert_eq!(parse_latest(body, "GBP"), None);
    assert_eq!(parse_latest(br#"{"rates":{"EUR":0}}"#, "EUR"), None);
    assert_eq!(parse_latest(br#"{"rates":{"EUR":-1.5}}"#, "EUR"), None);
    assert_eq!(parse_latest(b"<html>", "EUR"), None);
}

#[tokio::test]
async fn frankfurter_returns_the_rate_for_the_pair() {
    let stub =
        Stub::ok(r#"{"amount":1.0,"base":"USD","date":"2026-11-25","rates":{"EUR":0.91449}}"#)
            .await;
    let quote = frankfurter(&stub).fetch("USD", "EUR").await.unwrap();
    assert_eq!(quote.rate, 0.91449);
    assert_eq!((quote.from.as_str(), quote.to.as_str()), ("USD", "EUR"));
    assert_eq!(quote.source, "Frankfurter (ECB)");
    assert!(quote.source_url.starts_with("https://"));
    assert_eq!(*stub.last_uri.lock().unwrap(), "/latest?from=USD&to=EUR");
}

#[tokio::test]
async fn frankfurter_unknown_currencies_are_unsupported() {
    let stub = Stub::serve(404, r#"{"message":"not found"}"#, Duration::ZERO).await;
    assert_eq!(
        frankfurter(&stub).fetch("USD", "ZZZ").await.unwrap_err(),
        RateError::UnsupportedPair
    );
}

#[tokio::test]
async fn frankfurter_failures_are_source_unavailable() {
    let server_error = Stub::serve(500, "boom", Duration::ZERO).await;
    let html = Stub::ok("<html>Bad gateway</html>").await;
    let missing = Stub::ok(r#"{"rates":{}}"#).await;
    let slow = Stub::serve(200, r#"{"rates":{"EUR":0.9}}"#, Duration::from_secs(2)).await;
    for (name, stub) in [
        ("http 500", &server_error),
        ("unexpected html", &html),
        ("rate missing", &missing),
        ("timeout", &slow),
    ] {
        assert_eq!(
            frankfurter(stub).fetch("USD", "EUR").await.unwrap_err(),
            RateError::SourceUnavailable,
            "{name}"
        );
    }
}
