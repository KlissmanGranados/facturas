use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};

use chrono::Duration;
use tokio::sync::Mutex;

use crate::domain::error::DomainResult;
use crate::domain::exchange_rate::{CurrencyPair, RateError, RateQuote, RateSource};

use super::ports::{Clock, RateProvider};

/// How long a fetched rate stays valid.
pub const RATE_TTL_SECONDS: i64 = 300;
/// Above this many cache slots, idle slots without a fresh value are dropped.
const MAX_SLOTS: usize = 1024;

/// What the cache holds for one `rate:{SOURCE}:{FROM}:{TO}` key. Holding the
/// lock while fetching makes concurrent requests for a key share one fetch.
type Slot = Arc<Mutex<Option<RateQuote>>>;

/// Suggested exchange rates: routes a pair to its source and caches fresh
/// quotes for [`RATE_TTL_SECONDS`]. Failures are never cached and an expired
/// quote is never returned.
pub struct ExchangeRateService {
    bcv: Arc<dyn RateProvider>,
    frankfurter: Arc<dyn RateProvider>,
    clock: Arc<dyn Clock>,
    slots: StdMutex<HashMap<String, Slot>>,
}

impl ExchangeRateService {
    pub fn new(
        bcv: Arc<dyn RateProvider>,
        frankfurter: Arc<dyn RateProvider>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            bcv,
            frankfurter,
            clock,
            slots: StdMutex::new(HashMap::new()),
        }
    }

    /// The outer error is an invalid query; the inner one means no suggestion
    /// is available and the rate must be entered by hand. The pair is
    /// returned normalized.
    pub async fn suggest(
        &self,
        from: &str,
        to: &str,
    ) -> DomainResult<(CurrencyPair, Result<RateQuote, RateError>)> {
        let pair = CurrencyPair::parse(from, to)?;
        let outcome = self.quote(&pair).await;
        Ok((pair, outcome))
    }

    async fn quote(&self, pair: &CurrencyPair) -> Result<RateQuote, RateError> {
        let slot = self.slot(&pair.cache_key());
        let mut cached = slot.lock().await;
        if let Some(quote) = cached.as_ref().filter(|quote| self.is_fresh(quote)) {
            return Ok(quote.clone());
        }
        *cached = None;
        let provider = match pair.source() {
            RateSource::Bcv => &self.bcv,
            RateSource::Frankfurter => &self.frankfurter,
        };
        match provider.fetch(pair.from(), pair.to()).await {
            Ok(mut quote) => {
                quote.fetched_at = self.clock.now();
                *cached = Some(quote.clone());
                Ok(quote)
            }
            Err(error) => {
                tracing::warn!(
                    source = pair.source().as_str(),
                    from = pair.from(),
                    to = pair.to(),
                    error = error.as_str(),
                    "exchange rate suggestion unavailable"
                );
                Err(error)
            }
        }
    }

    fn is_fresh(&self, quote: &RateQuote) -> bool {
        self.clock.now() - quote.fetched_at < Duration::seconds(RATE_TTL_SECONDS)
    }

    fn slot(&self, key: &str) -> Slot {
        let mut slots = self
            .slots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slots.len() >= MAX_SLOTS && !slots.contains_key(key) {
            slots.retain(|_, slot| {
                Arc::strong_count(slot) > 1
                    || slot
                        .try_lock()
                        .is_ok_and(|cached| cached.as_ref().is_some_and(|q| self.is_fresh(q)))
            });
        }
        slots.entry(key.to_string()).or_default().clone()
    }
}
