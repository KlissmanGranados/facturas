use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use facturas_backend::application::exchange_rates::{ExchangeRateService, RATE_TTL_SECONDS};
use facturas_backend::application::ports::{Clock, RateProvider};
use facturas_backend::domain::error::ErrorCode;
use facturas_backend::domain::exchange_rate::{RateError, RateQuote};

struct FakeClock(Mutex<DateTime<Utc>>);

impl FakeClock {
    fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(
            Utc.with_ymd_and_hms(2026, 11, 25, 12, 0, 0).unwrap(),
        )))
    }

    fn advance(&self, seconds: i64) {
        *self.0.lock().unwrap() += chrono::Duration::seconds(seconds);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}

/// Counts its calls and answers with whatever it is told to.
struct CountingProvider {
    name: &'static str,
    calls: AtomicUsize,
    outcome: Mutex<Result<f64, RateError>>,
    delay: Duration,
}

impl CountingProvider {
    fn new(name: &'static str, rate: f64) -> Arc<Self> {
        Arc::new(Self {
            name,
            calls: AtomicUsize::new(0),
            outcome: Mutex::new(Ok(rate)),
            delay: Duration::ZERO,
        })
    }

    fn slow(name: &'static str, rate: f64) -> Arc<Self> {
        Arc::new(Self {
            name,
            calls: AtomicUsize::new(0),
            outcome: Mutex::new(Ok(rate)),
            delay: Duration::from_millis(150),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn answer(&self, outcome: Result<f64, RateError>) {
        *self.outcome.lock().unwrap() = outcome;
    }
}

#[async_trait]
impl RateProvider for CountingProvider {
    async fn fetch(&self, from: &str, to: &str) -> Result<RateQuote, RateError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(self.delay).await;
        let rate = (*self.outcome.lock().unwrap())?;
        Ok(RateQuote {
            from: from.to_string(),
            to: to.to_string(),
            rate,
            source: self.name.to_string(),
            source_url: format!("https://{}.example", self.name),
            // Deliberately wrong: the service stamps quotes with its own clock.
            fetched_at: Utc.with_ymd_and_hms(2000, 1, 1, 0, 0, 0).unwrap(),
        })
    }
}

struct Fixture {
    bcv: Arc<CountingProvider>,
    frankfurter: Arc<CountingProvider>,
    clock: Arc<FakeClock>,
    service: Arc<ExchangeRateService>,
}

fn fixture() -> Fixture {
    build(
        CountingProvider::new("bcv", 36.5),
        CountingProvider::new("frankfurter", 0.9),
    )
}

fn build(bcv: Arc<CountingProvider>, frankfurter: Arc<CountingProvider>) -> Fixture {
    let clock = FakeClock::new();
    let service = Arc::new(ExchangeRateService::new(
        bcv.clone(),
        frankfurter.clone(),
        clock.clone(),
    ));
    Fixture {
        bcv,
        frankfurter,
        clock,
        service,
    }
}

#[tokio::test]
async fn ves_pairs_go_to_the_bcv_and_others_to_frankfurter() {
    let f = fixture();
    let (_, bcv) = f.service.suggest("usd", "ves").await.unwrap();
    assert_eq!(bcv.unwrap().source, "bcv");
    let (_, other) = f.service.suggest("USD", "EUR").await.unwrap();
    assert_eq!(other.unwrap().source, "frankfurter");
    assert_eq!((f.bcv.calls(), f.frankfurter.calls()), (1, 1));
}

#[tokio::test]
async fn a_second_request_within_the_ttl_does_not_call_the_provider() {
    let f = fixture();
    let (_, first) = f.service.suggest("USD", "VES").await.unwrap();
    f.clock.advance(RATE_TTL_SECONDS - 1);
    let (_, second) = f.service.suggest("USD", "VES").await.unwrap();
    assert_eq!(f.bcv.calls(), 1);
    assert_eq!(first.unwrap(), second.unwrap());
}

#[tokio::test]
async fn the_cached_quote_keeps_its_source_and_timestamp() {
    let f = fixture();
    let fetched = f.clock.now();
    f.service.suggest("USD", "VES").await.unwrap().1.unwrap();
    f.clock.advance(120);
    let (_, cached) = f.service.suggest("USD", "VES").await.unwrap();
    let cached = cached.unwrap();
    assert_eq!(cached.fetched_at, fetched);
    assert_eq!(cached.source, "bcv");
}

#[tokio::test]
async fn after_the_ttl_the_rate_is_refreshed() {
    let f = fixture();
    f.service.suggest("USD", "VES").await.unwrap().1.unwrap();
    f.bcv.answer(Ok(40.0));
    f.clock.advance(RATE_TTL_SECONDS + 1);
    let (_, refreshed) = f.service.suggest("USD", "VES").await.unwrap();
    assert_eq!(f.bcv.calls(), 2);
    let refreshed = refreshed.unwrap();
    assert_eq!(refreshed.rate, 40.0);
    assert_eq!(refreshed.fetched_at, f.clock.now());
}

#[tokio::test]
async fn each_direction_and_pair_has_its_own_cache_entry() {
    let f = fixture();
    f.service.suggest("USD", "VES").await.unwrap().1.unwrap();
    f.service.suggest("VES", "USD").await.unwrap().1.unwrap();
    f.service.suggest("EUR", "VES").await.unwrap().1.unwrap();
    assert_eq!(f.bcv.calls(), 3);
}

#[tokio::test]
async fn a_failure_is_not_cached() {
    let f = fixture();
    f.bcv.answer(Err(RateError::SourceUnavailable));
    let (_, failed) = f.service.suggest("USD", "VES").await.unwrap();
    assert_eq!(failed.unwrap_err(), RateError::SourceUnavailable);
    f.bcv.answer(Ok(36.5));
    let (_, recovered) = f.service.suggest("USD", "VES").await.unwrap();
    assert_eq!(recovered.unwrap().rate, 36.5);
    assert_eq!(f.bcv.calls(), 2);
}

#[tokio::test]
async fn an_expired_value_is_never_returned_when_the_refresh_fails() {
    let f = fixture();
    f.service.suggest("USD", "VES").await.unwrap().1.unwrap();
    f.bcv.answer(Err(RateError::SourceUnavailable));
    f.clock.advance(RATE_TTL_SECONDS + 1);
    let (_, outcome) = f.service.suggest("USD", "VES").await.unwrap();
    assert_eq!(outcome.unwrap_err(), RateError::SourceUnavailable);
    // Nor does it come back on the next try.
    let (_, again) = f.service.suggest("USD", "VES").await.unwrap();
    assert!(again.is_err());
}

#[tokio::test]
async fn an_unsupported_pair_is_reported_as_such() {
    let f = fixture();
    f.frankfurter.answer(Err(RateError::UnsupportedPair));
    let (pair, outcome) = f.service.suggest("usd", "zzz").await.unwrap();
    assert_eq!((pair.from(), pair.to()), ("USD", "ZZZ"));
    assert_eq!(outcome.unwrap_err(), RateError::UnsupportedPair);
}

#[tokio::test]
async fn concurrent_requests_for_one_key_share_one_fetch() {
    let f = build(
        CountingProvider::slow("bcv", 36.5),
        CountingProvider::new("frankfurter", 0.9),
    );
    let (a, b) = tokio::join!(
        f.service.suggest("USD", "VES"),
        f.service.suggest("USD", "VES")
    );
    assert_eq!(a.unwrap().1.unwrap().rate, 36.5);
    assert_eq!(b.unwrap().1.unwrap().rate, 36.5);
    assert_eq!(f.bcv.calls(), 1);
}

#[tokio::test]
async fn invalid_codes_are_rejected_without_calling_a_provider() {
    let f = fixture();
    let bad = f.service.suggest("US", "VES").await.unwrap_err();
    assert_eq!(bad.code, ErrorCode::ExchangeRateCurrencyInvalid);
    let same = f.service.suggest("ves", "VES").await.unwrap_err();
    assert_eq!(same.code, ErrorCode::ExchangeRateSameCurrency);
    assert_eq!((f.bcv.calls(), f.frankfurter.calls()), (0, 0));
}
