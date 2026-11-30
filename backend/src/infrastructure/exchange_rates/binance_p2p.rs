use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;

use crate::application::ports::RateProvider;
use crate::domain::exchange_rate::{RateError, RateQuote, RateSource, USDT, VES};

use super::{http_client, read_body, round_rate, valid_rate};

/// Advertisements read per search (the first page only).
const ROWS: u32 = 10;

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    data: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    adv: Advertisement,
}

#[derive(Deserialize)]
struct Advertisement {
    price: String,
}

/// The USDT price in VES quoted by Binance P2P: the median of the first page
/// of advertisements. The endpoint is public but undocumented, so its URL is
/// configurable and any unexpected shape is a source failure.
pub struct BinanceP2pRateProvider {
    client: reqwest::Client,
    url: String,
}

impl BinanceP2pRateProvider {
    pub fn new(url: &str, timeout: Duration) -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: http_client(timeout, &[])?,
            url: url.to_string(),
        })
    }
}

/// The median of the advertised prices in a search response. `None` when
/// there are no advertisements or any price is not a positive number.
pub fn parse_median_price(body: &[u8]) -> Option<f64> {
    let search: Search = serde_json::from_slice(body).ok()?;
    let mut prices = search
        .data
        .iter()
        .map(|entry| {
            entry
                .adv
                .price
                .trim()
                .parse::<f64>()
                .ok()
                .and_then(valid_rate)
        })
        .collect::<Option<Vec<f64>>>()?;
    if prices.is_empty() {
        return None;
    }
    prices.sort_by(f64::total_cmp);
    let middle = prices.len() / 2;
    Some(if prices.len() % 2 == 1 {
        prices[middle]
    } else {
        (prices[middle - 1] + prices[middle]) / 2.0
    })
}

#[async_trait]
impl RateProvider for BinanceP2pRateProvider {
    async fn fetch(&self, from: &str, to: &str) -> Result<RateQuote, RateError> {
        let inverted = match (from, to) {
            (USDT, VES) => false,
            (VES, USDT) => true,
            _ => return Err(RateError::UnsupportedPair),
        };
        let response = self
            .client
            .post(&self.url)
            .json(&json!({
                "asset": USDT,
                "fiat": VES,
                "tradeType": "BUY",
                "page": 1,
                "rows": ROWS,
                "payTypes": [],
                "publisherType": null,
            }))
            .send()
            .await
            .map_err(|_| RateError::SourceUnavailable)?;
        if !response.status().is_success() {
            return Err(RateError::SourceUnavailable);
        }
        let body = read_body(response)
            .await
            .ok_or(RateError::SourceUnavailable)?;
        let ves_per_usdt = parse_median_price(&body).ok_or(RateError::SourceUnavailable)?;
        let rate = if inverted {
            1.0 / ves_per_usdt
        } else {
            ves_per_usdt
        };
        Ok(RateQuote {
            from: from.to_string(),
            to: to.to_string(),
            rate: round_rate(rate),
            source: RateSource::BinanceP2p.display_name().to_string(),
            source_url: self.url.clone(),
            fetched_at: Utc::now(),
        })
    }
}
