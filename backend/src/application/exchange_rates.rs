use std::sync::Arc;

use crate::domain::error::DomainResult;
use crate::domain::exchange_rate::{CurrencyPair, RateError, RateQuote, RateSource};

use super::ports::{Clock, ExchangeRateRepository, RateProvider};

/// A stored rate older than this many seconds is flagged `stale`.
pub const STALE_AFTER_SECONDS: i64 = 1800;

/// What one refresh cycle achieved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RefreshSummary {
    pub ok: usize,
    pub failed: usize,
}

/// Suggested exchange rates: the newest stored quote of a pair. A background
/// job keeps the history fresh; a pair with no stored quote is fetched live
/// once and stored. Failures are never stored.
pub struct ExchangeRateService {
    bcv: Arc<dyn RateProvider>,
    frankfurter: Arc<dyn RateProvider>,
    binance_p2p: Arc<dyn RateProvider>,
    rates: Arc<dyn ExchangeRateRepository>,
    clock: Arc<dyn Clock>,
}

impl ExchangeRateService {
    pub fn new(
        bcv: Arc<dyn RateProvider>,
        frankfurter: Arc<dyn RateProvider>,
        binance_p2p: Arc<dyn RateProvider>,
        rates: Arc<dyn ExchangeRateRepository>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            bcv,
            frankfurter,
            binance_p2p,
            rates,
            clock,
        }
    }

    /// The outer error is an invalid query or a storage failure; the inner
    /// one means no suggestion is available and the rate must be entered by
    /// hand. The pair is returned normalized.
    pub async fn suggest(
        &self,
        from: &str,
        to: &str,
    ) -> DomainResult<(CurrencyPair, Result<RateQuote, RateError>)> {
        let pair = CurrencyPair::parse(from, to)?;
        if let Some(quote) = self.rates.latest(&pair).await? {
            return Ok((pair, Ok(quote)));
        }
        let outcome = self.fetch_and_store(&pair).await;
        Ok((pair, outcome))
    }

    /// Fetches every pair independently and stores the successes; a failing
    /// pair never stops the others.
    pub async fn refresh_all(&self, pairs: &[CurrencyPair]) -> RefreshSummary {
        let mut summary = RefreshSummary::default();
        for pair in pairs {
            match self.fetch_and_store(pair).await {
                Ok(_) => summary.ok += 1,
                Err(_) => summary.failed += 1,
            }
        }
        summary
    }

    pub async fn is_empty(&self) -> DomainResult<bool> {
        self.rates.is_empty().await
    }

    /// Seconds since the quote was fetched (never negative) and whether that
    /// makes it stale.
    pub fn freshness(&self, quote: &RateQuote) -> (i64, bool) {
        let age = (self.clock.now() - quote.fetched_at).num_seconds().max(0);
        (age, age > STALE_AFTER_SECONDS)
    }

    async fn fetch_and_store(&self, pair: &CurrencyPair) -> Result<RateQuote, RateError> {
        let source = pair.source();
        let provider = match source {
            RateSource::Bcv => &self.bcv,
            RateSource::Frankfurter => &self.frankfurter,
            RateSource::BinanceP2p => &self.binance_p2p,
        };
        match provider.fetch(pair.from(), pair.to()).await {
            Ok(mut quote) => {
                quote.fetched_at = self.clock.now();
                if let Err(failure) = self.rates.insert(source, &quote).await {
                    tracing::warn!(
                        source = source.as_str(),
                        from = pair.from(),
                        to = pair.to(),
                        code = %failure.code,
                        "exchange rate could not be stored"
                    );
                    return Err(RateError::SourceUnavailable);
                }
                Ok(quote)
            }
            Err(error) => {
                tracing::warn!(
                    source = source.as_str(),
                    from = pair.from(),
                    to = pair.to(),
                    error = error.as_str(),
                    "exchange rate unavailable"
                );
                Err(error)
            }
        }
    }
}
