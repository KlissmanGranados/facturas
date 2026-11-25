pub const BEARER_SCHEME: &str = "bearer";
pub const AUTH_SCHEME_SEPARATOR: char = ' ';
pub const X_FORWARDED_FOR: &str = "x-forwarded-for";
pub const FORWARDED_SEPARATOR: char = ',';
pub const REFRESH_COOKIE: &str = "facturador_refresh";
pub const MULTIPART_FILE_FIELD: &str = "file";
const DISPOSITION_ATTACHMENT: &str = "attachment";
const DISPOSITION_FILENAME: &str = "filename";
const DISPOSITION_FILENAME_EXTENDED: &str = "filename*";
const DISPOSITION_UTF8_PREFIX: &str = "UTF-8''";
const ASCII_REPLACEMENT: char = '_';
const QUOTE: char = '"';
const SPACE: char = ' ';
const BACKSLASH: char = '\\';
const RFC5987_SAFE_SYMBOLS: &str = "!#$&+-.^_`|~";

pub fn refresh_cookie(value: &str, max_age_seconds: i64, secure: bool, path: &str) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!(
        "{REFRESH_COOKIE}={value}; HttpOnly{secure}; SameSite=Strict; Path={path}; Max-Age={max_age_seconds}"
    )
}

pub fn read_cookie<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.trim())
        .filter(|value| !value.is_empty())
}

fn ascii_fallback(file_name: &str) -> String {
    file_name
        .chars()
        .map(|c| {
            if (c.is_ascii_graphic() && c != QUOTE && c != BACKSLASH) || c == SPACE {
                c
            } else {
                ASCII_REPLACEMENT
            }
        })
        .collect()
}

fn percent_encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || RFC5987_SAFE_SYMBOLS.as_bytes().contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

pub fn content_disposition(file_name: &str) -> String {
    let fallback = ascii_fallback(file_name);
    let base = format!("{DISPOSITION_ATTACHMENT}; {DISPOSITION_FILENAME}={QUOTE}{fallback}{QUOTE}");
    if fallback == file_name {
        base
    } else {
        format!(
            "{base}; {DISPOSITION_FILENAME_EXTENDED}={DISPOSITION_UTF8_PREFIX}{}",
            percent_encode(file_name)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_cookie_carries_the_hardening_attributes() {
        assert_eq!(
            refresh_cookie("abc", 60, true, "/api/v1/auth"),
            "facturador_refresh=abc; HttpOnly; Secure; SameSite=Strict; Path=/api/v1/auth; Max-Age=60"
        );
        assert_eq!(
            refresh_cookie("", 0, false, "/p"),
            "facturador_refresh=; HttpOnly; SameSite=Strict; Path=/p; Max-Age=0"
        );
    }

    #[test]
    fn cookies_are_read_by_name() {
        assert_eq!(
            read_cookie("a=1; facturador_refresh=xyz; b=2", "facturador_refresh"),
            Some("xyz")
        );
        assert_eq!(read_cookie("a=1", "facturador_refresh"), None);
        assert_eq!(
            read_cookie("facturador_refresh=", "facturador_refresh"),
            None
        );
    }

    #[test]
    fn ascii_names_are_quoted_as_is() {
        assert_eq!(
            content_disposition("receipt 1.pdf"),
            "attachment; filename=\"receipt 1.pdf\""
        );
    }

    #[test]
    fn unsafe_and_non_ascii_names_get_a_fallback_and_an_extended_value() {
        assert_eq!(
            content_disposition("factura ñ\".pdf"),
            "attachment; filename=\"factura __.pdf\"; filename*=UTF-8''factura%20%C3%B1%22.pdf"
        );
    }
}
