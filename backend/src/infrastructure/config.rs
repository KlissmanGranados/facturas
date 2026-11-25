use std::collections::HashMap;
use std::path::PathBuf;

use crate::application::users::AdminBootstrap;
use crate::domain::settings::Language;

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
pub const ENV_MAX_UPLOAD_BYTES: &str = "MAX_UPLOAD_BYTES";
pub const ENV_DEFAULT_LOCALE: &str = "DEFAULT_LOCALE";
pub const ENV_ADMIN_USERNAME: &str = "ADMIN_USERNAME";
pub const ENV_ADMIN_PASSWORD: &str = "ADMIN_PASSWORD";
pub const ENV_ADMIN_DISPLAY_NAME: &str = "ADMIN_DISPLAY_NAME";

pub const DEFAULT_JWT_TTL_MINUTES: i64 = 60;
pub const DEFAULT_SESSION_MAX_DAYS: i64 = 30;
pub const DEFAULT_BIND_ADDRESS: &str = "0.0.0.0:8080";
pub const DEFAULT_CORS_ALLOWED_ORIGINS: &str = "http://localhost:8081";
pub const DEFAULT_ATTACHMENTS_DIR: &str = "./storage/attachments";
pub const DEFAULT_EXPORTS_DIR: &str = "./storage/exports";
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
    pub max_upload_bytes: usize,
    pub default_locale: Language,
    pub admin: Option<AdminBootstrap>,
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
            .field("max_upload_bytes", &self.max_upload_bytes)
            .field("default_locale", &self.default_locale)
            .field("admin", &self.admin)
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
        let max_upload_bytes = match get(ENV_MAX_UPLOAD_BYTES) {
            Some(value) => value
                .parse::<usize>()
                .ok()
                .filter(|bytes| *bytes > 0)
                .ok_or(ConfigError::Invalid(ENV_MAX_UPLOAD_BYTES))?,
            None => DEFAULT_MAX_UPLOAD_BYTES,
        };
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
        let admin = match (get(ENV_ADMIN_USERNAME), vars.get(ENV_ADMIN_PASSWORD)) {
            (Some(username), Some(password)) if !password.is_empty() => Some(AdminBootstrap {
                username: username.to_string(),
                password: password.clone(),
                display_name: get(ENV_ADMIN_DISPLAY_NAME).map(str::to_string),
            }),
            _ => None,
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
            max_upload_bytes,
            default_locale,
            admin,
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
        assert_eq!(config.max_upload_bytes, 10_485_760);
        assert_eq!(config.default_locale, Language::Es);
        assert!(config.admin.is_none());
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
    fn origins_and_admin_are_parsed() {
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
        let admin = config.admin.unwrap();
        assert_eq!(admin.username, "root");
        assert_eq!(admin.display_name, None);
    }
}
