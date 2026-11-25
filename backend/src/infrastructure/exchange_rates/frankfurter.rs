use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use reqwest::StatusCode;
use serde::Deserialize;

use crate::application::ports::RateProvider;
use crate::domain::exchange_rate::{RateError, RateQuote};

use super::{http_client, read_body, round_rate, valid_rate};

const SOURCE_NAME: &str = "Frankfurter (ECB)";
const SOURCE_URL: &str = "https://frankfurter.dev";

#[derive(Deserialize)]
struct Latest {
    rates: HashMap<String, f64>,
}

/// Reference rates from the European Central Bank, through the Frankfurter
/// API (no key needed).
pub struct FrankfurterRateProvider {
    client: reqwest::Client,
    base_url: String,
}

impl FrankfurterRateProvider {
    pub fn new(base_url: &str, timeout: Duration) -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: http_client(timeout, &[])?,
            base_url: base_url.trim_end_matches('/').to_string(),
        })
    }
}

/// `rates[to]` from a `/latest` response, when it is a usable rate.
pub fn parse_latest(body: &[u8], to: &str) -> Option<f64> {
    let latest: Latest = serde_json::from_slice(body).ok()?;
    latest.rates.get(to).copied().and_then(valid_rate)
}

#[async_trait]
impl RateProvider for FrankfurterRateProvider {
    async fn fetch(&self, from: &str, to: &str) -> Result<RateQuote, RateError> {
        let response = self
            .client
            // The codes are validated as 3 ASCII letters, so need no escaping.
            .get(format!("{}/latest?from={from}&to={to}", self.base_url))
            .send()
            .await
            .map_err(|_| RateError::SourceUnavailable)?;
        match response.status() {
            StatusCode::NOT_FOUND | StatusCode::UNPROCESSABLE_ENTITY => {
                return Err(RateError::UnsupportedPair);
            }
            status if !status.is_success() => return Err(RateError::SourceUnavailable),
            _ => {}
        }
        let body = read_body(response)
            .await
            .ok_or(RateError::SourceUnavailable)?;
        let rate = parse_latest(&body, to).ok_or(RateError::SourceUnavailable)?;
        Ok(RateQuote {
            from: from.to_string(),
            to: to.to_string(),
            rate: round_rate(rate),
            source: SOURCE_NAME.to_string(),
            source_url: SOURCE_URL.to_string(),
            fetched_at: Utc::now(),
        })
    }
}
