//! Adapters for the exchange-rate sources: the Banco Central de Venezuela
//! (scraped from its public page), the Frankfurter API (ECB reference rates)
//! and Binance P2P (USDT/VES, from its public advertisement search).

pub mod bcv;
pub mod binance_p2p;
pub mod frankfurter;
pub mod job;

use std::time::Duration;

use chrono::{DateTime, Utc};

use crate::application::ports::Clock;

pub use bcv::BcvRateProvider;
pub use binance_p2p::BinanceP2pRateProvider;
pub use frankfurter::FrankfurterRateProvider;

pub const DEFAULT_BCV_URL: &str = "https://www.bcv.org.ve/";
pub const DEFAULT_FRANKFURTER_URL: &str = "https://api.frankfurter.dev/v1";
pub const DEFAULT_BINANCE_P2P_URL: &str =
    "https://p2p.binance.com/bapi/c2c/v2/friendly/c2c/adv/search";
pub const DEFAULT_TIMEOUT_SECONDS: u64 = 8;

const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
const MAX_REDIRECTS: usize = 3;
/// Rates are rounded here so inverted values carry no floating-point noise.
const RATE_DECIMALS: f64 = 1e12;
/// Largest body read from a source; the BCV page is about 160 KiB.
pub(crate) const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// An HTTP client that always verifies TLS. `extra_roots` are PEM
/// certificates trusted in addition to the system roots.
pub(crate) fn http_client(
    timeout: Duration,
    extra_roots: &[&[u8]],
) -> Result<reqwest::Client, reqwest::Error> {
    let mut builder = reqwest::Client::builder()
        .user_agent(BROWSER_USER_AGENT)
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::limited(MAX_REDIRECTS));
    for pem in extra_roots {
        builder = builder.add_root_certificate(reqwest::Certificate::from_pem(pem)?);
    }
    builder.build()
}

/// A rate is usable only when it is finite and positive.
pub(crate) fn valid_rate(rate: f64) -> Option<f64> {
    (rate.is_finite() && rate > 0.0).then_some(rate)
}

pub(crate) fn round_rate(rate: f64) -> f64 {
    (rate * RATE_DECIMALS).round() / RATE_DECIMALS
}

/// Reads the response body, refusing anything larger than [`MAX_BODY_BYTES`].
pub(crate) async fn read_body(response: reqwest::Response) -> Option<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES as u64)
    {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    (bytes.len() <= MAX_BODY_BYTES).then(|| bytes.to_vec())
}
