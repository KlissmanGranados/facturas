//! Binance account sync ("para conciliar"): the read-only API key, the USDT
//! movements read from the account and how they become statement rows.
//!
//! Binance is modelled as a pseudo bank (code [`BINANCE_BANK_CODE`], not a
//! SUDEBAN code) whose bank account is denominated in USDT. Amounts are kept
//! in USDT cents (two decimals), like every other statement amount; the
//! sub-cent part of a Binance amount is rounded half up.

use std::fmt;

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::json;
use thiserror::Error;

use super::statement::ParsedRow;

/// Non-bank pseudo code of the Binance "bank" (outside the SUDEBAN range).
pub const BINANCE_BANK_CODE: &str = "9901";
pub const USDT_CURRENCY: &str = "USDT";
const CENTS_DECIMALS: usize = 2;
const SECRET_MASK: &str = "[redacted]";

/// An API key pair. `Debug` never prints either part.
#[derive(Clone, PartialEq, Eq)]
pub struct BinanceKey {
    pub api_key: String,
    pub api_secret: String,
}

impl fmt::Debug for BinanceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BinanceKey")
            .field("api_key", &SECRET_MASK)
            .field("api_secret", &SECRET_MASK)
            .finish()
    }
}

/// What `GET /sapi/v1/account/apiRestrictions` says the key may do. A flag
/// the response omits or garbles must be reported as `true` (fail closed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BinanceRestrictions {
    pub enable_withdrawals: bool,
    pub enable_internal_transfer: bool,
    pub permits_universal_transfer: bool,
    pub enable_spot_and_margin_trading: bool,
    pub enable_margin: bool,
    pub enable_futures: bool,
}

impl BinanceRestrictions {
    /// The names of the permissions that make the key more than read-only.
    pub fn violations(&self) -> Vec<&'static str> {
        [
            (self.enable_withdrawals, "enableWithdrawals"),
            (self.enable_internal_transfer, "enableInternalTransfer"),
            (self.permits_universal_transfer, "permitsUniversalTransfer"),
            (
                self.enable_spot_and_margin_trading,
                "enableSpotAndMarginTrading",
            ),
            (self.enable_margin, "enableMargin"),
            (self.enable_futures, "enableFutures"),
        ]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect()
    }

    pub fn is_read_only(&self) -> bool {
        self.violations().is_empty()
    }
}

/// Why a Binance call failed. Messages carry no key, secret or signature.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BinanceError {
    /// 401, or Binance code -2014 / -2015: the key is wrong, revoked or the
    /// server's IP is not whitelisted.
    #[error("binance rejected the api key")]
    KeyInvalid,
    /// Unreachable, timed out, rate limited (429), banned (418) or any other
    /// server-side failure.
    #[error("binance is not available ({0})")]
    Unavailable(String),
    /// A response that does not have the documented shape.
    #[error("binance returned an unreadable response ({0})")]
    Malformed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinanceMovementKind {
    Deposit,
    Withdrawal,
    Pay,
    P2pBuy,
    P2pSell,
}

impl BinanceMovementKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deposit => "deposit",
            Self::Withdrawal => "withdrawal",
            Self::Pay => "pay",
            Self::P2pBuy => "p2p_buy",
            Self::P2pSell => "p2p_sell",
        }
    }
}

/// One USDT movement of the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinanceMovement {
    pub kind: BinanceMovementKind,
    pub reference: String,
    pub booked_at: DateTime<Utc>,
    /// Signed USDT cents: credits positive, debits negative.
    pub amount_cents: i64,
    pub description: String,
}

/// Decimals Binance amounts carry.
const UNIT_DECIMALS: usize = 8;

/// A decimal string (`"12.345"`, `"-0.5"`) as integer units of 1e-8, exact:
/// no floats. `None` when it is not a plain decimal or has more than eight
/// decimals.
pub fn parse_units(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let (negative, unsigned) = match raw.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, raw.strip_prefix('+').unwrap_or(raw)),
    };
    let (integer, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if (integer.is_empty() && fraction.is_empty()) || fraction.len() > UNIT_DECIMALS {
        return None;
    }
    if !integer
        .chars()
        .chain(fraction.chars())
        .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let whole: i64 = if integer.is_empty() {
        0
    } else {
        integer.parse().ok()?
    };
    let padded = format!("{fraction:0<UNIT_DECIMALS$}");
    let units = whole
        .checked_mul(10_i64.pow(UNIT_DECIMALS as u32))?
        .checked_add(padded.parse().ok()?)?;
    Some(if negative { -units } else { units })
}

/// Units of 1e-8 to cents, rounded half up away from zero.
pub fn units_to_cents(units: i64) -> i64 {
    let per_cent = 10_i64.pow((UNIT_DECIMALS - CENTS_DECIMALS) as u32);
    let magnitude = units.unsigned_abs() as i64;
    let cents = magnitude / per_cent + i64::from(magnitude % per_cent >= per_cent / 2);
    if units < 0 { -cents } else { cents }
}

/// An amount written as a decimal string to USDT cents, rounded half up away
/// from zero. `None` when it is not a plain decimal.
pub fn parse_usdt_cents(raw: &str) -> Option<i64> {
    parse_units(raw).map(units_to_cents)
}

/// The statement rows of the movements plus the synthetic file text they are
/// imported as: one canonical JSON object per line, ordered by time, kind and
/// reference, so the same movements always give the same text. A movement
/// repeated by overlapping windows (same kind and reference) is kept once and
/// zero-amount movements are dropped.
pub fn statement_rows(mut movements: Vec<BinanceMovement>) -> (Vec<ParsedRow>, String) {
    movements.retain(|movement| movement.amount_cents != 0);
    movements.sort_by(|a, b| {
        (a.booked_at, a.kind.as_str(), &a.reference).cmp(&(
            b.booked_at,
            b.kind.as_str(),
            &b.reference,
        ))
    });
    movements.dedup_by(|a, b| a.kind == b.kind && a.reference == b.reference);
    let mut rows = Vec::with_capacity(movements.len());
    let mut lines = Vec::with_capacity(movements.len());
    for (index, movement) in movements.iter().enumerate() {
        let booked_on: NaiveDate = movement.booked_at.date_naive();
        let line = json!({
            "kind": movement.kind.as_str(),
            "reference": movement.reference,
            "bookedAt": movement.booked_at.to_rfc3339(),
            "amountCents": movement.amount_cents,
            "description": movement.description,
        })
        .to_string();
        rows.push(ParsedRow {
            line_no: index + 1,
            booked_on,
            reference: movement.reference.clone(),
            description: movement.description.clone(),
            amount_cents: movement.amount_cents,
            balance_cents: None,
            bank_tx_code: None,
            raw_line: line.clone(),
        });
        lines.push(line);
    }
    (rows, lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn amounts_round_half_up_to_cents_without_floats() {
        for (raw, cents) in [
            ("100", 10_000),
            ("0.00999800", 1),
            ("0.004", 0),
            ("0.005", 1),
            ("12.345", 1_235),
            ("-8.91000000", -891),
            ("-0.005", -1),
            (".5", 50),
            ("+3.1", 310),
        ] {
            assert_eq!(parse_usdt_cents(raw), Some(cents), "{raw}");
        }
        for bad in ["", "-", "abc", "1,5", "1e3", "--1", "1.2.3"] {
            assert_eq!(parse_usdt_cents(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn only_a_key_without_any_trading_or_transfer_permission_is_read_only() {
        assert!(BinanceRestrictions::default().is_read_only());
        let key = BinanceRestrictions {
            enable_withdrawals: true,
            enable_futures: true,
            ..BinanceRestrictions::default()
        };
        assert_eq!(key.violations(), vec!["enableWithdrawals", "enableFutures"]);
    }

    #[test]
    fn the_key_debug_output_hides_both_parts() {
        let key = BinanceKey {
            api_key: "KEY-123".into(),
            api_secret: "SECRET-456".into(),
        };
        let text = format!("{key:?}");
        assert!(!text.contains("KEY-123") && !text.contains("SECRET-456"));
    }

    fn movement(reference: &str, hour: u32, cents: i64) -> BinanceMovement {
        BinanceMovement {
            kind: BinanceMovementKind::Deposit,
            reference: reference.into(),
            booked_at: Utc.with_ymd_and_hms(2026, 11, 3, hour, 0, 0).unwrap(),
            amount_cents: cents,
            description: "d".into(),
        }
    }

    #[test]
    fn rows_are_deterministic_deduplicated_and_without_zero_amounts() {
        let (rows, text) = statement_rows(vec![
            movement("b", 9, 200),
            movement("a", 8, 100),
            movement("a", 8, 100),
            movement("z", 7, 0),
        ]);
        let (again, same) = statement_rows(vec![movement("a", 8, 100), movement("b", 9, 200)]);
        assert_eq!(text, same);
        assert_eq!(rows, again);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].reference, "a");
        assert_eq!(rows[0].balance_cents, None);
        assert_eq!(rows[0].raw_line, text.lines().next().unwrap());
    }
}
