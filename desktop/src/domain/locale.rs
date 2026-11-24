pub const LOCALE_ES: &str = "es";
pub const LOCALE_EN: &str = "en";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Locale {
    #[default]
    Es,
    En,
}

impl Locale {
    pub const ALL: [Locale; 2] = [Locale::Es, Locale::En];

    pub fn code(self) -> &'static str {
        match self {
            Locale::Es => LOCALE_ES,
            Locale::En => LOCALE_EN,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|locale| locale.code().eq_ignore_ascii_case(value.trim()))
    }

    pub fn parse_or_default(value: &str) -> Self {
        Self::parse(value).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_known_codes_and_falls_back_to_spanish() {
        assert_eq!(Locale::parse("en"), Some(Locale::En));
        assert_eq!(Locale::parse(" ES "), Some(Locale::Es));
        assert_eq!(Locale::parse("fr"), None);
        assert_eq!(Locale::parse_or_default("fr"), Locale::Es);
        assert_eq!(Locale::En.code(), "en");
    }
}
