use super::error::{DomainResult, ErrorCode};

pub const DEFAULT_CURRENCY_CODE: &str = "USD";
pub const DEFAULT_CURRENCY_SYMBOL: &str = "$";
const THEME_DARK: &str = "dark";
const THEME_LIGHT: &str = "light";
const LANGUAGE_ES: &str = "es";
const LANGUAGE_EN: &str = "en";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

impl Theme {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => THEME_DARK,
            Self::Light => THEME_LIGHT,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            THEME_DARK => Some(Self::Dark),
            THEME_LIGHT => Some(Self::Light),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Language {
    #[default]
    Es,
    En,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::Es, Language::En];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Es => LANGUAGE_ES,
            Self::En => LANGUAGE_EN,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            LANGUAGE_ES => Some(Self::Es),
            LANGUAGE_EN => Some(Self::En),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub currency_code: String,
    pub currency_symbol: String,
    pub theme: Theme,
    pub locale: Language,
    pub issuer_name: String,
    pub issuer_document: String,
    pub issuer_address: String,
    pub issuer_phone: String,
    pub issuer_email: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            currency_code: DEFAULT_CURRENCY_CODE.to_string(),
            currency_symbol: DEFAULT_CURRENCY_SYMBOL.to_string(),
            theme: Theme::default(),
            locale: Language::default(),
            issuer_name: String::new(),
            issuer_document: String::new(),
            issuer_address: String::new(),
            issuer_phone: String::new(),
            issuer_email: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SettingsInput {
    pub currency_code: String,
    pub currency_symbol: String,
    pub theme: String,
    pub locale: String,
    pub issuer_name: String,
    pub issuer_document: String,
    pub issuer_address: String,
    pub issuer_phone: String,
    pub issuer_email: String,
}

impl SettingsInput {
    pub fn prepare(&self) -> DomainResult<Settings> {
        let currency_code = self.currency_code.trim().to_uppercase();
        let currency_symbol = self.currency_symbol.trim().to_string();
        if currency_code.is_empty() || currency_symbol.is_empty() {
            return Err(ErrorCode::SettingsCurrencyRequired.into());
        }
        let theme = Theme::parse(self.theme.trim()).ok_or(ErrorCode::SettingsThemeInvalid)?;
        let locale = Language::parse(self.locale.trim()).ok_or(ErrorCode::SettingsLocaleInvalid)?;
        Ok(Settings {
            currency_code,
            currency_symbol,
            theme,
            locale,
            issuer_name: self.issuer_name.trim().to_string(),
            issuer_document: self.issuer_document.trim().to_string(),
            issuer_address: self.issuer_address.trim().to_string(),
            issuer_phone: self.issuer_phone.trim().to_string(),
            issuer_email: self.issuer_email.trim().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> SettingsInput {
        SettingsInput {
            currency_code: " ves ".into(),
            currency_symbol: " Bs ".into(),
            theme: "light".into(),
            locale: " en ".into(),
            issuer_name: "  Me ".into(),
            ..SettingsInput::default()
        }
    }

    #[test]
    fn prepare_trims_and_uppercases_the_code() {
        let settings = input().prepare().unwrap();
        assert_eq!(settings.currency_code, "VES");
        assert_eq!(settings.currency_symbol, "Bs");
        assert_eq!(settings.theme, Theme::Light);
        assert_eq!(settings.locale, Language::En);
        assert_eq!(settings.issuer_name, "Me");
    }

    #[test]
    fn prepare_rejects_missing_currency_and_unknown_values() {
        let code = |input: SettingsInput| input.prepare().unwrap_err().code;
        assert_eq!(
            code(SettingsInput {
                currency_symbol: " ".into(),
                ..input()
            }),
            ErrorCode::SettingsCurrencyRequired
        );
        assert_eq!(
            code(SettingsInput {
                currency_code: "".into(),
                ..input()
            }),
            ErrorCode::SettingsCurrencyRequired
        );
        assert_eq!(
            code(SettingsInput {
                theme: "blue".into(),
                ..input()
            }),
            ErrorCode::SettingsThemeInvalid
        );
        assert_eq!(
            code(SettingsInput {
                locale: "fr".into(),
                ..input()
            }),
            ErrorCode::SettingsLocaleInvalid
        );
    }

    #[test]
    fn defaults_match_the_contract() {
        let settings = Settings::default();
        assert_eq!(settings.currency_code, "USD");
        assert_eq!(settings.currency_symbol, "$");
        assert_eq!(settings.theme.as_str(), "dark");
        assert_eq!(settings.locale.as_str(), "es");
    }
}
