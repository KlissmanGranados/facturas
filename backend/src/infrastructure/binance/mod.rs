//! Binance account adapter: read-only calls to the signed `/sapi` endpoints
//! (API restrictions, deposits, withdrawals, Binance Pay and P2P history).
//!
//! Every request carries `timestamp`, `recvWindow` and an HMAC-SHA256
//! signature of the query string, with the key in `X-MBX-APIKEY`. The key,
//! the secret and the signature are never logged; errors are built from fixed
//! texts and Binance's numeric code, never from the request URL.
//!
//! The endpoint paths and response fields below follow Binance's public
//! documentation as known when this was written and could not be checked
//! against the live API from the build environment: they live in this one
//! module so a wrong field name is a local fix.

use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, Utc};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::Value;
use sha2::Sha256;

use crate::application::ports::BinanceAccountClient;
use crate::domain::binance::{
    BinanceError, BinanceKey, BinanceMovement, BinanceMovementKind, BinanceRestrictions,
    USDT_CURRENCY, parse_units, units_to_cents,
};

pub const DEFAULT_BINANCE_API_URL: &str = "https://api.binance.com";
pub const DEFAULT_TIMEOUT_SECONDS: u64 = 20;

const RECV_WINDOW_MS: i64 = 10_000;
/// Times a 429 is retried before giving up.
const RATE_LIMIT_RETRIES: u32 = 3;
const DEFAULT_BACKOFF: Duration = Duration::from_secs(2);
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);
/// Rows per page of the wallet history endpoints (the maximum).
const WALLET_PAGE: usize = 1000;
/// Rows per page of the Pay and C2C endpoints (the maximum).
const ORDER_PAGE: usize = 100;
/// Longest time range the wallet and Pay history endpoints accept.
const WALLET_WINDOW_DAYS: i64 = 90;
/// Longest time range the C2C history endpoint accepts.
const C2C_WINDOW_DAYS: i64 = 30;
/// Pages read per window as a safety bound.
const MAX_PAGES: usize = 200;
const MIN_SPLIT_MS: i64 = 60_000;
const ERROR_CODE_INVALID_KEY: i64 = -2015;
const ERROR_CODE_BAD_KEY_FORMAT: i64 = -2014;
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

const STATUS_DEPOSIT_SUCCESS: i64 = 1;
const STATUS_WITHDRAWAL_COMPLETED: i64 = 6;
const C2C_COMPLETED: &str = "COMPLETED";

/// The lowercase hex HMAC-SHA256 of `query` under `secret`.
pub fn sign(secret: &str, query: &str) -> String {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(secret.as_bytes())
        .expect("HMAC accepts keys of any length");
    mac.update(query.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub struct HttpBinanceClient {
    client: reqwest::Client,
    base_url: String,
    backoff: Duration,
    wallet_page: usize,
    order_page: usize,
}

impl HttpBinanceClient {
    pub fn new(base_url: &str, timeout: Duration) -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: reqwest::Client::builder()
                .timeout(timeout)
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            base_url: base_url.trim_end_matches('/').to_string(),
            backoff: DEFAULT_BACKOFF,
            wallet_page: WALLET_PAGE,
            order_page: ORDER_PAGE,
        })
    }

    /// First wait after a 429 without `Retry-After` (doubled each retry).
    pub fn with_backoff(mut self, backoff: Duration) -> Self {
        self.backoff = backoff;
        self
    }

    /// Overrides the page sizes (tests use small pages).
    pub fn with_page_size(mut self, size: usize) -> Self {
        self.wallet_page = size.max(1);
        self.order_page = size.max(1);
        self
    }

    /// One signed GET. 429 is retried with backoff (honoring `Retry-After`),
    /// 418 (IP ban) is never retried.
    async fn get(
        &self,
        key: &BinanceKey,
        path: &str,
        params: &[(&str, String)],
    ) -> Result<Value, BinanceError> {
        let mut wait = self.backoff;
        for attempt in 0..=RATE_LIMIT_RETRIES {
            let mut query = params
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
                .join("&");
            if !query.is_empty() {
                query.push('&');
            }
            query.push_str(&format!(
                "recvWindow={RECV_WINDOW_MS}&timestamp={}",
                Utc::now().timestamp_millis()
            ));
            let signature = sign(&key.api_secret, &query);
            let url = format!("{}{path}?{query}&signature={signature}", self.base_url);
            let response = self
                .client
                .get(url)
                .header("X-MBX-APIKEY", &key.api_key)
                .send()
                .await
                .map_err(|error| {
                    BinanceError::Unavailable(
                        if error.is_timeout() {
                            "timeout"
                        } else {
                            "network error"
                        }
                        .into(),
                    )
                })?;
            let status = response.status();
            if status.as_u16() == 418 {
                return Err(BinanceError::Unavailable("the IP is banned (418)".into()));
            }
            if status.as_u16() == 429 {
                if attempt == RATE_LIMIT_RETRIES {
                    return Err(BinanceError::Unavailable("rate limited (429)".into()));
                }
                let retry_after = response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.trim().parse::<u64>().ok())
                    .map(Duration::from_secs);
                tokio::time::sleep(retry_after.unwrap_or(wait).min(MAX_RETRY_AFTER)).await;
                wait = wait.saturating_mul(2);
                continue;
            }
            let body = read_body(response).await?;
            let json: Option<Value> = serde_json::from_slice(&body).ok();
            let code = json
                .as_ref()
                .and_then(|value| value.get("code"))
                .and_then(Value::as_i64);
            if status.as_u16() == 401
                || matches!(
                    code,
                    Some(ERROR_CODE_INVALID_KEY | ERROR_CODE_BAD_KEY_FORMAT)
                )
            {
                return Err(BinanceError::KeyInvalid);
            }
            if !status.is_success() {
                return Err(BinanceError::Unavailable(match code {
                    Some(code) => format!("http {}, code {code}", status.as_u16()),
                    None => format!("http {}", status.as_u16()),
                }));
            }
            return json.ok_or_else(|| BinanceError::Malformed("not JSON".into()));
        }
        Err(BinanceError::Unavailable("rate limited (429)".into()))
    }

    /// Offset-paginated wallet history (deposits, withdrawals).
    async fn wallet_pages(
        &self,
        key: &BinanceKey,
        path: &str,
        window: (i64, i64),
        extra: &[(&str, String)],
    ) -> Result<Vec<Value>, BinanceError> {
        let mut items = Vec::new();
        for page in 0..MAX_PAGES {
            let mut params = vec![
                ("coin", USDT_CURRENCY.to_string()),
                ("startTime", window.0.to_string()),
                ("endTime", window.1.to_string()),
                ("offset", (page * self.wallet_page).to_string()),
                ("limit", self.wallet_page.to_string()),
            ];
            params.extend(extra.iter().cloned());
            let body = self.get(key, path, &params).await?;
            let batch = body
                .as_array()
                .ok_or_else(|| BinanceError::Malformed(format!("{path} is not a list")))?;
            let count = batch.len();
            items.extend(batch.iter().cloned());
            if count < self.wallet_page {
                break;
            }
        }
        Ok(items)
    }

    async fn deposits(
        &self,
        key: &BinanceKey,
        windows: &[(i64, i64)],
    ) -> Result<Vec<BinanceMovement>, BinanceError> {
        let mut movements = Vec::new();
        for window in windows {
            let status = ("status", STATUS_DEPOSIT_SUCCESS.to_string());
            for item in self
                .wallet_pages(key, "/sapi/v1/capital/deposit/hisrec", *window, &[status])
                .await?
            {
                movements.extend(deposit(&item)?);
            }
        }
        Ok(movements)
    }

    async fn withdrawals(
        &self,
        key: &BinanceKey,
        windows: &[(i64, i64)],
    ) -> Result<Vec<BinanceMovement>, BinanceError> {
        let mut movements = Vec::new();
        for window in windows {
            let status = ("status", STATUS_WITHDRAWAL_COMPLETED.to_string());
            for item in self
                .wallet_pages(key, "/sapi/v1/capital/withdraw/history", *window, &[status])
                .await?
            {
                movements.extend(withdrawal(&item)?);
            }
        }
        Ok(movements)
    }

    /// Binance Pay has no paging: a window that fills the page is split in
    /// halves until each piece fits (or is a minute long).
    async fn pay(
        &self,
        key: &BinanceKey,
        windows: &[(i64, i64)],
    ) -> Result<Vec<BinanceMovement>, BinanceError> {
        let mut movements = Vec::new();
        let mut pending: Vec<(i64, i64)> = windows.to_vec();
        while let Some((from, to)) = pending.pop() {
            let body = self
                .get(
                    key,
                    "/sapi/v1/pay/transactions",
                    &[
                        ("startTimestamp", from.to_string()),
                        ("endTimestamp", to.to_string()),
                        ("limit", self.order_page.to_string()),
                    ],
                )
                .await?;
            let items = data_list(&body, "pay")?;
            if items.len() >= self.order_page && to - from > MIN_SPLIT_MS {
                let middle = from + (to - from) / 2;
                pending.push((from, middle));
                pending.push((middle + 1, to));
                continue;
            }
            for item in items {
                movements.extend(pay(item)?);
            }
        }
        Ok(movements)
    }

    async fn p2p(
        &self,
        key: &BinanceKey,
        windows: &[(i64, i64)],
    ) -> Result<Vec<BinanceMovement>, BinanceError> {
        let mut movements = Vec::new();
        for window in windows {
            for trade_type in ["BUY", "SELL"] {
                for page in 1..=MAX_PAGES {
                    let body = self
                        .get(
                            key,
                            "/sapi/v1/c2c/orderMatch/listUserOrderHistory",
                            &[
                                ("tradeType", trade_type.to_string()),
                                ("startTimestamp", window.0.to_string()),
                                ("endTimestamp", window.1.to_string()),
                                ("page", page.to_string()),
                                ("rows", self.order_page.to_string()),
                            ],
                        )
                        .await?;
                    let items = data_list(&body, "c2c")?;
                    for item in items {
                        movements.extend(p2p_order(item)?);
                    }
                    if items.len() < self.order_page {
                        break;
                    }
                }
            }
        }
        Ok(movements)
    }
}

async fn read_body(response: reqwest::Response) -> Result<Vec<u8>, BinanceError> {
    let bytes = response
        .bytes()
        .await
        .map_err(|_| BinanceError::Unavailable("the response could not be read".into()))?;
    if bytes.len() > MAX_BODY_BYTES {
        return Err(BinanceError::Malformed("response too large".into()));
    }
    Ok(bytes.to_vec())
}

/// `[from, to]` cut into windows of at most `days` days, in milliseconds.
fn windows(from: DateTime<Utc>, to: DateTime<Utc>, days: i64) -> Vec<(i64, i64)> {
    let step = days * 24 * 3_600_000 - 1;
    let end = to.timestamp_millis();
    let mut start = from.timestamp_millis();
    let mut out = Vec::new();
    while start <= end {
        let stop = (start + step).min(end);
        out.push((start, stop));
        start = stop + 1;
    }
    out
}

fn data_list<'a>(body: &'a Value, what: &str) -> Result<&'a Vec<Value>, BinanceError> {
    body.get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| BinanceError::Malformed(format!("{what} has no data list")))
}

fn text<'a>(item: &'a Value, field: &str) -> Option<&'a str> {
    item.get(field).and_then(Value::as_str)
}

/// A field that is a string or a number, as text.
fn scalar(item: &Value, field: &str) -> Option<String> {
    match item.get(field)? {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn instant_ms(item: &Value, field: &str) -> Result<DateTime<Utc>, BinanceError> {
    item.get(field)
        .and_then(Value::as_i64)
        .and_then(DateTime::from_timestamp_millis)
        .ok_or_else(|| BinanceError::Malformed(format!("{field} is not a timestamp")))
}

fn amount_units(item: &Value, field: &str) -> Result<i64, BinanceError> {
    scalar(item, field)
        .as_deref()
        .and_then(parse_units)
        .ok_or_else(|| BinanceError::Malformed(format!("{field} is not an amount")))
}

fn is_usdt(item: &Value, field: &str) -> bool {
    text(item, field).is_some_and(|coin| coin.eq_ignore_ascii_case(USDT_CURRENCY))
}

fn reference(item: &Value, fields: &[&str]) -> Result<String, BinanceError> {
    fields
        .iter()
        .filter_map(|field| scalar(item, field))
        .map(|value| value.trim().to_string())
        .find(|value| !value.is_empty())
        .ok_or_else(|| BinanceError::Malformed("a movement has no reference".into()))
}

/// A successful USDT deposit: a credit. Reference: `txId`, else `id`.
fn deposit(item: &Value) -> Result<Option<BinanceMovement>, BinanceError> {
    if !is_usdt(item, "coin") || item.get("status").and_then(Value::as_i64) != Some(1) {
        return Ok(None);
    }
    Ok(Some(BinanceMovement {
        kind: BinanceMovementKind::Deposit,
        reference: reference(item, &["txId", "id"])?,
        booked_at: instant_ms(item, "insertTime")?,
        amount_cents: units_to_cents(amount_units(item, "amount")?),
        description: match text(item, "network").filter(|network| !network.is_empty()) {
            Some(network) => format!("USDT deposit ({network})"),
            None => "USDT deposit".to_string(),
        },
    }))
}

/// A completed USDT withdrawal: one debit of the amount plus the network fee
/// (what actually left the account). Reference: `id`.
fn withdrawal(item: &Value) -> Result<Option<BinanceMovement>, BinanceError> {
    if !is_usdt(item, "coin")
        || item.get("status").and_then(Value::as_i64) != Some(STATUS_WITHDRAWAL_COMPLETED)
    {
        return Ok(None);
    }
    let fee = match scalar(item, "transactionFee") {
        Some(raw) => parse_units(&raw)
            .ok_or_else(|| BinanceError::Malformed("transactionFee is not an amount".into()))?,
        None => 0,
    };
    let total = amount_units(item, "amount")?
        .checked_add(fee)
        .ok_or_else(|| BinanceError::Malformed("amount out of range".into()))?;
    let when = text(item, "completeTime")
        .or_else(|| text(item, "applyTime"))
        .and_then(|raw| NaiveDateTime::parse_from_str(raw.trim(), "%Y-%m-%d %H:%M:%S").ok())
        .map(|naive| naive.and_utc())
        .ok_or_else(|| BinanceError::Malformed("a withdrawal has no completion time".into()))?;
    Ok(Some(BinanceMovement {
        kind: BinanceMovementKind::Withdrawal,
        reference: reference(item, &["id"])?,
        booked_at: when,
        amount_cents: -units_to_cents(total),
        description: if fee > 0 {
            "USDT withdrawal (fee included)".to_string()
        } else {
            "USDT withdrawal".to_string()
        },
    }))
}

/// A USDT Binance Pay transaction; the sign of `amount` is the direction.
/// Reference: `orderId`, else `transactionId`.
fn pay(item: &Value) -> Result<Option<BinanceMovement>, BinanceError> {
    if !is_usdt(item, "currency") {
        return Ok(None);
    }
    let units = amount_units(item, "amount")?;
    Ok(Some(BinanceMovement {
        kind: BinanceMovementKind::Pay,
        reference: reference(item, &["orderId", "transactionId"])?,
        booked_at: instant_ms(item, "transactionTime")?,
        amount_cents: units_to_cents(units),
        description: if units < 0 {
            "Binance Pay payment".to_string()
        } else {
            "Binance Pay received".to_string()
        },
    }))
}

/// A completed USDT P2P order: BUY credits and SELL debits the USDT amount.
/// Reference: `orderNumber`. The description carries the fiat side.
fn p2p_order(item: &Value) -> Result<Option<BinanceMovement>, BinanceError> {
    if !is_usdt(item, "asset") || text(item, "orderStatus") != Some(C2C_COMPLETED) {
        return Ok(None);
    }
    let (kind, label, sign) = match text(item, "tradeType") {
        Some("BUY") => (BinanceMovementKind::P2pBuy, "BUY", 1),
        Some("SELL") => (BinanceMovementKind::P2pSell, "SELL", -1),
        _ => return Ok(None),
    };
    let amount = scalar(item, "amount").unwrap_or_default();
    let cents = units_to_cents(amount_units(item, "amount")?);
    let fiat = text(item, "fiat").unwrap_or_default();
    let price = scalar(item, "unitPrice")
        .as_deref()
        .and_then(parse_units)
        .map(|units| {
            let cents = units_to_cents(units);
            format!("{}.{:02}", cents / 100, cents % 100)
        });
    let description = match price {
        Some(price) => format!("P2P {label} {} USDT @ {price} {fiat}", trim_amount(&amount))
            .trim_end()
            .to_string(),
        None => format!("P2P {label} {} USDT", trim_amount(&amount)),
    };
    Ok(Some(BinanceMovement {
        kind,
        reference: reference(item, &["orderNumber"])?,
        booked_at: instant_ms(item, "createTime")?,
        amount_cents: sign * cents,
        description,
    }))
}

/// `"100.00000000"` as `"100"`, `"2.50"` as `"2.5"`.
fn trim_amount(raw: &str) -> String {
    let raw = raw.trim();
    if raw.contains('.') {
        raw.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        raw.to_string()
    }
}

/// Fails closed: a permission counts as enabled unless the response says
/// `false` explicitly (absent, null or not a boolean all mean enabled).
fn flag(body: &Value, field: &str) -> bool {
    body.get(field).and_then(Value::as_bool) != Some(false)
}

#[async_trait]
impl BinanceAccountClient for HttpBinanceClient {
    async fn api_restrictions(
        &self,
        key: &BinanceKey,
    ) -> Result<BinanceRestrictions, BinanceError> {
        let body = self
            .get(key, "/sapi/v1/account/apiRestrictions", &[])
            .await?;
        if !body.is_object() {
            return Err(BinanceError::Malformed(
                "apiRestrictions is not an object".into(),
            ));
        }
        Ok(BinanceRestrictions {
            enable_withdrawals: flag(&body, "enableWithdrawals"),
            enable_internal_transfer: flag(&body, "enableInternalTransfer"),
            permits_universal_transfer: flag(&body, "permitsUniversalTransfer"),
            enable_spot_and_margin_trading: flag(&body, "enableSpotAndMarginTrading"),
            enable_margin: flag(&body, "enableMargin"),
            enable_futures: flag(&body, "enableFutures"),
        })
    }

    async fn usdt_movements(
        &self,
        key: &BinanceKey,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Result<Vec<BinanceMovement>, BinanceError> {
        let wallet = windows(from, to, WALLET_WINDOW_DAYS);
        let c2c = windows(from, to, C2C_WINDOW_DAYS);
        let mut movements = self.deposits(key, &wallet).await?;
        movements.extend(self.withdrawals(key, &wallet).await?);
        movements.extend(self.pay(key, &wallet).await?);
        movements.extend(self.p2p(key, &c2c).await?);
        Ok(movements)
    }
}

/// The adapter used when the server has no Binance client configured.
pub struct UnavailableBinanceClient;

#[async_trait]
impl BinanceAccountClient for UnavailableBinanceClient {
    async fn api_restrictions(&self, _: &BinanceKey) -> Result<BinanceRestrictions, BinanceError> {
        Err(BinanceError::Unavailable("not configured".into()))
    }

    async fn usdt_movements(
        &self,
        _: &BinanceKey,
        _: DateTime<Utc>,
        _: DateTime<Utc>,
    ) -> Result<Vec<BinanceMovement>, BinanceError> {
        Err(BinanceError::Unavailable("not configured".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn windows_cover_the_range_without_gaps_or_overlaps() {
        let from = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let to = Utc.with_ymd_and_hms(2026, 4, 11, 0, 0, 0).unwrap();
        let cut = windows(from, to, 30);
        assert_eq!(cut.first().unwrap().0, from.timestamp_millis());
        assert_eq!(cut.last().unwrap().1, to.timestamp_millis());
        for pair in cut.windows(2) {
            assert_eq!(pair[0].1 + 1, pair[1].0);
        }
        assert!(cut.iter().all(|(a, b)| b - a < 30 * 24 * 3_600_000));
    }
}
