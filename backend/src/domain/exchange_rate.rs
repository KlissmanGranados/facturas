use std::fmt;

use chrono::{DateTime, Utc};

use super::error::{DomainResult, ErrorCode, Failure};

/// Currency codes are 3 letters (ISO 4217) or 4 (USDT).
pub const CURRENCY_CODE_LENGTHS: std::ops::RangeInclusive<usize> = 3..=4;
/// The stablecoin notes can be issued in, or referenced to.
pub const USDT: &str = "USDT";
/// The currency the Banco Central de Venezuela publishes rates against.
pub const VES: &str = "VES";

/// Where a rate comes from. Pairs that include USDT use Binance P2P; other
/// pairs that include VES use the BCV; every remaining pair uses the public
/// Frankfurter API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateSource {
    Bcv,
    Frankfurter,
    BinanceP2p,
}

impl RateSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bcv => "BCV",
            Self::Frankfurter => "FRANKFURTER",
            Self::BinanceP2p => "BINANCE_P2P",
        }
    }

    /// The lowercase code clients send and receive (`bcv`, `frankfurter`,
    /// `binance_p2p`).
    pub fn api_code(self) -> &'static str {
        match self {
            Self::Bcv => "bcv",
            Self::Frankfurter => "frankfurter",
            Self::BinanceP2p => "binance_p2p",
        }
    }

    pub fn from_api_code(code: &str) -> Option<Self> {
        match code {
            "bcv" => Some(Self::Bcv),
            "frankfurter" => Some(Self::Frankfurter),
            "binance_p2p" => Some(Self::BinanceP2p),
            _ => None,
        }
    }

    /// The name shown to clients as the quote's `source`.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Bcv => "BCV",
            Self::Frankfurter => "Frankfurter (ECB)",
            Self::BinanceP2p => "Binance P2P",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "BCV" => Some(Self::Bcv),
            "FRANKFURTER" => Some(Self::Frankfurter),
            "BINANCE_P2P" => Some(Self::BinanceP2p),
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
        if self.from == USDT || self.to == USDT {
            RateSource::BinanceP2p
        } else if self.from == VES || self.to == VES {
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
    if CURRENCY_CODE_LENGTHS.contains(&code.len()) && code.chars().all(|c| c.is_ascii_alphabetic())
    {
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
        for bad in ["", "US", "USDTX", "U$D", "US1T", "12A", "ÜSD"] {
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
    fn usdt_is_accepted_as_a_four_letter_code() {
        let pair = CurrencyPair::parse("usdt", " ves").unwrap();
        assert_eq!((pair.from(), pair.to()), ("USDT", "VES"));
    }

    #[test]
    fn usdt_pairs_use_binance_p2p_and_the_others_keep_their_source() {
        for (from, to) in [("USDT", "VES"), ("VES", "USDT"), ("USD", "USDT")] {
            assert_eq!(
                CurrencyPair::parse(from, to).unwrap().source(),
                RateSource::BinanceP2p,
                "{from}/{to}"
            );
        }
        assert_eq!(
            CurrencyPair::parse("USD", "VES").unwrap().source(),
            RateSource::Bcv
        );
        assert_eq!(
            CurrencyPair::parse("USD", "EUR").unwrap().source(),
            RateSource::Frankfurter
        );
    }

    #[test]
    fn rate_sources_round_trip_through_their_api_codes() {
        for source in [
            RateSource::Bcv,
            RateSource::Frankfurter,
            RateSource::BinanceP2p,
        ] {
            assert_eq!(RateSource::from_api_code(source.api_code()), Some(source));
            assert_eq!(RateSource::from_code(source.as_str()), Some(source));
        }
        assert_eq!(RateSource::BinanceP2p.api_code(), "binance_p2p");
        assert_eq!(RateSource::from_api_code("BCV"), None);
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
