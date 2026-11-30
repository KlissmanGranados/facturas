pub const PRESET_CURRENCIES: [(&str, &str); 7] = [
    ("USD", "$"),
    ("VES", "Bs"),
    ("EUR", "€"),
    ("COP", "$"),
    ("ARS", "$"),
    ("GBP", "£"),
    ("USDT", "USDT"),
];

pub const DEFAULT_CURRENCY_CODE: &str = "USD";
pub const DEFAULT_CURRENCY_SYMBOL: &str = "$";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usdt_is_a_preset_next_to_usd() {
        assert!(PRESET_CURRENCIES.contains(&("USDT", "USDT")));
        assert!(PRESET_CURRENCIES.iter().any(|(code, _)| *code == "USD"));
    }
}
