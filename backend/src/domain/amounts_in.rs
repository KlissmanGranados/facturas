//! The currency a note's (or template's) item prices are written in, and the
//! conversion shared by notes and recurring templates.

use serde::{Deserialize, Serialize};

use super::money::AmountsVersion;

/// The currency the item prices of a note or template are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AmountsIn {
    /// The invoice currency (`currency_code`); the rate currency is only a
    /// reference.
    #[default]
    Invoice,
    /// The base currency (`rate_currency_code`): every unit price is
    /// converted to the invoice currency with the exchange rate.
    Base,
}

impl AmountsIn {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Invoice => "invoice",
            Self::Base => "base",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_lowercase().as_str() {
            "invoice" => Some(Self::Invoice),
            "base" => Some(Self::Base),
            _ => None,
        }
    }
}

/// A unit price written in the base currency, in the invoice currency:
/// `version.round(base_price * exchange_rate)`.
pub fn convert_base_price(base_price: f64, exchange_rate: f64, version: AmountsVersion) -> f64 {
    version.round(base_price * exchange_rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_price_converts_with_cent_rounding() {
        assert_eq!(convert_base_price(10.0, 40.0, AmountsVersion::V1), 400.0);
        assert_eq!(
            convert_base_price(33.333, 36.5, AmountsVersion::V1),
            1216.65
        );
    }

    #[test]
    fn parses_both_values_case_insensitively() {
        assert_eq!(AmountsIn::parse(" Base "), Some(AmountsIn::Base));
        assert_eq!(AmountsIn::parse("invoice"), Some(AmountsIn::Invoice));
        assert_eq!(AmountsIn::parse("x"), None);
    }
}
