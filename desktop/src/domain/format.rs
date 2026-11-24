use chrono::{DateTime, NaiveDate, TimeZone};

use super::Locale;

pub const ISO_DATE_FORMAT: &str = "%Y-%m-%d";
pub const MONTH_FORMAT: &str = "%Y-%m";
pub const DISPLAY_DATE_FORMAT: &str = "%d/%m/%Y";
pub const DISPLAY_TIMESTAMP_FORMAT: &str = "%d/%m/%Y %H:%M";
const SIZE_UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
const SIZE_STEP: f64 = 1024.0;

pub fn amount(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let negative = rounded < 0.0;
    let fixed = format!("{:.2}", rounded.abs());
    let (int_part, dec_part) = fixed.split_once('.').unwrap_or((&fixed, "00"));

    let mut grouped = String::new();
    for (i, ch) in int_part.chars().enumerate() {
        if i > 0 && (int_part.len() - i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    format!("{}{grouped},{dec_part}", if negative { "-" } else { "" })
}

pub fn money(value: f64, symbol: &str) -> String {
    let symbol = symbol.trim();
    if symbol.chars().count() > 1 {
        format!("{symbol} {}", amount(value))
    } else {
        format!("{symbol}{}", amount(value))
    }
}

pub fn percent(rate: f64) -> String {
    let text = format!("{:.2}", rate);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{} %", text.replace('.', ","))
}

pub fn rate(value: f64) -> String {
    let fixed = format!("{value:.4}");
    let (int_part, dec_part) = fixed.split_once('.').unwrap_or((&fixed, "0000"));
    let mut decimals = dec_part.trim_end_matches('0').to_string();
    while decimals.len() < 2 {
        decimals.push('0');
    }
    let int_value: f64 = int_part.parse().unwrap_or(0.0);
    let grouped = amount(int_value);
    format!("{},{decimals}", grouped.trim_end_matches(",00"))
}

pub fn parse_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value.trim(), ISO_DATE_FORMAT).ok()
}

pub fn display_date(value: &str) -> String {
    parse_date(value)
        .map(|d| d.format(DISPLAY_DATE_FORMAT).to_string())
        .unwrap_or_else(|| value.to_string())
}

/// Human readable file size with one decimal in the locale's number format,
/// e.g. `1,5 MB` in Spanish and `1.5 MB` in English (1 KB = 1024 bytes).
pub fn file_size(bytes: i64, locale: Locale) -> String {
    let mut value = bytes.max(0) as f64;
    let mut unit = 0;
    while value >= SIZE_STEP && unit + 1 < SIZE_UNITS.len() {
        value /= SIZE_STEP;
        unit += 1;
    }
    let spanish = amount((value * 10.0).round() / 10.0);
    let (int_part, dec_part) = spanish.split_once(',').unwrap_or((&spanish, "00"));
    let decimal = &dec_part[..1];
    let (thousands, separator) = match locale {
        Locale::Es => (".", ","),
        Locale::En => (",", "."),
    };
    let int_part = int_part.replace('.', thousands);
    let number = if unit == 0 || decimal == "0" {
        int_part
    } else {
        format!("{int_part}{separator}{decimal}")
    };
    format!("{number} {}", SIZE_UNITS[unit])
}

/// An RFC 3339 server timestamp shown as `dd/mm/yyyy HH:MM` in the given
/// time zone; unparseable values are shown as they came.
pub fn display_timestamp_in<Tz: TimeZone>(value: &str, zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    DateTime::parse_from_rfc3339(value.trim())
        .map(|at| {
            at.with_timezone(zone)
                .format(DISPLAY_TIMESTAMP_FORMAT)
                .to_string()
        })
        .unwrap_or_else(|_| value.to_string())
}

/// [`display_timestamp_in`] in the computer's local time zone.
pub fn display_local_timestamp(value: &str) -> String {
    display_timestamp_in(value, &chrono::Local)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amount_groups_thousands() {
        assert_eq!(amount(0.0), "0,00");
        assert_eq!(amount(12.5), "12,50");
        assert_eq!(amount(1234.567), "1.234,57");
        assert_eq!(amount(1234567.0), "1.234.567,00");
        assert_eq!(amount(-1500.0), "-1.500,00");
    }

    #[test]
    fn money_spaces_multi_char_symbols() {
        assert_eq!(money(10.0, "$"), "$10,00");
        assert_eq!(money(10.0, "Bs"), "Bs 10,00");
        assert_eq!(money(10.0, "Bs "), "Bs 10,00");
    }

    #[test]
    fn dates_parse_and_display() {
        assert_eq!(display_date("2026-11-19"), "19/11/2026");
        assert_eq!(display_date("bad"), "bad");
        assert!(parse_date("2026-02-30").is_none());
    }

    #[test]
    fn percent_and_rate_trim_decimals() {
        assert_eq!(percent(16.0), "16 %");
        assert_eq!(percent(1.5), "1,5 %");
        assert_eq!(percent(0.0), "0 %");
        assert_eq!(rate(36.5), "36,50");
        assert_eq!(rate(1234.5678), "1.234,5678");
        assert_eq!(rate(1.0), "1,00");
    }

    #[test]
    fn file_sizes_use_binary_units_and_the_locale_decimal_separator() {
        assert_eq!(file_size(0, Locale::Es), "0 B");
        assert_eq!(file_size(512, Locale::En), "512 B");
        assert_eq!(file_size(1024, Locale::Es), "1 KB");
        assert_eq!(file_size(1536, Locale::Es), "1,5 KB");
        assert_eq!(file_size(1536, Locale::En), "1.5 KB");
        assert_eq!(file_size(12_345_678, Locale::Es), "11,8 MB");
        assert_eq!(file_size(12_345_678, Locale::En), "11.8 MB");
        assert_eq!(file_size(3 * 1024 * 1024 * 1024, Locale::En), "3 GB");
        assert_eq!(
            file_size(5 * 1024 * 1024 * 1024 * 1024, Locale::Es),
            "5.120 GB"
        );
        assert_eq!(
            file_size(5 * 1024 * 1024 * 1024 * 1024, Locale::En),
            "5,120 GB"
        );
        assert_eq!(file_size(-3, Locale::Es), "0 B");
    }

    #[test]
    fn timestamps_are_shown_in_the_given_zone() {
        let caracas = chrono::FixedOffset::west_opt(4 * 3600).unwrap();
        assert_eq!(
            display_timestamp_in("2026-11-21T19:30:00Z", &caracas),
            "21/11/2026 15:30"
        );
        assert_eq!(
            display_timestamp_in("2026-11-22T02:05:09.123Z", &caracas),
            "21/11/2026 22:05"
        );
        assert_eq!(
            display_timestamp_in("2026-11-21T19:30:00Z", &chrono::Utc),
            "21/11/2026 19:30"
        );
        assert_eq!(display_timestamp_in("bad", &chrono::Utc), "bad");
    }
}
