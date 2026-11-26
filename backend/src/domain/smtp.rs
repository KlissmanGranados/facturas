use super::client::is_plausible_email;
use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};

pub const TLS_STARTTLS: &str = "starttls";
pub const TLS_IMPLICIT: &str = "tls";
pub const TLS_NONE: &str = "none";
const PORT_STARTTLS: u16 = 587;
const PORT_IMPLICIT: u16 = 465;
const PORT_PLAIN: u16 = 25;
const REDACTED: &str = "<redacted>";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SmtpTls {
    #[default]
    StartTls,
    Implicit,
    None,
}

impl SmtpTls {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            TLS_STARTTLS => Some(Self::StartTls),
            TLS_IMPLICIT => Some(Self::Implicit),
            TLS_NONE => Some(Self::None),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::StartTls => TLS_STARTTLS,
            Self::Implicit => TLS_IMPLICIT,
            Self::None => TLS_NONE,
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            Self::StartTls => PORT_STARTTLS,
            Self::Implicit => PORT_IMPLICIT,
            Self::None => PORT_PLAIN,
        }
    }
}

/// An account's outgoing mail settings as the API shows them: the password
/// is never part of it, only whether one is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountSmtp {
    pub host: String,
    pub port: u16,
    pub tls: SmtpTls,
    pub username: String,
    pub from_email: String,
    pub from_name: String,
    pub enabled: bool,
    pub password_set: bool,
}

impl Default for AccountSmtp {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: PORT_STARTTLS,
            tls: SmtpTls::default(),
            username: String::new(),
            from_email: String::new(),
            from_name: String::new(),
            enabled: false,
            password_set: false,
        }
    }
}

/// What is persisted: the settings plus the password sealed with the
/// server's secret key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAccountSmtp {
    pub smtp: AccountSmtp,
    pub sealed_password: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct AccountSmtpInput {
    pub host: String,
    pub port: i64,
    pub tls: String,
    pub username: String,
    /// Empty or absent keeps the stored password.
    pub password: Option<String>,
    pub from_email: String,
    pub from_name: String,
    pub enabled: bool,
}

impl std::fmt::Debug for AccountSmtpInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountSmtpInput")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls", &self.tls)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| REDACTED))
            .field("from_email", &self.from_email)
            .field("from_name", &self.from_name)
            .field("enabled", &self.enabled)
            .finish()
    }
}

/// A validated input: the settings (with `password_set` still to be decided
/// by the service) and the new password to seal, if one was sent.
#[derive(Clone, PartialEq, Eq)]
pub struct PreparedSmtp {
    pub smtp: AccountSmtp,
    pub new_password: Option<String>,
}

impl std::fmt::Debug for PreparedSmtp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedSmtp")
            .field("smtp", &self.smtp)
            .field(
                "new_password",
                &self.new_password.as_ref().map(|_| REDACTED),
            )
            .finish()
    }
}

impl AccountSmtpInput {
    pub fn prepare(&self) -> DomainResult<PreparedSmtp> {
        let host = self.host.trim().to_string();
        if host.is_empty() {
            return Err(ErrorCode::SmtpHostRequired.into());
        }
        let port = u16::try_from(self.port)
            .ok()
            .filter(|port| *port >= 1)
            .ok_or_else(|| {
                Failure::new(ErrorCode::SmtpPortInvalid).with(ErrorParam::Max, u16::MAX)
            })?;
        let tls = SmtpTls::parse(self.tls.trim()).ok_or_else(|| {
            Failure::new(ErrorCode::SmtpTlsInvalid).with(ErrorParam::Name, &self.tls)
        })?;
        let from_email = self.from_email.trim().to_string();
        if !is_plausible_email(&from_email) {
            return Err(
                Failure::new(ErrorCode::SmtpFromInvalid).with(ErrorParam::Email, &from_email)
            );
        }
        let new_password = self
            .password
            .clone()
            .filter(|password| !password.is_empty());
        Ok(PreparedSmtp {
            smtp: AccountSmtp {
                host,
                port,
                tls,
                username: self.username.trim().to_string(),
                from_email,
                from_name: self.from_name.trim().to_string(),
                enabled: self.enabled,
                password_set: new_password.is_some(),
            },
            new_password,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::error::ErrorCode;

    fn input() -> AccountSmtpInput {
        AccountSmtpInput {
            host: " smtp.example.com ".into(),
            port: 587,
            tls: "starttls".into(),
            username: " ana@example.com ".into(),
            password: Some("secret".into()),
            from_email: "ana@example.com".into(),
            from_name: " Ana ".into(),
            enabled: true,
        }
    }

    #[test]
    fn valid_input_is_trimmed_and_keeps_the_password_apart() {
        let prepared = input().prepare().unwrap();
        assert_eq!(prepared.smtp.host, "smtp.example.com");
        assert_eq!(prepared.smtp.port, 587);
        assert_eq!(prepared.smtp.tls, SmtpTls::StartTls);
        assert_eq!(prepared.smtp.username, "ana@example.com");
        assert_eq!(prepared.smtp.from_name, "Ana");
        assert_eq!(prepared.new_password.as_deref(), Some("secret"));
    }

    #[test]
    fn an_empty_password_means_keep_the_stored_one() {
        let mut empty = input();
        empty.password = Some(String::new());
        assert_eq!(empty.prepare().unwrap().new_password, None);
        let mut omitted = input();
        omitted.password = None;
        assert_eq!(omitted.prepare().unwrap().new_password, None);
    }

    #[test]
    fn invalid_fields_report_their_codes() {
        let code = |change: fn(&mut AccountSmtpInput)| {
            let mut value = input();
            change(&mut value);
            value.prepare().unwrap_err().code
        };
        assert_eq!(code(|v| v.host = "  ".into()), ErrorCode::SmtpHostRequired);
        assert_eq!(code(|v| v.port = 0), ErrorCode::SmtpPortInvalid);
        assert_eq!(code(|v| v.port = 65536), ErrorCode::SmtpPortInvalid);
        assert_eq!(code(|v| v.tls = "ssl".into()), ErrorCode::SmtpTlsInvalid);
        assert_eq!(
            code(|v| v.from_email = "nope".into()),
            ErrorCode::SmtpFromInvalid
        );
    }

    #[test]
    fn the_debug_output_never_shows_the_password() {
        let text = format!("{:?}", input());
        assert!(!text.contains("secret"));
    }
}
