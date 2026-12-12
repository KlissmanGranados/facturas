use std::net::IpAddr;

use super::client::is_plausible_email;
use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};

pub const TLS_STARTTLS: &str = "starttls";
pub const TLS_IMPLICIT: &str = "tls";
pub const TLS_NONE: &str = "none";
const PORT_STARTTLS: u16 = 587;
const PORT_IMPLICIT: u16 = 465;
const PORT_PLAIN: u16 = 25;
const REDACTED: &str = "<redacted>";

pub const AUTH_PASSWORD: &str = "password";
pub const AUTH_MICROSOFT: &str = "microsoft";
pub const OAUTH_CONNECTED: &str = "connected";
pub const OAUTH_RECONNECT_REQUIRED: &str = "reconnect_required";

/// The fixed server of a connected personal Outlook.com / Hotmail mailbox.
pub const MICROSOFT_HOST: &str = "smtp-mail.outlook.com";
pub const MICROSOFT_PORT: u16 = 587;

/// How the account authenticates to its SMTP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SmtpAuthMethod {
    #[default]
    Password,
    /// Microsoft OAuth2 (XOAUTH2) with a stored refresh token.
    Microsoft,
}

impl SmtpAuthMethod {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            AUTH_PASSWORD => Some(Self::Password),
            AUTH_MICROSOFT => Some(Self::Microsoft),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Password => AUTH_PASSWORD,
            Self::Microsoft => AUTH_MICROSOFT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OauthStatus {
    Connected,
    /// The grant was revoked or expired: the owner must connect again.
    ReconnectRequired,
}

impl OauthStatus {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            OAUTH_CONNECTED => Some(Self::Connected),
            OAUTH_RECONNECT_REQUIRED => Some(Self::ReconnectRequired),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connected => OAUTH_CONNECTED,
            Self::ReconnectRequired => OAUTH_RECONNECT_REQUIRED,
        }
    }
}

pub const TEST_EMAIL_SUBJECT: &str = "Facturador: SMTP test / prueba de correo";
pub const TEST_EMAIL_BODY: &str = "This account can send email through this SMTP server.\n\
Esta cuenta puede enviar correo a través de este servidor SMTP.";
/// Characters, not bytes.
pub const TEST_SUBJECT_MAX: usize = 200;
pub const TEST_BODY_MAX: usize = 10_000;

/// Subject and body of a test email. Blank means the default; the subject is
/// trimmed and kept on one line.
pub fn test_email_content(
    subject: Option<&str>,
    body: Option<&str>,
) -> DomainResult<(String, String)> {
    let subject = subject
        .map(|value| value.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| TEST_EMAIL_SUBJECT.to_string());
    let body = body
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| TEST_EMAIL_BODY.to_string());
    if subject.chars().count() > TEST_SUBJECT_MAX || body.chars().count() > TEST_BODY_MAX {
        return Err(ErrorCode::SmtpTestContentTooLong.into());
    }
    Ok((subject, body))
}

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

/// Whether an address must not be reached with an account's SMTP settings:
/// loopback, private (RFC 1918, shared 100.64/10, unique-local fc00::/7),
/// link-local, unspecified, broadcast and multicast ranges.
pub fn is_restricted_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [first, second, ..] = ip.octets();
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_multicast()
                || (first == 100 && (64..=127).contains(&second))
        }
        IpAddr::V6(ip) => {
            if let Some(mapped) = ip.to_ipv4_mapped() {
                return is_restricted_ip(IpAddr::V4(mapped));
            }
            let first = ip.segments()[0];
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || first & 0xfe00 == 0xfc00
                || first & 0xffc0 == 0xfe80
        }
    }
}

/// The IP a host spells out, if it is a literal (`[::1]` included).
pub fn ip_literal(host: &str) -> Option<IpAddr> {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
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
    pub auth_method: SmtpAuthMethod,
    /// The connected Microsoft mailbox. Tokens are never part of this type.
    pub oauth_email: Option<String>,
    pub oauth_status: Option<OauthStatus>,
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
            auth_method: SmtpAuthMethod::Password,
            oauth_email: None,
            oauth_status: None,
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

/// One of an account's outgoing mail senders: a name, whether it is the
/// account's default, and the SMTP settings it sends through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailSender {
    pub id: i64,
    pub name: String,
    pub is_default: bool,
    pub smtp: AccountSmtp,
}

/// A sender as persisted: the sealed password travels with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMailSender {
    pub sender: MailSender,
    pub sealed_password: Option<Vec<u8>>,
}

impl StoredMailSender {
    /// The settings and sealed password, without the sender identity.
    pub fn settings(&self) -> StoredAccountSmtp {
        StoredAccountSmtp {
            smtp: self.sender.smtp.clone(),
            sealed_password: self.sealed_password.clone(),
        }
    }
}

impl AccountSmtp {
    /// Refuses saving a password sender that would send its credentials over
    /// an unencrypted connection: no TLS with a user and a password (the
    /// stored one counts, so `password_set` must be the final value). Only
    /// saving is checked: a sender stored this way before the rule keeps
    /// sending. The reason never carries the user name or the password.
    pub fn ensure_credentials_over_tls(&self) -> DomainResult<()> {
        let credentials = !self.username.is_empty() && self.password_set;
        if self.tls == SmtpTls::None && credentials {
            return Err(ErrorCode::SmtpCredentialsRequireTls.into());
        }
        Ok(())
    }

    /// A Microsoft sender that has not been connected yet: the fixed Outlook
    /// server, disabled, without a mailbox.
    pub fn microsoft_placeholder(from_name: &str) -> Self {
        Self {
            host: MICROSOFT_HOST.to_string(),
            port: MICROSOFT_PORT,
            tls: SmtpTls::StartTls,
            username: String::new(),
            from_email: String::new(),
            from_name: from_name.trim().to_string(),
            enabled: false,
            password_set: false,
            auth_method: SmtpAuthMethod::Microsoft,
            oauth_email: None,
            oauth_status: None,
        }
    }
}

/// A sender's name, trimmed; it cannot be blank.
pub fn sender_name(name: &str) -> DomainResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ErrorCode::MailSenderNameRequired.into());
    }
    Ok(name.to_string())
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
        self.prepare_with(true)
    }

    /// Like `prepare` for a Microsoft sender: its address is the connected
    /// mailbox (or none yet), so the requested one is not checked.
    pub fn prepare_microsoft(&self) -> DomainResult<PreparedSmtp> {
        self.prepare_with(false)
    }

    fn prepare_with(&self, require_from: bool) -> DomainResult<PreparedSmtp> {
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
        if require_from && !is_plausible_email(&from_email) {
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
                auth_method: SmtpAuthMethod::Password,
                oauth_email: None,
                oauth_status: None,
            },
            new_password,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::error::ErrorCode;

    #[test]
    fn a_test_email_uses_the_given_subject_and_body() {
        let (subject, body) =
            test_email_content(Some("  Hola\r\nmundo "), Some("Primera línea\nSegunda")).unwrap();
        assert_eq!(subject, "Hola mundo");
        assert_eq!(body, "Primera línea\nSegunda");
    }

    #[test]
    fn a_blank_test_subject_or_body_falls_back_to_the_defaults() {
        let (subject, body) = test_email_content(Some("  "), None).unwrap();
        assert_eq!(subject, TEST_EMAIL_SUBJECT);
        assert_eq!(body, TEST_EMAIL_BODY);
    }

    #[test]
    fn a_test_email_rejects_an_overlong_subject_or_body() {
        let subject = "a".repeat(TEST_SUBJECT_MAX + 1);
        let body = "b".repeat(TEST_BODY_MAX + 1);
        let code = |s: Option<&str>, b: Option<&str>| test_email_content(s, b).unwrap_err().code;
        assert_eq!(
            code(Some(&subject), None),
            ErrorCode::SmtpTestContentTooLong
        );
        assert_eq!(code(None, Some(&body)), ErrorCode::SmtpTestContentTooLong);
        let ok = "ñ".repeat(TEST_SUBJECT_MAX);
        assert!(
            test_email_content(Some(&ok), None).is_ok(),
            "limit counts characters"
        );
    }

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
    fn credentials_without_tls_are_the_only_refused_combination() {
        let smtp = |tls, username: &str, password_set| AccountSmtp {
            tls,
            username: username.into(),
            password_set,
            ..AccountSmtp::default()
        };
        let refused = |value: AccountSmtp| value.ensure_credentials_over_tls().is_err();
        assert!(refused(smtp(SmtpTls::None, "ana", true)));
        assert!(!refused(smtp(SmtpTls::None, "", false)));
        assert!(!refused(smtp(SmtpTls::None, "", true)), "no user, no AUTH");
        assert!(!refused(smtp(SmtpTls::None, "ana", false)), "no password");
        assert!(!refused(smtp(SmtpTls::StartTls, "ana", true)));
        assert!(!refused(smtp(SmtpTls::Implicit, "ana", true)));
    }

    #[test]
    fn internal_addresses_are_restricted_and_public_ones_are_not() {
        for ip in [
            "127.0.0.1",
            "10.0.0.5",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.0.1",
            "169.254.169.254",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "100.64.0.1",
            "::1",
            "::",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "ff02::1",
            "::ffff:10.0.0.1",
        ] {
            assert!(is_restricted_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "8.8.8.8",
            "93.184.216.34",
            "172.32.0.1",
            "100.128.0.1",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
        ] {
            assert!(!is_restricted_ip(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn literals_are_recognised_with_or_without_brackets() {
        assert_eq!(ip_literal("[::1]"), Some("::1".parse().unwrap()));
        assert_eq!(ip_literal("10.0.0.5"), Some("10.0.0.5".parse().unwrap()));
        assert_eq!(ip_literal("smtp.example.com"), None);
    }

    #[test]
    fn the_debug_output_never_shows_the_password() {
        let text = format!("{:?}", input());
        assert!(!text.contains("secret"));
    }
}
