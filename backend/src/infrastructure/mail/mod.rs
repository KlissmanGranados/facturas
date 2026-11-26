use async_trait::async_trait;
use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use std::sync::Arc;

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

pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl SmtpMailer {
    pub fn new(config: &SmtpConfig) -> Result<Self, MailerError> {
        Self::build(config, None)
    }

    /// Authenticates with XOAUTH2: `config.password` is the OAuth access
    /// token and `config.username` the mailbox.
    pub fn new_xoauth2(config: &SmtpConfig) -> Result<Self, MailerError> {
        Self::build(config, Some(vec![Mechanism::Xoauth2]))
    }

    fn build(config: &SmtpConfig, mechanisms: Option<Vec<Mechanism>>) -> Result<Self, MailerError> {
        let builder = match config.tls {
            SmtpTls::StartTls => {
                AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&config.host)?
            }
            SmtpTls::Implicit => AsyncSmtpTransport::<Tokio1Executor>::relay(&config.host)?,
            SmtpTls::None => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&config.host),
        };
        let builder = builder.port(config.port);
        let builder = match (&config.username, &config.password) {
            (Some(username), Some(password)) => {
                builder.credentials(Credentials::new(username.clone(), password.clone()))
            }
            _ => builder,
        };
        let builder = match mechanisms {
            Some(mechanisms) => builder.authentication(mechanisms),
            None => builder,
        };
        let from = config.from.parse().map_err(|_| MailerError::InvalidFrom)?;
        Ok(Self {
            transport: builder.build(),
            from,
        })
    }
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
/// mailer uses.
pub struct SmtpMailerFactory;

impl MailerFactory for SmtpMailerFactory {
    fn build(&self, smtp: &AccountSmtp, password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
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
        let mailer = match smtp.auth_method {
            SmtpAuthMethod::Password => SmtpMailer::new(&config),
            SmtpAuthMethod::Microsoft => SmtpMailer::new_xoauth2(&config),
        }
        .map_err(|error| match error {
            MailerError::InvalidFrom => {
                Failure::new(ErrorCode::SmtpFromInvalid).with(ErrorParam::Email, &smtp.from_email)
            }
            MailerError::Transport(_) => Failure::new(ErrorCode::SmtpHostRequired),
        })?;
        Ok(Arc::new(mailer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::ports::EmailAttachment;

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
