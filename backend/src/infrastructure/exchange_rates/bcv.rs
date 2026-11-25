use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use scraper::{Html, Selector};

use crate::application::ports::RateProvider;
use crate::domain::exchange_rate::{RateError, RateQuote, VES};

use super::{http_client, read_body, round_rate, valid_rate};

const SOURCE_NAME: &str = "BCV";

/// The BCV serves an incomplete certificate chain (it sends the wrong
/// intermediate), so the intermediate that signed its leaf certificate is
/// trusted for this client: "Sectigo Public Server Authentication CA OV R36",
/// issued by the Sectigo Public Server Authentication Root R46, valid until
/// 2036-03-21. Certificate verification stays on.
const BCV_INTERMEDIATE_PEM: &[u8] =
    include_bytes!("../../../certs/sectigo-public-server-authentication-ca-ov-r36.pem");

/// The page containers that hold each published rate, by currency code.
const CONTAINERS: [(&str, &str); 5] = [
    ("USD", "dolar"),
    ("EUR", "euro"),
    ("CNY", "yuan"),
    ("RUB", "rublo"),
    ("TRY", "lira"),
];

/// Rates scraped from the BCV home page. It publishes VES per 1 unit of each
/// foreign currency; only pairs between VES and a published currency exist.
pub struct BcvRateProvider {
    client: reqwest::Client,
    url: String,
}

impl BcvRateProvider {
    pub fn new(url: &str, timeout: Duration) -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: http_client(timeout, &[BCV_INTERMEDIATE_PEM])?,
            url: url.to_string(),
        })
    }
}

fn container_of(currency: &str) -> Option<&'static str> {
    CONTAINERS
        .iter()
        .find(|(code, _)| *code == currency)
        .map(|(_, container)| *container)
}

/// `36,50120000` -> 36.5012, and `1.012,21844036` -> 1012.21844036 (dots are
/// thousands separators when a decimal comma is present).
pub fn parse_amount(text: &str) -> Option<f64> {
    let text = text.trim();
    let normalized = if text.contains(',') {
        text.replace('.', "").replace(',', ".")
    } else {
        text.to_string()
    };
    normalized.parse::<f64>().ok().and_then(valid_rate)
}

/// The VES price of 1 unit of `currency` as published in `html`.
pub fn parse_rate(html: &str, currency: &str) -> Option<f64> {
    let container = container_of(currency)?;
    let selector = Selector::parse(&format!("#{container} strong")).ok()?;
    let document = Html::parse_document(html);
    let text: String = document.select(&selector).next()?.text().collect();
    parse_amount(&text)
}

#[async_trait]
impl RateProvider for BcvRateProvider {
    async fn fetch(&self, from: &str, to: &str) -> Result<RateQuote, RateError> {
        let (foreign, inverted) = match (from, to) {
            (foreign, VES) => (foreign, false),
            (VES, foreign) => (foreign, true),
            _ => return Err(RateError::UnsupportedPair),
        };
        if container_of(foreign).is_none() {
            return Err(RateError::UnsupportedPair);
        }
        let response = self
            .client
            .get(&self.url)
            .send()
            .await
            .map_err(|_| RateError::SourceUnavailable)?;
        if !response.status().is_success() {
            return Err(RateError::SourceUnavailable);
        }
        let body = read_body(response)
            .await
            .ok_or(RateError::SourceUnavailable)?;
        let html = String::from_utf8_lossy(&body);
        let ves_per_unit = parse_rate(&html, foreign).ok_or(RateError::SourceUnavailable)?;
        let rate = if inverted {
            1.0 / ves_per_unit
        } else {
            ves_per_unit
        };
        Ok(RateQuote {
            from: from.to_string(),
            to: to.to_string(),
            rate: round_rate(rate),
            source: SOURCE_NAME.to_string(),
            source_url: self.url.clone(),
            fetched_at: Utc::now(),
        })
    }
}
