use super::client::is_plausible_email;
use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};

pub const EMAIL_MAX_CHARS: usize = 254;
pub const CODE_DIGITS: usize = 6;
pub const CODE_TTL_MINUTES: i64 = 10;
pub const CODE_MAX_ATTEMPTS: i32 = 5;
pub const MFA_TOKEN_TTL_MINUTES: i64 = 5;
const PURPOSE_VERIFY_EMAIL: &str = "verify_email";
const PURPOSE_MFA_RECOVERY: &str = "mfa_recovery";
const PURPOSE_MFA_DISABLE: &str = "mfa_disable";
const EMAIL_SEPARATOR: char = '@';
const HINT_MASK: &str = "***";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailPurpose {
    VerifyEmail,
    MfaRecovery,
    MfaDisable,
}

impl EmailPurpose {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VerifyEmail => PURPOSE_VERIFY_EMAIL,
            Self::MfaRecovery => PURPOSE_MFA_RECOVERY,
            Self::MfaDisable => PURPOSE_MFA_DISABLE,
        }
    }
}

pub fn normalize_email(raw: &str) -> DomainResult<String> {
    let email = raw.trim().to_lowercase();
    if email.chars().count() > EMAIL_MAX_CHARS || !is_plausible_email(&email) {
        return Err(Failure::new(ErrorCode::EmailInvalid).with(ErrorParam::Email, raw.trim()));
    }
    Ok(email)
}

pub fn normalize_code(raw: &str) -> String {
    raw.chars().filter(|c| !c.is_whitespace()).collect()
}

pub fn mask_email(email: &str) -> String {
    match email.split_once(EMAIL_SEPARATOR) {
        Some((local, domain)) => {
            let first: String = local.chars().take(1).collect();
            format!("{first}{HINT_MASK}{EMAIL_SEPARATOR}{domain}")
        }
        None => HINT_MASK.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emails_are_trimmed_lowercased_and_validated() {
        assert_eq!(
            normalize_email("  Ana@Example.COM ").unwrap(),
            "ana@example.com"
        );
        for bad in [
            "",
            "ana",
            "ana@",
            "@example.com",
            "a na@example.com",
            "ana@example",
        ] {
            assert_eq!(
                normalize_email(bad).unwrap_err().code,
                ErrorCode::EmailInvalid
            );
        }
        let long = format!("{}@example.com", "a".repeat(250));
        assert_eq!(
            normalize_email(&long).unwrap_err().code,
            ErrorCode::EmailInvalid
        );
    }

    #[test]
    fn hints_keep_only_the_first_letter_and_the_domain() {
        assert_eq!(mask_email("karla@domain.com"), "k***@domain.com");
        assert_eq!(mask_email("nonsense"), "***");
    }

    #[test]
    fn codes_ignore_whitespace() {
        assert_eq!(normalize_code(" 123 456\n"), "123456");
    }
}
