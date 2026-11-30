use chrono::{DateTime, Utc};

use super::error::{DomainResult, ErrorCode, Failure};

pub const BANK_CODE_LENGTH: usize = 4;
pub const DEFAULT_ACCOUNT_CURRENCY: &str = "VES";
const MAX_MASK_CHARS: usize = 40;
const MAX_ALIAS_CHARS: usize = 80;

/// Bank codes shown by name; any other 4-digit code is accepted and shown
/// by its number. "9901" is not a bank: it is the pseudo code of a Binance
/// account (synced through its read-only API), outside the SUDEBAN range.
const KNOWN_BANKS: [(&str, &str); 5] = [
    ("0102", "Banco de Venezuela"),
    ("0105", "Mercantil"),
    ("0108", "Provincial"),
    ("0134", "Banesco"),
    ("9901", "Binance"),
];

pub fn known_bank_name(code: &str) -> Option<&'static str> {
    KNOWN_BANKS
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, name)| *name)
}

#[derive(Debug, Clone, PartialEq)]
pub struct BankAccount {
    pub id: i64,
    pub bank_code: String,
    pub alias: String,
    pub account_mask: String,
    pub currency_code: String,
    /// Movements imported into the account; any makes it undeletable.
    pub movement_count: i64,
    pub created_at: DateTime<Utc>,
}

impl BankAccount {
    pub fn bank_name(&self) -> Option<&'static str> {
        known_bank_name(&self.bank_code)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BankAccountInput {
    pub bank_code: String,
    pub alias: String,
    pub account_mask: String,
    pub currency_code: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BankAccountDraft {
    pub bank_code: String,
    pub alias: String,
    pub account_mask: String,
    pub currency_code: String,
}

impl BankAccountInput {
    pub fn prepare(&self) -> DomainResult<BankAccountDraft> {
        let bank_code = self.bank_code.trim();
        if bank_code.len() != BANK_CODE_LENGTH || !bank_code.chars().all(|c| c.is_ascii_digit()) {
            return Err(Failure::new(ErrorCode::BankAccountCodeInvalid));
        }
        let alias = self.alias.trim();
        if alias.is_empty() || alias.chars().count() > MAX_ALIAS_CHARS {
            return Err(Failure::new(ErrorCode::BankAccountAliasRequired));
        }
        let mask = self.account_mask.trim();
        if mask.chars().count() > MAX_MASK_CHARS {
            return Err(Failure::new(ErrorCode::BankAccountMaskInvalid));
        }
        let currency = self.currency_code.trim();
        let currency = if currency.is_empty() {
            DEFAULT_ACCOUNT_CURRENCY.to_string()
        } else if super::exchange_rate::CURRENCY_CODE_LENGTHS.contains(&currency.len())
            && currency.chars().all(|c| c.is_ascii_alphabetic())
        {
            currency.to_ascii_uppercase()
        } else {
            return Err(Failure::new(ErrorCode::BankAccountCurrencyInvalid));
        };
        Ok(BankAccountDraft {
            bank_code: bank_code.to_string(),
            alias: alias.to_string(),
            account_mask: mask.to_string(),
            currency_code: currency,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> BankAccountInput {
        BankAccountInput {
            bank_code: "0134".into(),
            alias: " Main ".into(),
            account_mask: String::new(),
            currency_code: String::new(),
        }
    }

    #[test]
    fn prepare_trims_and_defaults_the_currency() {
        let draft = input().prepare().unwrap();
        assert_eq!(draft.alias, "Main");
        assert_eq!(draft.currency_code, "VES");
    }

    #[test]
    fn prepare_rejects_bad_codes_aliases_and_currencies() {
        let mut bad = input();
        bad.bank_code = "13".into();
        assert_eq!(
            bad.prepare().unwrap_err().code,
            ErrorCode::BankAccountCodeInvalid
        );
        let mut bad = input();
        bad.alias = "  ".into();
        assert_eq!(
            bad.prepare().unwrap_err().code,
            ErrorCode::BankAccountAliasRequired
        );
        let mut bad = input();
        bad.currency_code = "BS1".into();
        assert_eq!(
            bad.prepare().unwrap_err().code,
            ErrorCode::BankAccountCurrencyInvalid
        );
        let mut ok = input();
        ok.currency_code = "usd".into();
        assert_eq!(ok.prepare().unwrap().currency_code, "USD");
        let mut usdt = input();
        usdt.currency_code = "usdt".into();
        assert_eq!(usdt.prepare().unwrap().currency_code, "USDT");
        let mut long = input();
        long.currency_code = "USDTX".into();
        assert_eq!(
            long.prepare().unwrap_err().code,
            ErrorCode::BankAccountCurrencyInvalid
        );
    }

    #[test]
    fn known_banks_resolve_by_code() {
        assert_eq!(known_bank_name("0134"), Some("Banesco"));
        assert_eq!(known_bank_name("0102"), Some("Banco de Venezuela"));
        assert_eq!(known_bank_name("9999"), None);
    }
}
