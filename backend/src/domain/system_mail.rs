use chrono::{DateTime, Utc};

use super::smtp::StoredAccountSmtp;

/// The server's own outgoing mail settings as persisted (single row): the
/// SMTP settings with the sealed password, and who saved them last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSystemMail {
    pub stored: StoredAccountSmtp,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<i64>,
}

/// Splits an `SMTP_FROM` value (`addr@host` or `Name <addr@host>`) into the
/// sender name and address.
pub fn split_from(from: &str) -> (String, String) {
    let from = from.trim();
    if let (Some(open), Some(close)) = (from.rfind('<'), from.rfind('>'))
        && open < close
    {
        let name = from[..open].trim().trim_matches('"').trim();
        return (name.to_string(), from[open + 1..close].trim().to_string());
    }
    (String::new(), from.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_splits_name_and_address() {
        assert_eq!(
            split_from("\"Facturas\" <noreply@example.com>"),
            ("Facturas".into(), "noreply@example.com".into())
        );
        assert_eq!(
            split_from("noreply@example.com"),
            (String::new(), "noreply@example.com".into())
        );
    }
}
