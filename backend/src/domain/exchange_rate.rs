use std::fmt;

use chrono::{DateTime, Utc};

use super::error::{DomainResult, ErrorCode, Failure};

const CURRENCY_CODE_LENGTH: usize = 3;
/// The currency the Banco Central de Venezuela publishes rates against.
pub const VES: &str = "VES";

/// Where a rate comes from. Pairs that include VES use the BCV; every other
/// pair uses the public Frankfurter API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateSource {
    Bcv,
    Frankfurter,
}

impl RateSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bcv => "BCV",
            Self::Frankfurter => "FRANKFURTER",
        }
    }

    /// The name shown to clients as the quote's `source`.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Bcv => "BCV",
            Self::Frankfurter => "Frankfurter (ECB)",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "BCV" => Some(Self::Bcv),
            "FRANKFURTER" => Some(Self::Frankfurter),
            _ => None,
        }
    }
}

/// A validated, uppercase pair. A rate is expressed as units of `to` per
/// 1 `from`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrencyPair {
    from: String,
    to: String,
}

impl CurrencyPair {
    pub fn parse(from: &str, to: &str) -> DomainResult<Self> {
        let from = normalize_code(from)?;
        let to = normalize_code(to)?;
        if from == to {
            return Err(Failure::new(ErrorCode::ExchangeRateSameCurrency));
        }
        Ok(Self { from, to })
    }

    pub fn from(&self) -> &str {
        &self.from
    }

    pub fn to(&self) -> &str {
        &self.to
    }

    pub fn source(&self) -> RateSource {
        if self.from == VES || self.to == VES {
            RateSource::Bcv
        } else {
            RateSource::Frankfurter
        }
    }

    /// Parses `USD/VES`.
    pub fn parse_slash(text: &str) -> DomainResult<Self> {
        let (from, to) = text
            .split_once('/')
            .ok_or_else(|| Failure::new(ErrorCode::ExchangeRateCurrencyInvalid))?;
        Self::parse(from, to)
    }
}

fn normalize_code(code: &str) -> DomainResult<String> {
    let code = code.trim();
    if code.len() == CURRENCY_CODE_LENGTH && code.chars().all(|c| c.is_ascii_alphabetic()) {
        Ok(code.to_ascii_uppercase())
    } else {
        Err(Failure::new(ErrorCode::ExchangeRateCurrencyInvalid))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RateQuote {
    pub from: String,
    pub to: String,
    /// Units of `to` per 1 `from`.
    pub rate: f64,
    pub source: String,
    pub source_url: String,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateError {
    SourceUnavailable,
    UnsupportedPair,
}

impl RateError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SourceUnavailable => "source_unavailable",
            Self::UnsupportedPair => "unsupported_pair",
        }
    }
}

impl fmt::Display for RateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_normalized_to_uppercase() {
        let pair = CurrencyPair::parse(" usd", "ves ").unwrap();
        assert_eq!((pair.from(), pair.to()), ("USD", "VES"));
    }

    #[test]
    fn invalid_codes_are_rejected() {
        for bad in ["", "US", "USDT", "U$D", "12A", "ÜSD"] {
            let failure = CurrencyPair::parse(bad, "EUR").unwrap_err();
            assert_eq!(
                failure.code,
                ErrorCode::ExchangeRateCurrencyInvalid,
                "{bad}"
            );
        }
        assert_eq!(
            CurrencyPair::parse("USD", "").unwrap_err().code,
            ErrorCode::ExchangeRateCurrencyInvalid
        );
    }

    #[test]
    fn the_same_currency_is_rejected_after_normalizing() {
        let failure = CurrencyPair::parse("usd", "USD").unwrap_err();
        assert_eq!(failure.code, ErrorCode::ExchangeRateSameCurrency);
    }

    #[test]
    fn ves_pairs_use_the_bcv_and_others_frankfurter() {
        assert_eq!(
            CurrencyPair::parse("USD", "VES").unwrap().source(),
            RateSource::Bcv
        );
        assert_eq!(
            CurrencyPair::parse("ves", "eur").unwrap().source(),
            RateSource::Bcv
        );
        let pair = CurrencyPair::parse("USD", "EUR").unwrap();
        assert_eq!(pair.source(), RateSource::Frankfurter);
        assert_eq!(pair.source().display_name(), "Frankfurter (ECB)");
    }
}
