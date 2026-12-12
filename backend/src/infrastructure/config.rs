use std::collections::HashMap;
use std::path::PathBuf;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::domain::exchange_rate::CurrencyPair;
use crate::domain::settings::Language;
use crate::infrastructure::binance::DEFAULT_BINANCE_API_URL;
use crate::infrastructure::exchange_rates::{
    DEFAULT_BCV_URL, DEFAULT_BINANCE_P2P_URL, DEFAULT_FRANKFURTER_URL, DEFAULT_TIMEOUT_SECONDS,
};
use crate::infrastructure::mail::{SmtpConfig, SmtpTls};
use crate::infrastructure::microsoft::DEFAULT_AUTHORITY;
use crate::infrastructure::security::passkeys::{DEFAULT_RP_ID, DEFAULT_RP_ORIGIN};
use crate::infrastructure::security::totp::KEY_BYTES;

pub const ENV_DATABASE_URL: &str = "DATABASE_URL";
pub const ENV_JWT_SECRET: &str = "JWT_SECRET";
pub const ENV_JWT_TTL_MINUTES: &str = "JWT_TTL_MINUTES";
pub const ENV_SESSION_MAX_DAYS: &str = "SESSION_MAX_DAYS";
pub const ENV_REFRESH_COOKIE_SECURE: &str = "REFRESH_COOKIE_SECURE";
pub const ENV_TRUST_PROXY_HEADERS: &str = "TRUST_PROXY_HEADERS";
pub const ENV_BIND_ADDRESS: &str = "BIND_ADDRESS";
pub const ENV_CORS_ALLOWED_ORIGINS: &str = "CORS_ALLOWED_ORIGINS";
pub const ENV_ATTACHMENTS_DIR: &str = "ATTACHMENTS_DIR";
pub const ENV_EXPORTS_DIR: &str = "EXPORTS_DIR";
pub const ENV_BACKUPS_DIR: &str = "BACKUPS_DIR";
pub const ENV_PG_DUMP_PATH: &str = "PG_DUMP_PATH";
pub const ENV_PDFTOTEXT_PATH: &str = "PDFTOTEXT_PATH";
pub const ENV_BACKUP_TIMEOUT_MINUTES: &str = "BACKUP_TIMEOUT_MINUTES";
pub const ENV_BCV_RATES_URL: &str = "BCV_RATES_URL";
pub const ENV_FRANKFURTER_URL: &str = "FRANKFURTER_URL";
pub const ENV_BINANCE_P2P_URL: &str = "BINANCE_P2P_URL";
pub const ENV_BINANCE_API_URL: &str = "BINANCE_API_URL";
pub const ENV_EXCHANGE_RATE_TIMEOUT_SECONDS: &str = "EXCHANGE_RATE_TIMEOUT_SECONDS";
pub const ENV_RATE_PAIRS: &str = "RATE_PAIRS";
pub const ENV_RATE_REFRESH_SECONDS: &str = "RATE_REFRESH_SECONDS";
pub const DEFAULT_RATE_PAIRS: &str = "USD/VES,EUR/VES,USD/EUR,USDT/VES";
pub const DEFAULT_RATE_REFRESH_SECONDS: u64 = 600;
pub const ENV_MAX_UPLOAD_BYTES: &str = "MAX_UPLOAD_BYTES";
pub const ENV_DEFAULT_LOCALE: &str = "DEFAULT_LOCALE";
pub const ENV_MFA_ENCRYPTION_KEY: &str = "MFA_ENCRYPTION_KEY";
pub const ENV_SMTP_HOST: &str = "SMTP_HOST";
pub const ENV_SMTP_PORT: &str = "SMTP_PORT";
pub const ENV_SMTP_USERNAME: &str = "SMTP_USERNAME";
pub const ENV_SMTP_PASSWORD: &str = "SMTP_PASSWORD";
pub const ENV_SMTP_FROM: &str = "SMTP_FROM";
pub const ENV_SMTP_TLS: &str = "SMTP_TLS";
pub const ENV_SMTP_ALLOW_PRIVATE_HOSTS: &str = "SMTP_ALLOW_PRIVATE_HOSTS";
pub const ENV_MS_OAUTH_CLIENT_ID: &str = "MS_OAUTH_CLIENT_ID";
pub const ENV_MS_OAUTH_AUTHORITY: &str = "MS_OAUTH_AUTHORITY";
pub const ENV_WEBAUTHN_RP_ID: &str = "WEBAUTHN_RP_ID";
pub const ENV_WEBAUTHN_RP_ORIGIN: &str = "WEBAUTHN_RP_ORIGIN";
pub const ENV_REQUEST_TIMEOUT_SECONDS: &str = "REQUEST_TIMEOUT_SECONDS";
pub const ENV_DB_STATEMENT_TIMEOUT_SECONDS: &str = "DB_STATEMENT_TIMEOUT_SECONDS";
pub const ENV_SMTP_TIMEOUT_SECONDS: &str = "SMTP_TIMEOUT_SECONDS";
pub const ENV_REDIS_URL: &str = "REDIS_URL";
pub const ENV_BANK_SYNC_PAYLOAD_KEY: &str = "BANK_SYNC_PAYLOAD_KEY";
pub const ENV_BANK_SYNC_RUN_TIMEOUT_MINUTES: &str = "BANK_SYNC_RUN_TIMEOUT_MINUTES";
pub const ENV_ADMIN_USERNAME: &str = "ADMIN_USERNAME";
pub const ENV_ADMIN_PASSWORD: &str = "ADMIN_PASSWORD";
pub const ENV_ADMIN_DISPLAY_NAME: &str = "ADMIN_DISPLAY_NAME";

pub const DEFAULT_BANK_SYNC_RUN_TIMEOUT_MINUTES: u64 = 10;
pub const DEFAULT_JWT_TTL_MINUTES: i64 = 60;
pub const DEFAULT_SESSION_MAX_DAYS: i64 = 30;
pub const DEFAULT_BIND_ADDRESS: &str = "0.0.0.0:8080";
pub const DEFAULT_CORS_ALLOWED_ORIGINS: &str = "http://localhost:8081";
pub const DEFAULT_ATTACHMENTS_DIR: &str = "./storage/attachments";
pub const DEFAULT_EXPORTS_DIR: &str = "./storage/exports";
pub const DEFAULT_BACKUPS_DIR: &str = "./storage/backups";
pub const DEFAULT_PG_DUMP_PATH: &str = "pg_dump";
pub const DEFAULT_PDFTOTEXT_PATH: &str = "pdftotext";
pub const DEFAULT_BACKUP_TIMEOUT_MINUTES: u64 = 120;
/// What an ordinary request may take; the long routes have their own bounds.
pub const DEFAULT_REQUEST_TIMEOUT_SECONDS: u64 = 30;
/// What one SQL statement of the request path and the workers may take. It is
/// below the request bound, so a stuck statement fails (and rolls back)
/// before the request is cut.
pub const DEFAULT_DB_STATEMENT_TIMEOUT_SECONDS: u64 = 20;
/// The time allowed to connect to a mail server (the connection attempt only;
/// each delivery is bounded by its caller).
pub const DEFAULT_SMTP_TIMEOUT_SECONDS: u64 = 20;
/// Upper limits: a connection attempt above two minutes is no bound, and a
/// request bound above an hour is no bound.
pub const MAX_SMTP_TIMEOUT_SECONDS: u64 = 120;
pub const MAX_TIMEOUT_SECONDS: u64 = 3600;
pub const DEFAULT_MAX_UPLOAD_BYTES: usize = 10_485_760;
pub const JWT_SECRET_MIN_BYTES: usize = 32;
const ORIGIN_SEPARATOR: char = ',';
const REDACTED: &str = "<redacted>";

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ConfigError {
    #[error("missing required environment variable {0}")]
    Missing(&'static str),
    #[error("environment variable {0} has an invalid value")]
    Invalid(&'static str),
    #[error("environment variable {name} must be at least {min} bytes long")]
    TooShort { name: &'static str, min: usize },
}

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub jwt_secret: String,
    pub jwt_ttl_minutes: i64,
    pub session_max_days: i64,
    pub refresh_cookie_secure: bool,
    pub trust_proxy_headers: bool,
    pub bind_address: String,
    pub cors_allowed_origins: Vec<String>,
    pub attachments_dir: PathBuf,
    pub exports_dir: PathBuf,
    pub backups_dir: PathBuf,
    /// The `pg_dump` binary the backups run (looked up on the PATH when bare).
    pub pg_dump_path: PathBuf,
    /// The poppler `pdftotext` binary that reads PDF bank statements.
    pub pdftotext_path: PathBuf,
    /// Longest a backup may run before it is killed and failed.
    pub backup_timeout_minutes: u64,
    /// Page the BCV rates are read from.
    pub bcv_rates_url: String,
    /// Base URL of the Frankfurter API.
    pub frankfurter_url: String,
    /// Binance P2P advertisement search endpoint (public, undocumented).
    pub binance_p2p_url: String,
    /// Binance REST API base URL (signed, read-only account endpoints).
    pub binance_api_url: String,
    /// Longest one exchange-rate request may take.
    pub exchange_rate_timeout_seconds: u64,
    /// Pairs the background job keeps fresh.
    pub rate_pairs: Vec<CurrencyPair>,
    /// Seconds between two refresh cycles.
    pub rate_refresh_seconds: u64,
    pub max_upload_bytes: usize,
    /// Longest an ordinary request may take (the long routes have their own).
    pub request_timeout_seconds: u64,
    /// Longest one SQL statement of the request path and the workers may take.
    pub db_statement_timeout_seconds: u64,
    /// The time allowed to connect to a mail server, for every outbound SMTP
    /// session (the connection attempt only; each delivery is bounded by its
    /// caller).
    pub smtp_timeout_seconds: u64,
    pub default_locale: Language,
    /// The removed `ADMIN_*` bootstrap variables are still set; they are ignored.
    pub ignored_admin_env: Vec<&'static str>,
    pub mfa_encryption_key: Option<[u8; KEY_BYTES]>,
    pub smtp: Option<SmtpConfig>,
    /// Accounts may point their own SMTP at private/loopback addresses.
    pub smtp_allow_private_hosts: bool,
    /// Public client id of the Microsoft app that connects personal Outlook
    /// mailboxes (device code flow). Without it that option is unavailable.
    pub ms_oauth_client_id: Option<String>,
    pub ms_oauth_authority: String,
    /// WebAuthn relying party id: the domain passkeys are bound to.
    pub webauthn_rp_id: String,
    /// Exact origin of the web app that registers and uses passkeys.
    pub webauthn_rp_origin: String,
    /// Redis the bank-sync queue lives in; without it (and the payload key)
    /// the automation is unavailable.
    pub redis_url: Option<String>,
    /// AES-256 key of the bank-sync queue payloads (contract C2).
    pub bank_sync_payload_key: Option<[u8; KEY_BYTES]>,
    /// Minutes a run may wait for its result before it is failed.
    pub bank_sync_run_timeout_minutes: u64,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &REDACTED)
            .field("jwt_secret", &REDACTED)
            .field("jwt_ttl_minutes", &self.jwt_ttl_minutes)
            .field("session_max_days", &self.session_max_days)
            .field("refresh_cookie_secure", &self.refresh_cookie_secure)
            .field("trust_proxy_headers", &self.trust_proxy_headers)
            .field("bind_address", &self.bind_address)
            .field("cors_allowed_origins", &self.cors_allowed_origins)
            .field("attachments_dir", &self.attachments_dir)
            .field("exports_dir", &self.exports_dir)
            .field("backups_dir", &self.backups_dir)
            .field("pg_dump_path", &self.pg_dump_path)
            .field("pdftotext_path", &self.pdftotext_path)
            .field("backup_timeout_minutes", &self.backup_timeout_minutes)
            .field("bcv_rates_url", &self.bcv_rates_url)
            .field("frankfurter_url", &self.frankfurter_url)
            .field("binance_p2p_url", &self.binance_p2p_url)
            .field("binance_api_url", &self.binance_api_url)
            .field(
                "exchange_rate_timeout_seconds",
                &self.exchange_rate_timeout_seconds,
            )
            .field("rate_pairs", &self.rate_pairs)
            .field("rate_refresh_seconds", &self.rate_refresh_seconds)
            .field("max_upload_bytes", &self.max_upload_bytes)
            .field("request_timeout_seconds", &self.request_timeout_seconds)
            .field(
                "db_statement_timeout_seconds",
                &self.db_statement_timeout_seconds,
            )
            .field("smtp_timeout_seconds", &self.smtp_timeout_seconds)
            .field("default_locale", &self.default_locale)
            .field("ignored_admin_env", &self.ignored_admin_env)
            .field(
                "mfa_encryption_key",
                &self.mfa_encryption_key.map(|_| REDACTED),
            )
            .field("smtp", &self.smtp)
            .field("smtp_allow_private_hosts", &self.smtp_allow_private_hosts)
            .field("ms_oauth_client_id", &self.ms_oauth_client_id)
            .field("ms_oauth_authority", &self.ms_oauth_authority)
            .field("webauthn_rp_id", &self.webauthn_rp_id)
            .field("webauthn_rp_origin", &self.webauthn_rp_origin)
            .field("redis_url", &self.redis_url.as_ref().map(|_| REDACTED))
            .field(
                "bank_sync_payload_key",
                &self.bank_sync_payload_key.map(|_| REDACTED),
            )
            .field(
                "bank_sync_run_timeout_minutes",
                &self.bank_sync_run_timeout_minutes,
            )
            .finish()
    }
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_map(&std::env::vars().collect())
    }

    pub fn from_map(vars: &HashMap<String, String>) -> Result<Self, ConfigError> {
        let get = |name: &str| {
            vars.get(name)
                .map(|value| value.trim())
                .filter(|value| !value.is_empty())
        };
        let required = |name: &'static str| {
            get(name)
                .map(str::to_string)
                .ok_or(ConfigError::Missing(name))
        };
        let jwt_secret = required(ENV_JWT_SECRET)?;
        if jwt_secret.len() < JWT_SECRET_MIN_BYTES {
            return Err(ConfigError::TooShort {
                name: ENV_JWT_SECRET,
                min: JWT_SECRET_MIN_BYTES,
            });
        }
        let jwt_ttl_minutes = match get(ENV_JWT_TTL_MINUTES) {
            Some(value) => value
                .parse::<i64>()
                .ok()
                .filter(|minutes| *minutes > 0)
                .ok_or(ConfigError::Invalid(ENV_JWT_TTL_MINUTES))?,
            None => DEFAULT_JWT_TTL_MINUTES,
        };
        let session_max_days = match get(ENV_SESSION_MAX_DAYS) {
            Some(value) => value
                .parse::<i64>()
                .ok()
                .filter(|days| *days > 0)
                .ok_or(ConfigError::Invalid(ENV_SESSION_MAX_DAYS))?,
            None => DEFAULT_SESSION_MAX_DAYS,
        };
        let flag = |name: &'static str, default: bool| match get(name) {
            Some(value) => match value.to_lowercase().as_str() {
                "true" | "1" => Ok(true),
                "false" | "0" => Ok(false),
                _ => Err(ConfigError::Invalid(name)),
            },
            None => Ok(default),
        };
        let refresh_cookie_secure = flag(ENV_REFRESH_COOKIE_SECURE, true)?;
        let trust_proxy_headers = flag(ENV_TRUST_PROXY_HEADERS, false)?;
        let smtp_allow_private_hosts = flag(ENV_SMTP_ALLOW_PRIVATE_HOSTS, false)?;
        let backup_timeout_minutes = match get(ENV_BACKUP_TIMEOUT_MINUTES) {
            Some(value) => value
                .parse::<u64>()
                .ok()
                .filter(|minutes| *minutes > 0)
                .ok_or(ConfigError::Invalid(ENV_BACKUP_TIMEOUT_MINUTES))?,
            None => DEFAULT_BACKUP_TIMEOUT_MINUTES,
        };
        let url = |name: &'static str, default: &str| match get(name) {
            Some(value) => reqwest::Url::parse(value)
                .ok()
                .filter(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
                .map(|_| value.to_string())
                .ok_or(ConfigError::Invalid(name)),
            None => Ok(default.to_string()),
        };
        let webauthn_rp_origin = url(ENV_WEBAUTHN_RP_ORIGIN, DEFAULT_RP_ORIGIN)?;
        let bcv_rates_url = url(ENV_BCV_RATES_URL, DEFAULT_BCV_URL)?;
        let frankfurter_url = url(ENV_FRANKFURTER_URL, DEFAULT_FRANKFURTER_URL)?;
        let binance_p2p_url = url(ENV_BINANCE_P2P_URL, DEFAULT_BINANCE_P2P_URL)?;
        let binance_api_url = url(ENV_BINANCE_API_URL, DEFAULT_BINANCE_API_URL)?;
        let exchange_rate_timeout_seconds = match get(ENV_EXCHANGE_RATE_TIMEOUT_SECONDS) {
            Some(value) => value
                .parse::<u64>()
                .ok()
                .filter(|seconds| *seconds > 0)
                .ok_or(ConfigError::Invalid(ENV_EXCHANGE_RATE_TIMEOUT_SECONDS))?,
            None => DEFAULT_TIMEOUT_SECONDS,
        };
        let rate_pairs = get(ENV_RATE_PAIRS)
            .unwrap_or(DEFAULT_RATE_PAIRS)
            .split(',')
            .map(|pair| CurrencyPair::parse_slash(pair).ok())
            .collect::<Option<Vec<_>>>()
            .filter(|pairs| !pairs.is_empty())
            .ok_or(ConfigError::Invalid(ENV_RATE_PAIRS))?;
        let rate_refresh_seconds = match get(ENV_RATE_REFRESH_SECONDS) {
            Some(value) => value
                .parse::<u64>()
                .ok()
                .filter(|seconds| *seconds > 0)
                .ok_or(ConfigError::Invalid(ENV_RATE_REFRESH_SECONDS))?,
            None => DEFAULT_RATE_REFRESH_SECONDS,
        };
        let max_upload_bytes = match get(ENV_MAX_UPLOAD_BYTES) {
            Some(value) => value
                .parse::<usize>()
                .ok()
                .filter(|bytes| *bytes > 0)
                .ok_or(ConfigError::Invalid(ENV_MAX_UPLOAD_BYTES))?,
            None => DEFAULT_MAX_UPLOAD_BYTES,
        };
        let seconds = |name: &'static str, default: u64, max: u64| match get(name) {
            Some(value) => value
                .parse::<u64>()
                .ok()
                .filter(|seconds| (1..=max).contains(seconds))
                .ok_or(ConfigError::Invalid(name)),
            None => Ok(default),
        };
        let request_timeout_seconds = seconds(
            ENV_REQUEST_TIMEOUT_SECONDS,
            DEFAULT_REQUEST_TIMEOUT_SECONDS,
            MAX_TIMEOUT_SECONDS,
        )?;
        let db_statement_timeout_seconds = seconds(
            ENV_DB_STATEMENT_TIMEOUT_SECONDS,
            DEFAULT_DB_STATEMENT_TIMEOUT_SECONDS,
            MAX_TIMEOUT_SECONDS,
        )?;
        let smtp_timeout_seconds = seconds(
            ENV_SMTP_TIMEOUT_SECONDS,
            DEFAULT_SMTP_TIMEOUT_SECONDS,
            MAX_SMTP_TIMEOUT_SECONDS,
        )?;
        let default_locale = match get(ENV_DEFAULT_LOCALE) {
            Some(value) => Language::parse(&value.to_lowercase())
                .ok_or(ConfigError::Invalid(ENV_DEFAULT_LOCALE))?,
            None => Language::default(),
        };
        let cors_allowed_origins = get(ENV_CORS_ALLOWED_ORIGINS)
            .unwrap_or(DEFAULT_CORS_ALLOWED_ORIGINS)
            .split(ORIGIN_SEPARATOR)
            .map(str::trim)
            .filter(|origin| !origin.is_empty())
            .map(str::to_string)
            .collect();
        let ignored_admin_env = [
            ENV_ADMIN_USERNAME,
            ENV_ADMIN_PASSWORD,
            ENV_ADMIN_DISPLAY_NAME,
        ]
        .into_iter()
        .filter(|name| get(name).is_some())
        .collect();
        let mfa_encryption_key = match get(ENV_MFA_ENCRYPTION_KEY) {
            Some(value) => Some(
                STANDARD
                    .decode(value)
                    .ok()
                    .and_then(|bytes| <[u8; KEY_BYTES]>::try_from(bytes).ok())
                    .ok_or(ConfigError::Invalid(ENV_MFA_ENCRYPTION_KEY))?,
            ),
            None => None,
        };
        let bank_sync_payload_key = match get(ENV_BANK_SYNC_PAYLOAD_KEY) {
            Some(value) => Some(
                STANDARD
                    .decode(value)
                    .ok()
                    .and_then(|bytes| <[u8; KEY_BYTES]>::try_from(bytes).ok())
                    .ok_or(ConfigError::Invalid(ENV_BANK_SYNC_PAYLOAD_KEY))?,
            ),
            None => None,
        };
        let bank_sync_run_timeout_minutes = match get(ENV_BANK_SYNC_RUN_TIMEOUT_MINUTES) {
            Some(value) => value
                .parse::<u64>()
                .ok()
                .filter(|minutes| *minutes > 0)
                .ok_or(ConfigError::Invalid(ENV_BANK_SYNC_RUN_TIMEOUT_MINUTES))?,
            None => DEFAULT_BANK_SYNC_RUN_TIMEOUT_MINUTES,
        };
        let smtp = match get(ENV_SMTP_HOST) {
            Some(host) => {
                let tls = match get(ENV_SMTP_TLS) {
                    Some(value) => SmtpTls::parse(&value.to_lowercase())
                        .ok_or(ConfigError::Invalid(ENV_SMTP_TLS))?,
                    None => SmtpTls::default(),
                };
                let port = match get(ENV_SMTP_PORT) {
                    Some(value) => value
                        .parse::<u16>()
                        .ok()
                        .filter(|port| *port > 0)
                        .ok_or(ConfigError::Invalid(ENV_SMTP_PORT))?,
                    None => tls.default_port(),
                };
                Some(SmtpConfig {
                    host: host.to_string(),
                    port,
                    username: get(ENV_SMTP_USERNAME).map(str::to_string),
                    password: vars
                        .get(ENV_SMTP_PASSWORD)
                        .filter(|password| !password.is_empty())
                        .cloned(),
                    from: required(ENV_SMTP_FROM)?,
                    tls,
                })
            }
            None => None,
        };
        Ok(Self {
            database_url: required(ENV_DATABASE_URL)?,
            jwt_secret,
            jwt_ttl_minutes,
            session_max_days,
            refresh_cookie_secure,
            trust_proxy_headers,
            bind_address: get(ENV_BIND_ADDRESS)
                .unwrap_or(DEFAULT_BIND_ADDRESS)
                .to_string(),
            cors_allowed_origins,
            attachments_dir: PathBuf::from(
                get(ENV_ATTACHMENTS_DIR).unwrap_or(DEFAULT_ATTACHMENTS_DIR),
            ),
            exports_dir: PathBuf::from(get(ENV_EXPORTS_DIR).unwrap_or(DEFAULT_EXPORTS_DIR)),
            backups_dir: PathBuf::from(get(ENV_BACKUPS_DIR).unwrap_or(DEFAULT_BACKUPS_DIR)),
            pg_dump_path: PathBuf::from(get(ENV_PG_DUMP_PATH).unwrap_or(DEFAULT_PG_DUMP_PATH)),
            pdftotext_path: PathBuf::from(
                get(ENV_PDFTOTEXT_PATH).unwrap_or(DEFAULT_PDFTOTEXT_PATH),
            ),
            backup_timeout_minutes,
            bcv_rates_url,
            frankfurter_url,
            binance_p2p_url,
            binance_api_url,
            exchange_rate_timeout_seconds,
            rate_pairs,
            rate_refresh_seconds,
            max_upload_bytes,
            request_timeout_seconds,
            db_statement_timeout_seconds,
            smtp_timeout_seconds,
            default_locale,
            ignored_admin_env,
            mfa_encryption_key,
            smtp,
            smtp_allow_private_hosts,
            ms_oauth_client_id: get(ENV_MS_OAUTH_CLIENT_ID).map(str::to_string),
            ms_oauth_authority: get(ENV_MS_OAUTH_AUTHORITY)
                .unwrap_or(DEFAULT_AUTHORITY)
                .trim_end_matches('/')
                .to_string(),
            webauthn_rp_id: get(ENV_WEBAUTHN_RP_ID).unwrap_or(DEFAULT_RP_ID).to_string(),
            webauthn_rp_origin: webauthn_rp_origin.trim_end_matches('/').to_string(),
            redis_url: get(ENV_REDIS_URL).map(str::to_string),
            bank_sync_payload_key,
            bank_sync_run_timeout_minutes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "0123456789abcdef0123456789abcdef";

    fn vars(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn defaults_follow_the_contract() {
        let config = Config::from_map(&vars(&[
            (ENV_DATABASE_URL, "postgres://x"),
            (ENV_JWT_SECRET, SECRET),
        ]))
        .unwrap();
        assert_eq!(config.jwt_ttl_minutes, 60);
        assert_eq!(config.session_max_days, 30);
        assert!(config.refresh_cookie_secure);
        assert!(!config.trust_proxy_headers);
        assert_eq!(config.bind_address, "0.0.0.0:8080");
        assert_eq!(config.cors_allowed_origins, vec!["http://localhost:8081"]);
        assert_eq!(
            config.attachments_dir,
            PathBuf::from("./storage/attachments")
        );
        assert_eq!(config.exports_dir, PathBuf::from("./storage/exports"));
        assert_eq!(config.backups_dir, PathBuf::from("./storage/backups"));
        assert_eq!(config.pg_dump_path, PathBuf::from("pg_dump"));
        assert_eq!(config.pdftotext_path, PathBuf::from("pdftotext"));
        assert_eq!(config.binance_api_url, "https://api.binance.com");
        assert_eq!(config.bcv_rates_url, "https://www.bcv.org.ve/");
        assert_eq!(config.frankfurter_url, "https://api.frankfurter.dev/v1");
        assert_eq!(
            config.binance_p2p_url,
            "https://p2p.binance.com/bapi/c2c/v2/friendly/c2c/adv/search"
        );
        assert_eq!(config.exchange_rate_timeout_seconds, 8);
        assert_eq!(config.rate_refresh_seconds, 600);
        let pairs: Vec<_> = config
            .rate_pairs
            .iter()
            .map(|pair| format!("{}/{}", pair.from(), pair.to()))
            .collect();
        assert_eq!(pairs, ["USD/VES", "EUR/VES", "USD/EUR", "USDT/VES"]);
        assert_eq!(config.max_upload_bytes, 10_485_760);
        assert_eq!(config.default_locale, Language::Es);
        assert!(config.ignored_admin_env.is_empty());
        assert!(config.mfa_encryption_key.is_none());
        assert!(config.smtp.is_none());
    }

    #[test]
    fn the_time_bounds_have_safe_defaults_and_reject_invalid_values() {
        let base = [(ENV_DATABASE_URL, "x"), (ENV_JWT_SECRET, SECRET)];
        let config = Config::from_map(&vars(&base)).unwrap();
        assert_eq!(config.request_timeout_seconds, 30);
        assert_eq!(config.db_statement_timeout_seconds, 20);
        assert_eq!(config.smtp_timeout_seconds, 20);
        let mut pairs = base.to_vec();
        pairs.extend([
            (ENV_REQUEST_TIMEOUT_SECONDS, "45"),
            (ENV_DB_STATEMENT_TIMEOUT_SECONDS, "10"),
            (ENV_SMTP_TIMEOUT_SECONDS, "15"),
        ]);
        let config = Config::from_map(&vars(&pairs)).unwrap();
        assert_eq!(config.request_timeout_seconds, 45);
        assert_eq!(config.db_statement_timeout_seconds, 10);
        assert_eq!(config.smtp_timeout_seconds, 15);
        let shown = format!("{config:?}");
        assert!(shown.contains("request_timeout_seconds: 45"), "{shown}");
        for (name, bad) in [
            (ENV_REQUEST_TIMEOUT_SECONDS, "0"),
            (ENV_REQUEST_TIMEOUT_SECONDS, "-1"),
            (ENV_REQUEST_TIMEOUT_SECONDS, "soon"),
            (ENV_REQUEST_TIMEOUT_SECONDS, "3601"),
            (ENV_DB_STATEMENT_TIMEOUT_SECONDS, "0"),
            (ENV_DB_STATEMENT_TIMEOUT_SECONDS, "1.5"),
            (ENV_DB_STATEMENT_TIMEOUT_SECONDS, "3601"),
            (ENV_SMTP_TIMEOUT_SECONDS, "0"),
            (ENV_SMTP_TIMEOUT_SECONDS, "abc"),
            (ENV_SMTP_TIMEOUT_SECONDS, "121"),
        ] {
            let mut pairs = base.to_vec();
            pairs.push((name, bad));
            assert_eq!(
                Config::from_map(&vars(&pairs)).unwrap_err(),
                ConfigError::Invalid(name),
                "{name}={bad}"
            );
        }
    }

    #[test]
    fn backup_settings_can_be_overridden() {
        let config = Config::from_map(&vars(&[
            (ENV_DATABASE_URL, "postgres://x"),
            (ENV_JWT_SECRET, SECRET),
            (ENV_BACKUPS_DIR, "/data/backups"),
            (ENV_PG_DUMP_PATH, "/usr/lib/postgresql/17/bin/pg_dump"),
            (ENV_BACKUP_TIMEOUT_MINUTES, "30"),
        ]))
        .unwrap();
        assert_eq!(config.backup_timeout_minutes, 30);
        assert_eq!(config.backups_dir, PathBuf::from("/data/backups"));
        assert_eq!(
            config.pg_dump_path,
            PathBuf::from("/usr/lib/postgresql/17/bin/pg_dump")
        );
        let shown = format!("{config:?}");
        assert!(shown.contains("/data/backups") && shown.contains("pg_dump"));
        assert!(shown.contains("backup_timeout_minutes: 30"));
    }

    #[test]
    fn backup_timeout_defaults_to_two_hours_and_must_be_positive() {
        let base = [(ENV_DATABASE_URL, "x"), (ENV_JWT_SECRET, SECRET)];
        assert_eq!(
            Config::from_map(&vars(&base))
                .unwrap()
                .backup_timeout_minutes,
            120
        );
        for bad in ["0", "-5", "abc"] {
            let mut pairs = base.to_vec();
            pairs.push((ENV_BACKUP_TIMEOUT_MINUTES, bad));
            assert_eq!(
                Config::from_map(&vars(&pairs)).unwrap_err(),
                ConfigError::Invalid(ENV_BACKUP_TIMEOUT_MINUTES)
            );
        }
    }

    #[test]
    fn mfa_key_and_smtp_are_optional_and_validated() {
        let base = [(ENV_DATABASE_URL, "x"), (ENV_JWT_SECRET, SECRET)];
        let with = |extra: &[(&str, &str)]| {
            let mut pairs = base.to_vec();
            pairs.extend_from_slice(extra);
            Config::from_map(&vars(&pairs))
        };
        let key = STANDARD.encode([9u8; KEY_BYTES]);
        assert_eq!(
            with(&[(ENV_MFA_ENCRYPTION_KEY, &key)])
                .unwrap()
                .mfa_encryption_key,
            Some([9u8; KEY_BYTES])
        );
        for bad in ["not base64!", &STANDARD.encode([1u8; 16])] {
            assert_eq!(
                with(&[(ENV_MFA_ENCRYPTION_KEY, bad)]).unwrap_err(),
                ConfigError::Invalid(ENV_MFA_ENCRYPTION_KEY)
            );
        }
        let smtp = with(&[
            (ENV_SMTP_HOST, "smtp.example.com"),
            (ENV_SMTP_FROM, "Facturador <no-reply@example.com>"),
            (ENV_SMTP_USERNAME, "user"),
            (ENV_SMTP_PASSWORD, "secret"),
        ])
        .unwrap()
        .smtp
        .unwrap();
        assert_eq!((smtp.port, smtp.tls), (587, SmtpTls::StartTls));
        assert_eq!(smtp.password.as_deref(), Some("secret"));
        assert!(!format!("{smtp:?}").contains("secret"));
        let implicit = with(&[
            (ENV_SMTP_HOST, "h"),
            (ENV_SMTP_FROM, "a@b.co"),
            (ENV_SMTP_TLS, "TLS"),
        ])
        .unwrap()
        .smtp
        .unwrap();
        assert_eq!((implicit.port, implicit.tls), (465, SmtpTls::Implicit));
        assert_eq!(
            with(&[(ENV_SMTP_HOST, "h")]).unwrap_err(),
            ConfigError::Missing(ENV_SMTP_FROM)
        );
        assert_eq!(
            with(&[
                (ENV_SMTP_HOST, "h"),
                (ENV_SMTP_FROM, "a@b.co"),
                (ENV_SMTP_TLS, "ssl")
            ])
            .unwrap_err(),
            ConfigError::Invalid(ENV_SMTP_TLS)
        );
    }

    #[test]
    fn required_values_and_secret_length_are_enforced() {
        assert_eq!(
            Config::from_map(&vars(&[(ENV_JWT_SECRET, SECRET)])).unwrap_err(),
            ConfigError::Missing(ENV_DATABASE_URL)
        );
        assert_eq!(
            Config::from_map(&vars(&[(ENV_DATABASE_URL, "x"), (ENV_JWT_SECRET, "short")]))
                .unwrap_err(),
            ConfigError::TooShort {
                name: ENV_JWT_SECRET,
                min: JWT_SECRET_MIN_BYTES
            }
        );
        assert_eq!(
            Config::from_map(&vars(&[
                (ENV_DATABASE_URL, "x"),
                (ENV_JWT_SECRET, SECRET),
                (ENV_DEFAULT_LOCALE, "fr")
            ]))
            .unwrap_err(),
            ConfigError::Invalid(ENV_DEFAULT_LOCALE)
        );
    }

    #[test]
    fn session_and_proxy_options_are_parsed_and_validated() {
        let base = [(ENV_DATABASE_URL, "x"), (ENV_JWT_SECRET, SECRET)];
        let with = |extra: (&str, &str)| {
            let mut pairs = base.to_vec();
            pairs.push(extra);
            Config::from_map(&vars(&pairs))
        };
        let config = with((ENV_SESSION_MAX_DAYS, "7")).unwrap();
        assert_eq!(config.session_max_days, 7);
        assert!(
            !with((ENV_REFRESH_COOKIE_SECURE, "false"))
                .unwrap()
                .refresh_cookie_secure
        );
        assert!(
            with((ENV_TRUST_PROXY_HEADERS, "TRUE"))
                .unwrap()
                .trust_proxy_headers
        );
        assert_eq!(
            with((ENV_SESSION_MAX_DAYS, "0")).unwrap_err(),
            ConfigError::Invalid(ENV_SESSION_MAX_DAYS)
        );
        assert_eq!(
            with((ENV_TRUST_PROXY_HEADERS, "maybe")).unwrap_err(),
            ConfigError::Invalid(ENV_TRUST_PROXY_HEADERS)
        );
    }

    #[test]
    fn private_smtp_hosts_are_refused_unless_the_flag_allows_them() {
        let base = [(ENV_DATABASE_URL, "x"), (ENV_JWT_SECRET, SECRET)];
        let with = |extra: &[(&str, &str)]| Config::from_map(&vars(&[&base[..], extra].concat()));
        assert!(!with(&[]).unwrap().smtp_allow_private_hosts);
        assert!(
            with(&[(ENV_SMTP_ALLOW_PRIVATE_HOSTS, "true")])
                .unwrap()
                .smtp_allow_private_hosts
        );
        assert_eq!(
            with(&[(ENV_SMTP_ALLOW_PRIVATE_HOSTS, "maybe")]).unwrap_err(),
            ConfigError::Invalid(ENV_SMTP_ALLOW_PRIVATE_HOSTS)
        );
    }

    #[test]
    fn microsoft_oauth_is_optional_with_a_default_authority() {
        let base = [(ENV_DATABASE_URL, "x"), (ENV_JWT_SECRET, SECRET)];
        let with = |extra: &[(&str, &str)]| Config::from_map(&vars(&[&base[..], extra].concat()));
        let config = with(&[]).unwrap();
        assert_eq!(config.ms_oauth_client_id, None);
        assert_eq!(config.ms_oauth_authority, DEFAULT_AUTHORITY);
        let config = with(&[
            (ENV_MS_OAUTH_CLIENT_ID, " abc "),
            (ENV_MS_OAUTH_AUTHORITY, "http://127.0.0.1:9/oauth2/v2.0/"),
        ])
        .unwrap();
        assert_eq!(config.ms_oauth_client_id.as_deref(), Some("abc"));
        assert_eq!(config.ms_oauth_authority, "http://127.0.0.1:9/oauth2/v2.0");
    }

    #[test]
    fn webauthn_relying_party_defaults_to_localhost_and_validates_the_origin() {
        let base = [(ENV_DATABASE_URL, "x"), (ENV_JWT_SECRET, SECRET)];
        let with = |extra: &[(&str, &str)]| Config::from_map(&vars(&[&base[..], extra].concat()));
        let config = with(&[]).unwrap();
        assert_eq!(config.webauthn_rp_id, "localhost");
        assert_eq!(config.webauthn_rp_origin, "http://localhost:8081");
        let config = with(&[
            (ENV_WEBAUTHN_RP_ID, " facturas.example.com "),
            (ENV_WEBAUTHN_RP_ORIGIN, "https://app.facturas.example.com/"),
        ])
        .unwrap();
        assert_eq!(config.webauthn_rp_id, "facturas.example.com");
        assert_eq!(
            config.webauthn_rp_origin,
            "https://app.facturas.example.com"
        );
        assert_eq!(
            with(&[(ENV_WEBAUTHN_RP_ORIGIN, "not a url")]).unwrap_err(),
            ConfigError::Invalid(ENV_WEBAUTHN_RP_ORIGIN)
        );
    }

    #[test]
    fn origins_are_parsed_and_removed_admin_variables_are_reported() {
        let config = Config::from_map(&vars(&[
            (ENV_DATABASE_URL, "x"),
            (ENV_JWT_SECRET, SECRET),
            (ENV_CORS_ALLOWED_ORIGINS, "http://a, http://b ,"),
            (ENV_ADMIN_USERNAME, "root"),
            (ENV_ADMIN_PASSWORD, "root-password"),
            (ENV_DEFAULT_LOCALE, "EN"),
        ]))
        .unwrap();
        assert_eq!(config.cors_allowed_origins, vec!["http://a", "http://b"]);
        assert_eq!(config.default_locale, Language::En);
        assert_eq!(
            config.ignored_admin_env,
            vec![ENV_ADMIN_USERNAME, ENV_ADMIN_PASSWORD]
        );
    }

    #[test]
    fn rate_pairs_and_refresh_interval_are_configurable_and_validated() {
        let base = [(ENV_DATABASE_URL, "postgres://x"), (ENV_JWT_SECRET, SECRET)];
        let with = |extra: &[(&str, &str)]| Config::from_map(&vars(&[&base[..], extra].concat()));
        let config = with(&[
            (ENV_RATE_PAIRS, "usd/ves, eur/usd"),
            (ENV_RATE_REFRESH_SECONDS, "60"),
        ])
        .unwrap();
        assert_eq!(config.rate_pairs.len(), 2);
        assert_eq!(config.rate_pairs[1].from(), "EUR");
        assert_eq!(config.rate_refresh_seconds, 60);
        for (name, value) in [
            (ENV_RATE_PAIRS, "USDVES"),
            (ENV_RATE_PAIRS, "USD/USD"),
            (ENV_RATE_PAIRS, "USD/VES,"),
            (ENV_RATE_REFRESH_SECONDS, "0"),
            (ENV_RATE_REFRESH_SECONDS, "soon"),
        ] {
            assert_eq!(
                with(&[(name, value)]).unwrap_err(),
                ConfigError::Invalid(name),
                "{name}={value}"
            );
        }
    }

    #[test]
    fn exchange_rate_sources_are_configurable_and_validated() {
        let base = [(ENV_DATABASE_URL, "postgres://x"), (ENV_JWT_SECRET, SECRET)];
        let with = |extra: &[(&str, &str)]| Config::from_map(&vars(&[&base[..], extra].concat()));
        let config = with(&[
            (ENV_BCV_RATES_URL, "http://127.0.0.1:9000/bcv"),
            (ENV_FRANKFURTER_URL, "http://127.0.0.1:9001"),
            (ENV_BINANCE_P2P_URL, "http://127.0.0.1:9002/p2p"),
            (ENV_BINANCE_API_URL, "http://127.0.0.1:9003"),
            (ENV_EXCHANGE_RATE_TIMEOUT_SECONDS, "3"),
        ])
        .unwrap();
        assert_eq!(config.bcv_rates_url, "http://127.0.0.1:9000/bcv");
        assert_eq!(config.frankfurter_url, "http://127.0.0.1:9001");
        assert_eq!(config.binance_p2p_url, "http://127.0.0.1:9002/p2p");
        assert_eq!(config.binance_api_url, "http://127.0.0.1:9003");
        assert_eq!(config.exchange_rate_timeout_seconds, 3);
        for (name, value) in [
            (ENV_BCV_RATES_URL, "not a url"),
            (ENV_BCV_RATES_URL, "ftp://example.com"),
            (ENV_FRANKFURTER_URL, ""),
            (ENV_EXCHANGE_RATE_TIMEOUT_SECONDS, "0"),
            (ENV_EXCHANGE_RATE_TIMEOUT_SECONDS, "soon"),
        ] {
            let result = with(&[(name, value)]);
            if value.is_empty() {
                assert!(result.is_ok());
            } else {
                assert_eq!(
                    result.unwrap_err(),
                    ConfigError::Invalid(name),
                    "{name}={value}"
                );
            }
        }
    }

    #[test]
    fn bank_sync_settings_are_optional_and_validated() {
        let base = [(ENV_DATABASE_URL, "postgres://x"), (ENV_JWT_SECRET, SECRET)];
        let config = Config::from_map(&vars(&base)).unwrap();
        assert_eq!(config.redis_url, None);
        assert_eq!(config.bank_sync_payload_key, None);
        assert_eq!(config.bank_sync_run_timeout_minutes, 10);
        let key = STANDARD.encode([7u8; 32]);
        let mut pairs = base.to_vec();
        pairs.extend([
            (ENV_REDIS_URL, "redis://:pw@redis:6379"),
            (ENV_BANK_SYNC_PAYLOAD_KEY, key.as_str()),
            (ENV_BANK_SYNC_RUN_TIMEOUT_MINUTES, "20"),
        ]);
        let config = Config::from_map(&vars(&pairs)).unwrap();
        assert_eq!(config.bank_sync_payload_key, Some([7u8; 32]));
        assert_eq!(config.bank_sync_run_timeout_minutes, 20);
        let debug = format!("{config:?}");
        assert!(!debug.contains("pw@") && !debug.contains(&key));
        let short = STANDARD.encode([1u8; 16]);
        let mut bad = base.to_vec();
        bad.push((ENV_BANK_SYNC_PAYLOAD_KEY, short.as_str()));
        assert_eq!(
            Config::from_map(&vars(&bad)).unwrap_err(),
            ConfigError::Invalid(ENV_BANK_SYNC_PAYLOAD_KEY)
        );
    }
}
