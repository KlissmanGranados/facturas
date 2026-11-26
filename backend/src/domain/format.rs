//! Number formats shared by the invoice PDF and the email templates, so an
//! amount reads the same in both. They mirror the web client (`Intl` with
//! `es-VE` and `en-US`).

use super::settings::Language;

const DIGIT_GROUP: usize = 3;
const MINUS: char = '-';
const MONEY_DECIMALS: usize = 2;

/// The decimal and digit-group separators of a language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Separators {
    pub decimal: char,
    pub group: char,
}

impl Separators {
    pub const ES: Self = Self {
        decimal: ',',
        group: '.',
    };
    pub const EN: Self = Self {
        decimal: '.',
        group: ',',
    };

    pub fn of(language: Language) -> Self {
        match language {
            Language::Es => Self::ES,
            Language::En => Self::EN,
        }
    }

    /// Formats `value` with between `min` and `max` decimals and digit grouping.
    pub fn decimal_number(self, value: f64, min: usize, max: usize) -> String {
        let fixed = format!("{:.max$}", value.abs());
        let (integer, fraction) = fixed.split_once('.').unwrap_or((&fixed, ""));
        let mut fraction = fraction.trim_end_matches('0').to_string();
        while fraction.len() < min {
            fraction.push('0');
        }
        let digits: Vec<char> = integer.chars().collect();
        let mut grouped = String::new();
        for (index, digit) in digits.iter().enumerate() {
            if index > 0 && (digits.len() - index).is_multiple_of(DIGIT_GROUP) {
                grouped.push(self.group);
            }
            grouped.push(*digit);
        }
        let negative = value < 0.0
            && (grouped.chars().any(|c| c != '0' && c != self.group)
                || fraction.chars().any(|c| c != '0'));
        let mut text = String::new();
        if negative {
            text.push(MINUS);
        }
        text.push_str(&grouped);
        if !fraction.is_empty() {
            text.push(self.decimal);
            text.push_str(&fraction);
        }
        text
    }

    /// Two decimals, grouped.
    pub fn amount(self, value: f64) -> String {
        self.decimal_number(value, MONEY_DECIMALS, MONEY_DECIMALS)
    }

    /// Symbol plus amount; multi-character symbols ("Bs", "USD") get a space.
    pub fn money(self, value: f64, symbol: &str) -> String {
        let symbol = symbol.trim();
        let separator = if symbol.chars().count() > 1 { " " } else { "" };
        format!("{symbol}{separator}{}", self.amount(value))
    }
}
