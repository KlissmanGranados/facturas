//! Extra recipients (CC and BCC) of an email.

use super::client::is_plausible_email;
use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use super::mfa::EMAIL_MAX_CHARS;

/// Most addresses one list (CC or BCC) may hold.
pub const MAX_RECIPIENTS: usize = 10;

/// Cleans a CC or BCC list: trims, drops blanks, validates each address,
/// removes duplicates (case-insensitively, the first spelling wins) and the
/// addresses in `exclude` (the ones the email already goes To). More than
/// `MAX_RECIPIENTS` addresses is refused.
pub fn normalize_recipients(list: &[String], exclude: &[&str]) -> DomainResult<Vec<String>> {
    let mut seen: Vec<String> = exclude
        .iter()
        .map(|address| address.trim().to_lowercase())
        .collect();
    let mut out = Vec::new();
    for raw in list {
        let address = raw.trim();
        if address.is_empty() {
            continue;
        }
        if address.chars().count() > EMAIL_MAX_CHARS || !is_plausible_email(address) {
            return Err(Failure::new(ErrorCode::RecipientInvalid).with(ErrorParam::Email, address));
        }
        let key = address.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(address.to_string());
    }
    if out.len() > MAX_RECIPIENTS {
        return Err(
            Failure::new(ErrorCode::TooManyRecipients).with(ErrorParam::Max, MAX_RECIPIENTS)
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_string()).collect()
    }

    #[test]
    fn valid_addresses_are_trimmed_and_blanks_dropped() {
        let out = normalize_recipients(&list(&[" a@x.co ", "", "  ", "b@y.co"]), &[]).unwrap();
        assert_eq!(out, ["a@x.co", "b@y.co"]);
    }

    #[test]
    fn duplicates_are_removed_ignoring_case_and_keeping_the_first() {
        let out = normalize_recipients(&list(&["A@x.co", "a@X.CO", "b@y.co"]), &[]).unwrap();
        assert_eq!(out, ["A@x.co", "b@y.co"]);
    }

    #[test]
    fn the_excluded_addresses_are_dropped_ignoring_case() {
        let out = normalize_recipients(
            &list(&["Billing@Acme.test", "c@z.co"]),
            &["billing@acme.test"],
        )
        .unwrap();
        assert_eq!(out, ["c@z.co"]);
    }

    #[test]
    fn an_invalid_address_is_refused_with_the_address() {
        let failure = normalize_recipients(&list(&["a@x.co", " nope "]), &[]).unwrap_err();
        assert_eq!(failure.code, ErrorCode::RecipientInvalid);
        assert_eq!(failure.param(ErrorParam::Email), Some("nope"));
    }

    #[test]
    fn more_than_ten_addresses_are_refused_but_ten_are_fine() {
        let ten: Vec<String> = (0..10).map(|n| format!("u{n}@x.co")).collect();
        assert_eq!(normalize_recipients(&ten, &[]).unwrap().len(), 10);
        let mut eleven = ten;
        eleven.push("u10@x.co".into());
        let failure = normalize_recipients(&eleven, &[]).unwrap_err();
        assert_eq!(failure.code, ErrorCode::TooManyRecipients);
        assert_eq!(failure.param(ErrorParam::Max), Some("10"));
    }

    #[test]
    fn duplicates_and_excluded_do_not_count_towards_the_maximum() {
        let mut many: Vec<String> = (0..10).map(|n| format!("u{n}@x.co")).collect();
        many.push("U0@x.co".into());
        many.push("to@x.co".into());
        assert_eq!(normalize_recipients(&many, &["to@x.co"]).unwrap().len(), 10);
    }
}
