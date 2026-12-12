use async_trait::async_trait;
use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::AsyncSmtpTransportBuilder;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use std::sync::Arc;
use std::time::Duration;

use crate::application::ports::{EmailMessage, HostResolver, Mailer, MailerFactory};
use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::smtp::{AccountSmtp, SmtpAuthMethod};

const REDACTED: &str = "<redacted>";

pub use crate::domain::smtp::SmtpTls;

#[derive(Clone, PartialEq)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub from: String,
    pub tls: SmtpTls,
}

impl std::fmt::Debug for SmtpConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| REDACTED))
            .field("from", &self.from)
            .field("tls", &self.tls)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MailerError {
    #[error("SMTP_FROM is not a valid mailbox")]
    InvalidFrom,
    #[error("SMTP transport could not be configured: {0}")]
    Transport(#[from] lettre::transport::smtp::Error),
}

/// The time allowed to connect to the mail server (`SMTP_TIMEOUT_SECONDS`).
/// With lettre's tokio executor the transport timeout bounds only the TCP
/// connection attempt (one per resolved address); reads, writes and the TLS
/// handshake are not bounded by it, so a server that accepts and then goes
/// silent is not cut here. Every delivery is bounded by its caller instead:
/// the invoice delivery by its 300 second deadline, a notice by the
/// notifier's deadline, and the emails sent inside a request (codes, test
/// sends) by the bound of their route (`http/timeout.rs`). Do not shorten
/// this to make a delivery fail faster: attachments over a slow link
/// legitimately take minutes.
pub const DEFAULT_SMTP_TIMEOUT: Duration = Duration::from_secs(20);

pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    timeout: Duration,
}

impl SmtpMailer {
    pub fn new(config: &SmtpConfig) -> Result<Self, MailerError> {
        Self::build(config, None, DEFAULT_SMTP_TIMEOUT)
    }

    /// Authenticates with XOAUTH2: `config.password` is the OAuth access
    /// token and `config.username` the mailbox.
    pub fn new_xoauth2(config: &SmtpConfig) -> Result<Self, MailerError> {
        Self::build(config, Some(vec![Mechanism::Xoauth2]), DEFAULT_SMTP_TIMEOUT)
    }

    /// The time this mailer allows to connect to the mail server.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    fn build(
        config: &SmtpConfig,
        mechanisms: Option<Vec<Mechanism>>,
        timeout: Duration,
    ) -> Result<Self, MailerError> {
        let builder = transport_builder(config, mechanisms, timeout)?;
        let from = config.from.parse().map_err(|_| MailerError::InvalidFrom)?;
        Ok(Self {
            transport: builder.build(),
            from,
            timeout,
        })
    }
}

/// The transport of every outbound SMTP session, whatever the sender kind,
/// with the connection attempt bounded by `timeout`.
fn transport_builder(
    config: &SmtpConfig,
    mechanisms: Option<Vec<Mechanism>>,
    timeout: Duration,
) -> Result<AsyncSmtpTransportBuilder, MailerError> {
    let builder = match config.tls {
        SmtpTls::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&config.host)?,
        SmtpTls::Implicit => AsyncSmtpTransport::<Tokio1Executor>::relay(&config.host)?,
        SmtpTls::None => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&config.host),
    };
    let builder = builder.port(config.port).timeout(Some(timeout));
    let builder = match (&config.username, &config.password) {
        (Some(username), Some(password)) => {
            builder.credentials(Credentials::new(username.clone(), password.clone()))
        }
        _ => builder,
    };
    Ok(match mechanisms {
        Some(mechanisms) => builder.authentication(mechanisms),
        None => builder,
    })
}

#[async_trait]
impl Mailer for SmtpMailer {
    fn available(&self) -> bool {
        true
    }

    async fn send(&self, message: EmailMessage) -> DomainResult<()> {
        let email = build_message(&self.from, message)?;
        self.transport.send(email).await.map_err(|error| {
            tracing::warn!(%error, "email delivery failed");
            Failure::new(ErrorCode::EmailSendFailed).with(ErrorParam::Reason, error)
        })?;
        Ok(())
    }
}

/// The message to send: `To` and `Cc` are headers; `Bcc` addresses only
/// join the envelope (lettre keeps them out of the headers), so they receive
/// the message without anyone seeing them.
fn build_message(from: &Mailbox, message: EmailMessage) -> DomainResult<Message> {
    let to: Mailbox = message
        .to
        .parse()
        .map_err(|_| Failure::new(ErrorCode::EmailInvalid))?;
    let mut builder = Message::builder()
        .from(from.clone())
        .to(to)
        .subject(message.subject);
    for address in &message.cc {
        builder = builder.cc(parse_recipient(address)?);
    }
    for address in &message.bcc {
        builder = builder.bcc(parse_recipient(address)?);
    }
    if message.attachments.is_empty() {
        builder
            .header(ContentType::TEXT_PLAIN)
            .body(message.body)
            .map_err(Failure::internal)
    } else {
        let mut parts = MultiPart::mixed().singlepart(SinglePart::plain(message.body));
        for file in message.attachments {
            let content_type = ContentType::parse(&file.content_type).map_err(Failure::internal)?;
            parts =
                parts.singlepart(Attachment::new(file.file_name).body(file.bytes, content_type));
        }
        builder.multipart(parts).map_err(Failure::internal)
    }
}

fn parse_recipient(address: &str) -> DomainResult<Mailbox> {
    address
        .parse()
        .map_err(|_| Failure::new(ErrorCode::RecipientInvalid).with(ErrorParam::Email, address))
}

pub struct UnavailableMailer;

#[async_trait]
impl Mailer for UnavailableMailer {
    fn available(&self) -> bool {
        false
    }

    async fn send(&self, _message: EmailMessage) -> DomainResult<()> {
        Err(ErrorCode::MfaEmailUnavailable.into())
    }
}

const RESOLVE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Resolves names with the system resolver (the one the SMTP client uses).
pub struct SystemHostResolver;

#[async_trait]
impl HostResolver for SystemHostResolver {
    async fn resolve(&self, host: &str) -> Vec<std::net::IpAddr> {
        match tokio::time::timeout(RESOLVE_TIMEOUT, tokio::net::lookup_host((host, 0))).await {
            Ok(Ok(addresses)) => addresses.map(|address| address.ip()).collect(),
            _ => Vec::new(),
        }
    }
}

/// Builds the per-account mailers from the same lettre transport the server
/// mailer uses, with the default SMTP timeout.
pub struct SmtpMailerFactory;

impl MailerFactory for SmtpMailerFactory {
    fn build(&self, smtp: &AccountSmtp, password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
        TimedSmtpMailerFactory::new(DEFAULT_SMTP_TIMEOUT).build(smtp, password)
    }
}

/// The factory of the server: account senders, the system mail and Microsoft
/// OAuth mailboxes all come out of it, each with the configured SMTP timeout.
pub struct TimedSmtpMailerFactory {
    timeout: Duration,
}

impl TimedSmtpMailerFactory {
    pub fn new(timeout: Duration) -> Self {
        Self { timeout }
    }

    /// The concrete mailer of an account sender.
    pub fn build_smtp(
        &self,
        smtp: &AccountSmtp,
        password: Option<&str>,
    ) -> DomainResult<SmtpMailer> {
        let from = if smtp.from_name.is_empty() {
            smtp.from_email.clone()
        } else {
            let name: String = smtp
                .from_name
                .chars()
                .filter(|c| !matches!(c, '"' | '\\' | '<' | '>' | '\r' | '\n'))
                .collect();
            format!("\"{name}\" <{}>", smtp.from_email)
        };
        let credentials = !smtp.username.is_empty();
        let config = SmtpConfig {
            host: smtp.host.clone(),
            port: smtp.port,
            username: credentials.then(|| smtp.username.clone()),
            password: password.filter(|_| credentials).map(str::to_string),
            from,
            tls: smtp.tls,
        };
        let mechanisms = match smtp.auth_method {
            SmtpAuthMethod::Password => None,
            SmtpAuthMethod::Microsoft => Some(vec![Mechanism::Xoauth2]),
        };
        SmtpMailer::build(&config, mechanisms, self.timeout).map_err(|error| match error {
            MailerError::InvalidFrom => {
                Failure::new(ErrorCode::SmtpFromInvalid).with(ErrorParam::Email, &smtp.from_email)
            }
            MailerError::Transport(_) => Failure::new(ErrorCode::SmtpHostRequired),
        })
    }
}

impl MailerFactory for TimedSmtpMailerFactory {
    fn build(&self, smtp: &AccountSmtp, password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
        Ok(Arc::new(self.build_smtp(smtp, password)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::ports::EmailAttachment;

    const SEVEN: Duration = Duration::from_secs(7);

    fn config(tls: SmtpTls) -> SmtpConfig {
        SmtpConfig {
            host: "smtp.example.com".into(),
            port: 587,
            username: Some("user".into()),
            password: Some("secret".into()),
            from: "Facturas <noreply@example.com>".into(),
            tls,
        }
    }

    fn account(auth_method: SmtpAuthMethod, tls: SmtpTls) -> AccountSmtp {
        AccountSmtp {
            host: "smtp.example.com".into(),
            port: 587,
            username: "user".into(),
            tls,
            from_name: "Facturas".into(),
            from_email: "noreply@example.com".into(),
            enabled: true,
            password_set: true,
            auth_method,
            oauth_email: None,
            oauth_status: None,
        }
    }

    #[test]
    fn every_transport_is_built_with_the_explicit_timeout() {
        for tls in [SmtpTls::StartTls, SmtpTls::Implicit, SmtpTls::None] {
            for mechanisms in [None, Some(vec![Mechanism::Xoauth2])] {
                let builder = transport_builder(&config(tls), mechanisms, SEVEN).unwrap();
                assert!(
                    format!("{builder:?}").contains("timeout: Some(7s)"),
                    "{builder:?}"
                );
            }
        }
    }

    /// What the timeout really is: the connection attempt. An address that
    /// never answers (a non-routable one) fails within the configured time.
    #[tokio::test]
    async fn the_timeout_bounds_the_connection_attempt() {
        let mut unreachable = config(SmtpTls::None);
        unreachable.host = "10.255.255.1".into();
        unreachable.port = 25;
        unreachable.username = None;
        unreachable.password = None;
        let mailer = SmtpMailer::build(&unreachable, None, Duration::from_millis(300)).unwrap();
        let started = std::time::Instant::now();
        let outcome = mailer.send(message(false)).await;
        assert!(outcome.is_err(), "nothing answers at that address");
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "the connection attempt was cut at the configured time, took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn every_kind_of_sender_the_factory_builds_carries_the_configured_timeout() {
        let factory = TimedSmtpMailerFactory::new(SEVEN);
        // Account sender with a password, and a Microsoft OAuth mailbox; the
        // system mail is built by the same factory.
        for method in [SmtpAuthMethod::Password, SmtpAuthMethod::Microsoft] {
            let mailer = factory
                .build_smtp(&account(method, SmtpTls::StartTls), Some("token"))
                .unwrap();
            assert_eq!(mailer.timeout(), SEVEN);
        }
        assert_eq!(
            SmtpMailer::new(&config(SmtpTls::StartTls))
                .unwrap()
                .timeout(),
            DEFAULT_SMTP_TIMEOUT
        );
        assert_eq!(
            SmtpMailer::new_xoauth2(&config(SmtpTls::StartTls))
                .unwrap()
                .timeout(),
            DEFAULT_SMTP_TIMEOUT
        );
        assert!(DEFAULT_SMTP_TIMEOUT < Duration::from_secs(300));
    }

    fn from() -> Mailbox {
        "Facturas <noreply@example.com>".parse().unwrap()
    }

    fn message(with_file: bool) -> EmailMessage {
        EmailMessage {
            to: "to@example.com".into(),
            cc: vec!["cc1@example.com".into(), "cc2@example.com".into()],
            bcc: vec!["hidden@example.com".into()],
            subject: "Hello".into(),
            body: "Body".into(),
            attachments: if with_file {
                vec![EmailAttachment {
                    file_name: "a.pdf".into(),
                    content_type: "application/pdf".into(),
                    bytes: b"%PDF".to_vec(),
                }]
            } else {
                Vec::new()
            },
        }
    }

    fn envelope(built: &Message) -> Vec<String> {
        built
            .envelope()
            .to()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn cc_is_a_header_and_every_recipient_is_in_the_envelope() {
        for with_file in [false, true] {
            let built = build_message(&from(), message(with_file)).unwrap();
            let text = String::from_utf8_lossy(&built.formatted()).to_string();
            assert!(text.contains("To: to@example.com"), "{text}");
            assert!(
                text.contains("cc1@example.com") && text.contains("cc2@example.com"),
                "{text}"
            );
            assert_eq!(
                envelope(&built),
                [
                    "to@example.com",
                    "cc1@example.com",
                    "cc2@example.com",
                    "hidden@example.com"
                ]
            );
        }
    }

    #[test]
    fn bcc_receives_the_message_but_is_never_in_the_headers() {
        for with_file in [false, true] {
            let built = build_message(&from(), message(with_file)).unwrap();
            let text = String::from_utf8_lossy(&built.formatted()).to_string();
            assert!(!text.to_lowercase().contains("bcc"), "{text}");
            assert!(!text.contains("hidden@example.com"), "{text}");
            assert!(envelope(&built).contains(&"hidden@example.com".to_string()));
        }
    }

    #[test]
    fn a_message_without_cc_or_bcc_only_goes_to_the_recipient() {
        let mut plain = message(false);
        plain.cc.clear();
        plain.bcc.clear();
        let built = build_message(&from(), plain).unwrap();
        assert_eq!(envelope(&built), ["to@example.com"]);
        let text = String::from_utf8_lossy(&built.formatted()).to_string();
        assert!(!text.contains("Cc:"), "{text}");
    }
}
