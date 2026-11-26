use async_trait::async_trait;
use lettre::message::header::ContentType;
use lettre::message::{Attachment, MultiPart, SinglePart};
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
    from: lettre::message::Mailbox,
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
        let to = message
            .to
            .parse()
            .map_err(|_| Failure::new(ErrorCode::EmailInvalid))?;
        let builder = Message::builder()
            .from(self.from.clone())
            .to(to)
            .subject(message.subject);
        let email = if message.attachments.is_empty() {
            builder
                .header(ContentType::TEXT_PLAIN)
                .body(message.body)
                .map_err(Failure::internal)?
        } else {
            let mut parts = MultiPart::mixed().singlepart(SinglePart::plain(message.body));
            for file in message.attachments {
                let content_type =
                    ContentType::parse(&file.content_type).map_err(Failure::internal)?;
                parts = parts
                    .singlepart(Attachment::new(file.file_name).body(file.bytes, content_type));
            }
            builder.multipart(parts).map_err(Failure::internal)?
        };
        self.transport.send(email).await.map_err(|error| {
            tracing::warn!(%error, "email delivery failed");
            Failure::new(ErrorCode::EmailSendFailed).with(ErrorParam::Reason, error)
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
