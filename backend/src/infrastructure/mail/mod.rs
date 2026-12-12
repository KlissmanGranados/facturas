use async_trait::async_trait;
use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::AsyncSmtpTransportBuilder;
use lettre::transport::smtp::authentication::{Credentials, DEFAULT_MECHANISMS, Mechanism};
use lettre::transport::smtp::client::{AsyncSmtpConnection, Tls, TlsParameters};
use lettre::transport::smtp::extension::ClientId;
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
    /// The settings the transport was built from; the session check opens
    /// its connection from the very same values.
    session: SessionSettings,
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
        let session = SessionSettings::new(config, mechanisms, timeout)?;
        let from = config.from.parse().map_err(|_| MailerError::InvalidFrom)?;
        Ok(Self {
            transport: session.builder().build(),
            session,
            from,
            timeout,
        })
    }
}

/// Everything that decides how a session with the mail server is opened:
/// the transport of every send and the session check are both built from one
/// value of this type, so they cannot differ.
struct SessionSettings {
    host: String,
    port: u16,
    tls: Tls,
    timeout: Duration,
    credentials: Option<Credentials>,
    /// `None` keeps lettre's default mechanisms.
    mechanisms: Option<Vec<Mechanism>>,
}

impl SessionSettings {
    fn new(
        config: &SmtpConfig,
        mechanisms: Option<Vec<Mechanism>>,
        timeout: Duration,
    ) -> Result<Self, MailerError> {
        // The same values `starttls_relay`, `relay` and `builder_dangerous`
        // put in their builders (`Tls::Required`, `Tls::Wrapper`, `Tls::None`
        // over `TlsParameters::new(host)`), spelled out so the check reuses
        // them.
        let tls = match config.tls {
            SmtpTls::StartTls => Tls::Required(TlsParameters::new(config.host.clone())?),
            SmtpTls::Implicit => Tls::Wrapper(TlsParameters::new(config.host.clone())?),
            SmtpTls::None => Tls::None,
        };
        let credentials = match (&config.username, &config.password) {
            (Some(username), Some(password)) => {
                Some(Credentials::new(username.clone(), password.clone()))
            }
            _ => None,
        };
        Ok(Self {
            host: config.host.clone(),
            port: config.port,
            tls,
            timeout,
            credentials,
            mechanisms,
        })
    }

    /// The transport of every outbound SMTP session, whatever the sender
    /// kind, with the connection attempt bounded by the timeout.
    fn builder(&self) -> AsyncSmtpTransportBuilder {
        let builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&self.host)
            .port(self.port)
            .tls(self.tls.clone())
            .timeout(Some(self.timeout));
        let builder = match &self.credentials {
            Some(credentials) => builder.credentials(credentials.clone()),
            None => builder,
        };
        match &self.mechanisms {
            Some(mechanisms) => builder.authentication(mechanisms.clone()),
            None => builder,
        }
    }

    /// Connects, negotiates TLS, authenticates and answers a NOOP, the steps
    /// lettre's `connection()` runs before a send (tokio executor:
    /// `Tokio1Executor::connect` plus `auth`), with the same host, port, TLS
    /// mode and parameters, timeout, EHLO name (the default of the builder),
    /// mechanisms and credentials. Then it drops the connection the way a
    /// send does (`abort`: a QUIT whose answer is ignored). Nothing here can
    /// fail because of how the server ends the session.
    async fn check(&self) -> Result<(), String> {
        let hello = ClientId::default();
        let wrapped = match &self.tls {
            Tls::Wrapper(parameters) => Some(parameters.clone()),
            _ => None,
        };
        let mut connection = AsyncSmtpConnection::connect_tokio1(
            (self.host.as_str(), self.port),
            Some(self.timeout),
            &hello,
            wrapped,
            None,
        )
        .await
        .map_err(|error| error.to_string())?;
        let reached: Result<bool, lettre::transport::smtp::Error> = async {
            if let Tls::Required(parameters) = &self.tls {
                connection.starttls(parameters.clone(), &hello).await?;
            }
            if let Some(credentials) = &self.credentials {
                let mechanisms = self.mechanisms.as_deref().unwrap_or(DEFAULT_MECHANISMS);
                connection.auth(mechanisms, credentials).await?;
            }
            Ok(connection.test_connected().await)
        }
        .await;
        connection.abort().await;
        match reached {
            Ok(true) => Ok(()),
            Ok(false) => Err("the mail server did not answer a test of the connection".into()),
            Err(error) => Err(error.to_string()),
        }
    }
}

/// The transport of every outbound SMTP session (see
/// [`SessionSettings::builder`]).
#[cfg(test)]
fn transport_builder(
    config: &SmtpConfig,
    mechanisms: Option<Vec<Mechanism>>,
    timeout: Duration,
) -> Result<AsyncSmtpTransportBuilder, MailerError> {
    Ok(SessionSettings::new(config, mechanisms, timeout)?.builder())
}

#[async_trait]
impl Mailer for SmtpMailer {
    fn available(&self) -> bool {
        true
    }

    async fn send(&self, message: EmailMessage) -> DomainResult<()> {
        let email = build_message(&self.from, message)?;
        self.transport.send(email).await.map_err(send_failure)?;
        Ok(())
    }

    /// Checks a session first (connect, TLS, authentication, NOOP): no
    /// message has been handed over until it passes, so whatever goes wrong
    /// in it, whatever its kind (refused, unreachable, name not resolved,
    /// connect timeout, handshake, credentials), is a definite "not sent".
    /// Only a failure of the send that follows is classified by kind.
    ///
    /// lettre (no `pool` feature) closes a session after use and the send
    /// opens its own, so this costs one more session per message: a second
    /// connection, handshake, authentication and a NOOP round trip. Nothing
    /// of the message is sent in it, and its connect attempt is bounded by
    /// the same timeout.
    async fn send_with_known_outcome(&self, message: EmailMessage) -> DomainResult<()> {
        let email = build_message(&self.from, message)?;
        let refused = |reason: String| {
            tracing::warn!(%reason, "mail session could not be established");
            Failure::new(ErrorCode::EmailSendFailed).with(ErrorParam::Reason, reason)
        };
        match tokio::time::timeout(SESSION_CHECK_DEADLINE, self.session.check()).await {
            Ok(Ok(())) => {}
            Ok(Err(reason)) => return Err(refused(reason)),
            Err(_) => return Err(refused("the mail server did not answer in time".into())),
        }
        self.transport.send(email).await.map_err(send_failure)?;
        Ok(())
    }
}

/// The longest the session check may take. lettre's timeout bounds only the
/// connect attempt (tokio executor), and a server that accepts and then goes
/// silent would otherwise hold the check until the caller's deadline, which
/// reads as an unknown outcome; nothing has been sent at this point.
const SESSION_CHECK_DEADLINE: Duration = Duration::from_secs(60);

/// What a failed delivery tells about the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SendOutcome {
    /// The server never accepted the message: a retry cannot duplicate it.
    NotSent,
    /// The message may have been accepted although the call failed.
    Unknown,
}

/// Whether a failed delivery can have left a message behind.
///
/// The decision is taken from the kind of the transport error, never from
/// its text. lettre 0.11 exposes a predicate for some kinds only (the kind
/// enum is private), and it does not say in which phase of the session a
/// network error happened, so the safe side is the default: whatever is not
/// positively known to be a "nothing was accepted" kind is [`Unknown`], and
/// the invoice then asks the user before sending again (an unneeded question
/// is acceptable, a duplicate invoice is not).
///
/// [`Unknown`]: SendOutcome::Unknown
pub(crate) fn classify(error: &lettre::transport::smtp::Error) -> SendOutcome {
    // Transient (4xx) reply: the server answered that it did not take the
    // message (after the body, that is its verdict on the message itself).
    if error.is_transient() {
        return SendOutcome::NotSent;
    }
    // Permanent (5xx) reply: the server refused; nothing was accepted.
    if error.is_permanent() {
        return SendOutcome::NotSent;
    }
    // Client error: lettre refused before or while talking (no usable
    // authentication mechanism, an envelope the server cannot carry, a
    // stream that is closed); the message was never handed over.
    if error.is_client() {
        return SendOutcome::NotSent;
    }
    // TLS failure: the encrypted channel was never established, so no SMTP
    // command, let alone the body, was sent. In this build of lettre a failed
    // handshake comes out as a connection error, not through `is_tls()`; the
    // branch stays as a defence (a failure of the handshake is definite
    // either way, and with the session check it never reaches this code).
    if error.is_tls() {
        return SendOutcome::NotSent;
    }
    // Transport shut down: raised by the connection pool, which is off in
    // this build; kept as a defence. The pool refused to open a session at
    // all, so nothing was sent.
    if error.is_transport_shutdown() {
        return SendOutcome::NotSent;
    }
    // Response error: a reply that could not be read or was incomplete. If
    // it follows the body, the server may have accepted the message and the
    // answer got lost: unknown.
    if error.is_response() {
        return SendOutcome::Unknown;
    }
    // What is left concerns the session of the send itself: a connection
    // error (the connect attempt failed: no session, nothing sent; after a
    // passing check this means the server vanished in between) or a network
    // error (a read or write failed in an established session: the body may
    // or may not have gone out). The public API cannot tell the two apart,
    // nor the phase of a network error. The one thing that can be read is
    // the operating system's own error kind: a refused connection (RST in
    // answer to the SYN) can only happen while connecting, so it is
    // definite. A failed name lookup, an unreachable network or a timeout
    // can also strike an established session, so they stay unknown. So does
    // any kind this code does not recognise.
    if refused_while_connecting(error) {
        SendOutcome::NotSent
    } else {
        SendOutcome::Unknown
    }
}

/// The error chain holds an I/O error whose kind is `ConnectionRefused`.
fn refused_while_connecting(error: &lettre::transport::smtp::Error) -> bool {
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        if let Some(io) = cause.downcast_ref::<std::io::Error>() {
            return io.kind() == std::io::ErrorKind::ConnectionRefused;
        }
        source = cause.source();
    }
    false
}

/// The failure of a delivery: always `email.send_failed` with the reason,
/// marked when the outcome is unknown.
fn send_failure(error: lettre::transport::smtp::Error) -> Failure {
    tracing::warn!(%error, "email delivery failed");
    let outcome = classify(&error);
    let failure = Failure::new(ErrorCode::EmailSendFailed).with(ErrorParam::Reason, error);
    match outcome {
        SendOutcome::NotSent => failure,
        SendOutcome::Unknown => failure.with_unknown_outcome(),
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
    use std::sync::atomic::{AtomicUsize, Ordering};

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

    /// What the scripted server does at the point under test.
    #[derive(Clone, Copy)]
    enum Script {
        /// Rejects the recipient with a 550.
        RefuseRecipient,
        /// Rejects the message with a 452 after the body.
        TransientAfterBody,
        /// Closes the connection after the body, with no reply.
        CloseAfterBody,
        /// Answers the body with something that is not a reply.
        GarbageAfterBody,
        /// Greets and then drops the connection during the send.
        CloseAtGreeting,
        /// Closes the connection when the body is about to be sent.
        CloseAtData,
        /// Accepts everything.
        Accept,
        /// Accepts everything but never answers QUIT: it closes instead.
        NoGoodbye,
        /// Answers the body with a 250 and resets the connection at once.
        ResetAfterBody,
    }

    /// An SMTP server on a local port. The first connection is the mailer's
    /// own connection test and follows `probe`; the script applies from the
    /// second connection on, the one that carries the message. Returns the
    /// port and the number of connections accepted so far.
    async fn serve_with(probe: Script, script: Script) -> (u16, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepted = Arc::new(AtomicUsize::new(0));
        let counter = accepted.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let index = counter.fetch_add(1, Ordering::SeqCst);
                let script = if index == 0 { probe } else { script };
                tokio::spawn(serve_connection(stream, script));
            }
        });
        (port, accepted)
    }

    async fn serve(script: Script) -> u16 {
        serve_with(Script::Accept, script).await.0
    }

    async fn serve_connection(stream: tokio::net::TcpStream, script: Script) {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let (read, mut write) = stream.into_split();
        let mut read = BufReader::new(read);
        write.write_all(b"220 test ready\r\n").await.unwrap();
        if matches!(script, Script::CloseAtGreeting) {
            return;
        }
        let mut line = String::new();
        loop {
            line.clear();
            if read.read_line(&mut line).await.unwrap_or(0) == 0 {
                return;
            }
            let command = line.trim().to_uppercase();
            let reply: &[u8] = if command.starts_with("EHLO") {
                b"250 test\r\n"
            } else if command.starts_with("RCPT") {
                match script {
                    Script::RefuseRecipient => b"550 no such user\r\n",
                    _ => b"250 ok\r\n",
                }
            } else if command == "DATA" {
                if matches!(script, Script::CloseAtData) {
                    return;
                }
                write.write_all(b"354 go on\r\n").await.unwrap();
                loop {
                    line.clear();
                    if read.read_line(&mut line).await.unwrap_or(0) == 0 || line == ".\r\n" {
                        break;
                    }
                }
                match script {
                    Script::TransientAfterBody => b"452 try later\r\n",
                    Script::CloseAfterBody => return,
                    Script::GarbageAfterBody => b"this is not smtp\r\n",
                    Script::ResetAfterBody => {
                        let _ = write.write_all(b"250 queued\r\n").await;
                        let _ = write.flush().await;
                        if let Ok(stream) = read.into_inner().reunite(write) {
                            #[allow(deprecated)]
                            let _ = stream.set_linger(Some(Duration::ZERO));
                        }
                        return;
                    }
                    _ => b"250 queued\r\n",
                }
            } else if command == "QUIT" {
                if !matches!(script, Script::NoGoodbye) {
                    let _ = write.write_all(b"221 bye\r\n").await;
                }
                return;
            } else {
                b"250 ok\r\n"
            };
            if write.write_all(reply).await.is_err() {
                return;
            }
        }
    }

    async fn deliver_to(port: u16) -> DomainResult<()> {
        deliver_via("127.0.0.1", port, Duration::from_secs(5)).await
    }

    async fn deliver_via(host: &str, port: u16, timeout: Duration) -> DomainResult<()> {
        let mut config = config(SmtpTls::None);
        config.host = host.into();
        config.port = port;
        config.username = None;
        config.password = None;
        let mailer = SmtpMailer::build(&config, None, timeout).unwrap();
        tokio::time::timeout(
            Duration::from_secs(30),
            mailer.send_with_known_outcome(message(false)),
        )
        .await
        .expect("the scripted server answers")
    }

    async fn deliver_plain(port: u16) -> DomainResult<()> {
        let mut config = config(SmtpTls::None);
        config.host = "127.0.0.1".into();
        config.port = port;
        config.username = None;
        config.password = None;
        let mailer = SmtpMailer::build(&config, None, Duration::from_secs(5)).unwrap();
        tokio::time::timeout(Duration::from_secs(30), mailer.send(message(false)))
            .await
            .expect("the scripted server answers")
    }

    async fn outcome_of(script: Script) -> Failure {
        deliver_to(serve(script).await).await.unwrap_err()
    }

    #[tokio::test]
    async fn a_server_that_does_not_answer_quit_still_delivers() {
        let (port, _) = serve_with(Script::NoGoodbye, Script::Accept).await;
        let outcome = deliver_to(port).await;
        assert!(outcome.is_ok(), "{outcome:?}");
    }

    #[tokio::test]
    async fn a_code_email_and_a_notice_open_one_session() {
        // A send that does not ask for the check opens one session; the
        // invoice delivery, which does, opens two.
        let (port, accepted) = serve_with(Script::Accept, Script::Accept).await;
        deliver_plain(port).await.unwrap();
        assert_eq!(accepted.load(Ordering::SeqCst), 1);
        let (port, accepted) = serve_with(Script::Accept, Script::Accept).await;
        deliver_to(port).await.unwrap();
        assert_eq!(accepted.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_plain_send_still_classifies_the_failures_of_its_own_session() {
        let port = serve(Script::Accept).await;
        // The first connection of a plain send carries the message.
        let (lost, _) = serve_with(Script::CloseAfterBody, Script::CloseAfterBody).await;
        assert!(deliver_plain(port).await.is_ok());
        let failure = deliver_plain(lost).await.unwrap_err();
        assert!(failure.outcome_unknown, "{failure:?}");
        let (refusing, _) = serve_with(Script::RefuseRecipient, Script::RefuseRecipient).await;
        let failure = deliver_plain(refusing).await.unwrap_err();
        assert!(!failure.outcome_unknown, "{failure:?}");
    }

    #[tokio::test]
    async fn a_client_error_is_a_definite_not_sent() {
        // The server does not offer 8BITMIME or SMTPUTF8 and the envelope
        // holds a non-ASCII address: lettre refuses on its own.
        let port = serve(Script::Accept).await;
        let mut config = config(SmtpTls::None);
        config.host = "127.0.0.1".into();
        config.port = port;
        config.username = None;
        config.password = None;
        let mailer = SmtpMailer::build(&config, None, Duration::from_secs(5)).unwrap();
        let mut outgoing = message(false);
        outgoing.to = "ñandú@example.com".into();
        let failure = mailer.send_with_known_outcome(outgoing).await.unwrap_err();
        assert_eq!(failure.code, ErrorCode::EmailSendFailed);
        assert!(!failure.outcome_unknown, "{failure:?}");
    }

    #[tokio::test]
    async fn a_send_session_refused_after_a_passing_check_is_definite() {
        // The listener serves the checking connection and is then dropped:
        // the connection of the send is refused.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            serve_connection(stream, Script::Accept).await;
            drop(listener);
        });
        let failure = deliver_to(port).await.unwrap_err();
        assert!(!failure.outcome_unknown, "{failure:?}");
    }

    #[tokio::test]
    async fn a_reset_after_the_body_was_accepted_is_unknown() {
        // The 250 may or may not be read before the reset reaches the
        // client; what it must never be is a definite refusal.
        let port = serve(Script::ResetAfterBody).await;
        match deliver_to(port).await {
            Ok(()) => {}
            Err(failure) => assert!(failure.outcome_unknown, "{failure:?}"),
        }
    }

    #[tokio::test]
    async fn a_server_that_accepts_everything_delivers() {
        assert!(deliver_to(serve(Script::Accept).await).await.is_ok());
    }

    #[tokio::test]
    async fn a_refused_connection_is_a_definite_not_sent() {
        let port = {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            listener.local_addr().unwrap().port()
        };
        let failure = deliver_to(port).await.unwrap_err();
        assert_eq!(failure.code, ErrorCode::EmailSendFailed);
        assert!(!failure.outcome_unknown, "{failure:?}");
    }

    #[tokio::test]
    async fn an_address_that_never_answers_is_a_definite_not_sent() {
        // Non-routable: the connection attempt is cut by the timeout (or the
        // network answers unreachable at once); either way no session.
        let failure = deliver_via("10.255.255.1", 25, Duration::from_millis(300))
            .await
            .unwrap_err();
        assert_eq!(failure.code, ErrorCode::EmailSendFailed);
        assert!(!failure.outcome_unknown, "{failure:?}");
    }

    #[tokio::test]
    async fn a_name_that_does_not_resolve_is_a_definite_not_sent() {
        // `.invalid` never resolves (RFC 2606).
        let failure = deliver_via("mail.nowhere.invalid", 25, Duration::from_secs(5))
            .await
            .unwrap_err();
        assert_eq!(failure.code, ErrorCode::EmailSendFailed);
        assert!(!failure.outcome_unknown, "{failure:?}");
    }

    #[tokio::test]
    async fn a_server_that_drops_the_probe_session_never_gets_a_message() {
        // A server that greets and drops every connection fails the test of
        // the connection: nothing was sent, so it is definite.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve_connection(stream, Script::CloseAtGreeting));
            }
        });
        let failure = deliver_to(port).await.unwrap_err();
        assert!(!failure.outcome_unknown, "{failure:?}");
    }

    #[tokio::test]
    async fn the_servers_own_refusals_are_definite_not_sent() {
        for script in [Script::RefuseRecipient, Script::TransientAfterBody] {
            let failure = outcome_of(script).await;
            assert_eq!(failure.code, ErrorCode::EmailSendFailed);
            assert!(failure.param(ErrorParam::Reason).is_some());
            assert!(!failure.outcome_unknown, "{failure:?}");
        }
    }

    #[tokio::test]
    async fn a_lost_connection_or_an_unreadable_reply_leaves_the_outcome_unknown() {
        for script in [
            Script::CloseAfterBody,
            Script::GarbageAfterBody,
            Script::CloseAtGreeting,
            Script::CloseAtData,
        ] {
            let failure = outcome_of(script).await;
            // Still the same failure for the user, with its reason.
            assert_eq!(failure.code, ErrorCode::EmailSendFailed);
            assert!(failure.param(ErrorParam::Reason).is_some());
            assert!(failure.outcome_unknown, "{failure:?}");
        }
    }
}
