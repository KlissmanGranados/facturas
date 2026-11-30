use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use facturas_backend::application::exchange_rates::{
    ExchangeRateService, RefreshSummary, STALE_AFTER_SECONDS,
};
use facturas_backend::application::ports::{Clock, ExchangeRateRepository, RateProvider};
use facturas_backend::domain::error::{DomainResult, ErrorCode};
use facturas_backend::domain::exchange_rate::{CurrencyPair, RateError, RateQuote, RateSource};

struct FakeClock(Mutex<DateTime<Utc>>);

impl FakeClock {
    fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(
            Utc.with_ymd_and_hms(2026, 11, 25, 12, 0, 0).unwrap(),
        )))
    }

    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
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
}

impl CountingProvider {
    fn new(name: &'static str, rate: f64) -> Arc<Self> {
        Arc::new(Self {
            name,
            calls: AtomicUsize::new(0),
            outcome: Mutex::new(Ok(rate)),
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

/// An in-memory rate history that can be told to fail on insert.
#[derive(Default)]
struct MemoryRates {
    rows: Mutex<Vec<(RateSource, RateQuote)>>,
    fail_inserts: Mutex<bool>,
}

impl MemoryRates {
    fn count(&self) -> usize {
        self.rows.lock().unwrap().len()
    }

    fn seed(&self, source: RateSource, from: &str, to: &str, rate: f64, fetched_at: DateTime<Utc>) {
        self.rows.lock().unwrap().push((
            source,
            RateQuote {
                from: from.to_string(),
                to: to.to_string(),
                rate,
                source: source.display_name().to_string(),
                source_url: "https://seed.example".to_string(),
                fetched_at,
            },
        ));
    }
}

#[async_trait]
impl ExchangeRateRepository for MemoryRates {
    async fn insert(&self, source: RateSource, quote: &RateQuote) -> DomainResult<()> {
        if *self.fail_inserts.lock().unwrap() {
            return Err(facturas_backend::domain::error::Failure::internal("down"));
        }
        self.rows.lock().unwrap().push((source, quote.clone()));
        Ok(())
    }

    async fn latest(&self, pair: &CurrencyPair) -> DomainResult<Option<RateQuote>> {
        let rows = self.rows.lock().unwrap();
        Ok(rows
            .iter()
            .filter(|(_, q)| q.from == pair.from() && q.to == pair.to())
            .max_by_key(|(_, q)| q.fetched_at)
            .map(|(_, q)| q.clone()))
    }

    async fn is_empty(&self) -> DomainResult<bool> {
        Ok(self.rows.lock().unwrap().is_empty())
    }

    async fn history(
        &self,
        pair: &CurrencyPair,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> DomainResult<Vec<RateQuote>> {
        let mut quotes: Vec<_> = self
            .rows
            .lock()
            .unwrap()
            .iter()
            .map(|(_, q)| q.clone())
            .filter(|q| {
                q.from == pair.from()
                    && q.to == pair.to()
                    && q.fetched_at >= from
                    && q.fetched_at <= to
            })
            .collect();
        quotes.sort_by_key(|q| q.fetched_at);
        Ok(quotes)
    }
}

struct Fixture {
    bcv: Arc<CountingProvider>,
    frankfurter: Arc<CountingProvider>,
    binance_p2p: Arc<CountingProvider>,
    rates: Arc<MemoryRates>,
    clock: Arc<FakeClock>,
    service: Arc<ExchangeRateService>,
}

fn fixture() -> Fixture {
    let clock = FakeClock::new();
    let bcv = CountingProvider::new("bcv", 36.5);
    let frankfurter = CountingProvider::new("frankfurter", 0.9);
    let binance_p2p = CountingProvider::new("binance_p2p", 1084.0);
    let rates = Arc::new(MemoryRates::default());
    let service = Arc::new(ExchangeRateService::new(
        bcv.clone(),
        frankfurter.clone(),
        binance_p2p.clone(),
        rates.clone(),
        clock.clone(),
    ));
    Fixture {
        bcv,
        frankfurter,
        binance_p2p,
        rates,
        clock,
        service,
    }
}

fn pairs(list: &[(&str, &str)]) -> Vec<CurrencyPair> {
    list.iter()
        .map(|(from, to)| CurrencyPair::parse(from, to).unwrap())
        .collect()
}

#[tokio::test]
async fn suggest_returns_the_latest_stored_row_without_calling_a_provider() {
    let f = fixture();
    let now = f.clock.now();
    f.rates.seed(
        RateSource::Bcv,
        "USD",
        "VES",
        30.0,
        now - chrono::Duration::hours(2),
    );
    f.rates.seed(
        RateSource::Bcv,
        "USD",
        "VES",
        36.5,
        now - chrono::Duration::minutes(3),
    );
    f.rates.seed(RateSource::Bcv, "EUR", "VES", 99.0, now);
    let (_, outcome) = f.service.suggest("usd", "ves").await.unwrap();
    assert_eq!(outcome.unwrap().rate, 36.5);
    assert_eq!((f.bcv.calls(), f.frankfurter.calls()), (0, 0));
}

#[tokio::test]
async fn a_pair_without_rows_is_fetched_live_and_stored() {
    let f = fixture();
    let (_, outcome) = f.service.suggest("USD", "VES").await.unwrap();
    let quote = outcome.unwrap();
    assert_eq!((quote.source.as_str(), quote.rate), ("bcv", 36.5));
    // The service stamps quotes with its own clock.
    assert_eq!(quote.fetched_at, f.clock.now());
    assert_eq!(f.rates.count(), 1);
    // The next request reads the stored row.
    f.bcv.answer(Ok(40.0));
    let (_, again) = f.service.suggest("USD", "VES").await.unwrap();
    assert_eq!(again.unwrap().rate, 36.5);
    assert_eq!(f.bcv.calls(), 1);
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
async fn usdt_pairs_go_to_binance_p2p_and_leave_the_other_sources_alone() {
    let f = fixture();
    let (pair, quote) = f.service.suggest("usdt", "ves").await.unwrap();
    assert_eq!((pair.from(), pair.to()), ("USDT", "VES"));
    let quote = quote.unwrap();
    assert_eq!((quote.source.as_str(), quote.rate), ("binance_p2p", 1084.0));
    assert_eq!(
        (f.bcv.calls(), f.frankfurter.calls(), f.binance_p2p.calls()),
        (0, 0, 1)
    );
}

#[tokio::test]
async fn a_failed_live_fetch_with_no_row_is_unavailable_and_stores_nothing() {
    let f = fixture();
    f.bcv.answer(Err(RateError::SourceUnavailable));
    let (_, failed) = f.service.suggest("USD", "VES").await.unwrap();
    assert_eq!(failed.unwrap_err(), RateError::SourceUnavailable);
    assert_eq!(f.rates.count(), 0);
    f.bcv.answer(Ok(36.5));
    let (_, recovered) = f.service.suggest("USD", "VES").await.unwrap();
    assert_eq!(recovered.unwrap().rate, 36.5);
}

#[tokio::test]
async fn an_old_stored_row_is_still_suggested_and_flagged_stale() {
    let f = fixture();
    let fetched = f.clock.now();
    f.rates.seed(RateSource::Bcv, "USD", "VES", 36.5, fetched);
    f.bcv.answer(Err(RateError::SourceUnavailable));
    f.clock.advance(STALE_AFTER_SECONDS);
    let quote = f.service.suggest("USD", "VES").await.unwrap().1.unwrap();
    assert_eq!(f.service.freshness(&quote), (STALE_AFTER_SECONDS, false));
    f.clock.advance(1);
    assert_eq!(f.service.freshness(&quote), (STALE_AFTER_SECONDS + 1, true));
}

#[tokio::test]
async fn freshness_never_goes_negative() {
    let f = fixture();
    f.rates.seed(
        RateSource::Bcv,
        "USD",
        "VES",
        36.5,
        f.clock.now() + chrono::Duration::seconds(30),
    );
    let quote = f.service.suggest("USD", "VES").await.unwrap().1.unwrap();
    assert_eq!(f.service.freshness(&quote), (0, false));
}

#[tokio::test]
async fn refresh_all_isolates_a_failing_pair() {
    let f = fixture();
    f.bcv.answer(Err(RateError::SourceUnavailable));
    let summary = f
        .service
        .refresh_all(&pairs(&[("USD", "VES"), ("USD", "EUR"), ("EUR", "VES")]))
        .await;
    assert_eq!(summary, RefreshSummary { ok: 1, failed: 2 });
    assert_eq!((f.bcv.calls(), f.frankfurter.calls()), (2, 1));
    assert_eq!(f.rates.count(), 1);
    f.bcv.answer(Ok(36.5));
    let summary = f.service.refresh_all(&pairs(&[("USD", "VES")])).await;
    assert_eq!(summary, RefreshSummary { ok: 1, failed: 0 });
    assert_eq!(f.rates.count(), 2);
}

#[tokio::test]
async fn refresh_all_counts_a_storage_failure_as_failed() {
    let f = fixture();
    *f.rates.fail_inserts.lock().unwrap() = true;
    let summary = f.service.refresh_all(&pairs(&[("USD", "VES")])).await;
    assert_eq!(summary, RefreshSummary { ok: 0, failed: 1 });
}

#[tokio::test]
async fn the_history_is_empty_until_a_refresh_and_is_queryable_by_range() {
    let f = fixture();
    assert!(f.service.is_empty().await.unwrap());
    f.service.refresh_all(&pairs(&[("USD", "VES")])).await;
    assert!(!f.service.is_empty().await.unwrap());
    let pair = CurrencyPair::parse("USD", "VES").unwrap();
    let now = f.clock.now();
    let inside = f
        .rates
        .history(&pair, now - chrono::Duration::hours(1), now)
        .await
        .unwrap();
    assert_eq!(inside.len(), 1);
    let outside = f
        .rates
        .history(
            &pair,
            now + chrono::Duration::hours(1),
            now + chrono::Duration::hours(2),
        )
        .await
        .unwrap();
    assert!(outside.is_empty());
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
async fn invalid_codes_are_rejected_without_calling_a_provider() {
    let f = fixture();
    let bad = f.service.suggest("US", "VES").await.unwrap_err();
    assert_eq!(bad.code, ErrorCode::ExchangeRateCurrencyInvalid);
    let same = f.service.suggest("ves", "VES").await.unwrap_err();
    assert_eq!(same.code, ErrorCode::ExchangeRateSameCurrency);
    assert_eq!((f.bcv.calls(), f.frankfurter.calls()), (0, 0));
}
