use super::currency::{DEFAULT_CURRENCY_CODE, DEFAULT_CURRENCY_SYMBOL};
use super::locale::Locale;

pub const THEME_DARK: &str = "dark";
pub const THEME_LIGHT: &str = "light";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

impl ThemeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ThemeMode::Dark => THEME_DARK,
            ThemeMode::Light => THEME_LIGHT,
        }
    }

    pub fn parse(value: &str) -> Self {
        if value == THEME_LIGHT {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppSettings {
    pub currency_code: String,
    pub currency_symbol: String,
    pub theme: ThemeMode,
    pub locale: Locale,
    pub issuer_name: String,
    pub issuer_document: String,
    pub issuer_address: String,
    pub issuer_phone: String,
    pub issuer_email: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            currency_code: DEFAULT_CURRENCY_CODE.to_string(),
            currency_symbol: DEFAULT_CURRENCY_SYMBOL.to_string(),
            theme: ThemeMode::Dark,
            locale: Locale::default(),
            issuer_name: String::new(),
            issuer_document: String::new(),
            issuer_address: String::new(),
            issuer_phone: String::new(),
            issuer_email: String::new(),
        }
    }
}
