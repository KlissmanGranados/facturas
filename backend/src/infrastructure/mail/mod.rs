use async_trait::async_trait;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::application::ports::{EmailMessage, Mailer};
use crate::domain::error::{DomainResult, ErrorCode, Failure};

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

    pub fn default_port(self) -> u16 {
        match self {
            Self::StartTls => PORT_STARTTLS,
            Self::Implicit => PORT_IMPLICIT,
            Self::None => PORT_PLAIN,
        }
    }
}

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
    from: lettre::message::Mailbox,
}

impl SmtpMailer {
    pub fn new(config: &SmtpConfig) -> Result<Self, MailerError> {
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
        let to = message
            .to
            .parse()
            .map_err(|_| Failure::new(ErrorCode::EmailInvalid))?;
        let email = Message::builder()
            .from(self.from.clone())
            .to(to)
            .subject(message.subject)
            .header(ContentType::TEXT_PLAIN)
            .body(message.body)
            .map_err(Failure::internal)?;
        self.transport.send(email).await.map_err(|error| {
            tracing::warn!(%error, "email delivery failed");
            Failure::new(ErrorCode::EmailSendFailed)
        })?;
        Ok(())
    }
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
