pub const BEARER_SCHEME: &str = "bearer";
pub const AUTH_SCHEME_SEPARATOR: char = ' ';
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
