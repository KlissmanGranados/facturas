use std::sync::Arc;

use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::mfa::normalize_email;
use crate::domain::recipients::normalize_recipients;
use crate::domain::smtp::{
    AccountSmtp, AccountSmtpInput, MICROSOFT_HOST, MICROSOFT_PORT, MailSender, PreparedSmtp,
    SmtpAuthMethod, SmtpTls, StoredAccountSmtp, StoredMailSender, ip_literal, is_restricted_ip,
    sender_name, test_email_content,
};
use crate::domain::user::User;

use super::access::AccessService;
use super::auth::rate_limited;
use super::ports::{
    EmailMessage, HostResolver, MailSenderRepository, Mailer, MailerFactory, RateLimiter,
    RateScope, SecretSealer, SenderDeletion,
};
use super::smtp_microsoft::MicrosoftSmtp;

/// What the owner chose for a test email; `None` or blank means the default.
#[derive(Debug, Clone, Copy, Default)]
pub struct TestEmailRequest<'a> {
    /// Defaults to the actor's own email.
    pub to: Option<&'a str>,
    pub subject: Option<&'a str>,
    pub body: Option<&'a str>,
    /// Copied in; validated like invoice recipients, the To address dropped.
    pub cc: &'a [String],
    /// Blind copied in; same rules as `cc`.
    pub bcc: &'a [String],
}

/// The mailer chosen to send, the password it was built with (to redact it
/// from failures) and the sender it belongs to (`None`: the server's).
type ResolvedMailer = (Arc<dyn Mailer>, Option<String>, Option<i64>);

/// A sender as the owner submits it.
#[derive(Debug, Clone)]
pub struct MailSenderInput {
    pub name: String,
    pub smtp: AccountSmtpInput,
    /// Create only: a Microsoft (Outlook) sender, to be connected after.
    pub microsoft: bool,
}

/// An account's outgoing mail senders. Only the account owner manages them.
pub struct SmtpService {
    access: Arc<AccessService>,
    repository: Arc<dyn MailSenderRepository>,
    secrets: Arc<dyn SecretSealer>,
    factory: Arc<dyn MailerFactory>,
    /// The server's own SMTP (environment): system mail and the fallback.
    server_mailer: Arc<dyn Mailer>,
    resolver: Arc<dyn HostResolver>,
    allow_private_hosts: bool,
    limiter: Arc<dyn RateLimiter>,
    microsoft: Arc<MicrosoftSmtp>,
}

impl SmtpService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        access: Arc<AccessService>,
        repository: Arc<dyn MailSenderRepository>,
        secrets: Arc<dyn SecretSealer>,
        factory: Arc<dyn MailerFactory>,
        server_mailer: Arc<dyn Mailer>,
        resolver: Arc<dyn HostResolver>,
        allow_private_hosts: bool,
        limiter: Arc<dyn RateLimiter>,
        microsoft: Arc<MicrosoftSmtp>,
    ) -> Self {
        Self {
            access,
            repository,
            secrets,
            factory,
            server_mailer,
            resolver,
            allow_private_hosts,
            limiter,
            microsoft,
        }
    }

    /// Whether the server can connect Microsoft (Outlook.com) mailboxes.
    pub fn microsoft_available(&self) -> bool {
        self.microsoft.available()
    }

    /// The account's senders, the default first, then by name.
    pub async fn list(&self, actor: &User, account_id: i64) -> DomainResult<Vec<MailSender>> {
        self.access.require_write(actor, account_id).await?;
        Ok(self
            .repository
            .list(account_id)
            .await?
            .into_iter()
            .map(|stored| stored.sender)
            .collect())
    }

    /// Adds a sender. The account's first one becomes its default. With
    /// `microsoft` it starts as a not yet connected Outlook mailbox.
    pub async fn create(
        &self,
        actor: &User,
        account_id: i64,
        input: &MailSenderInput,
    ) -> DomainResult<MailSender> {
        self.access.require_write(actor, account_id).await?;
        let name = sender_name(&input.name)?;
        let stored = if input.microsoft {
            if !self.microsoft.available() {
                return Err(ErrorCode::SmtpMicrosoftUnavailable.into());
            }
            StoredAccountSmtp {
                smtp: AccountSmtp::microsoft_placeholder(&input.smtp.from_name),
                sealed_password: None,
            }
        } else {
            self.prepare_stored(None, input.smtp.prepare()?).await?
        };
        Ok(self
            .repository
            .create(account_id, &name, &stored)
            .await?
            .sender)
    }

    pub async fn update(
        &self,
        actor: &User,
        account_id: i64,
        sender_id: i64,
        input: &MailSenderInput,
    ) -> DomainResult<MailSender> {
        self.access.require_write(actor, account_id).await?;
        let name = sender_name(&input.name)?;
        let current = self.require(account_id, sender_id).await?;
        let stored = if current.sender.smtp.auth_method == SmtpAuthMethod::Microsoft {
            let prepared = input.smtp.prepare_microsoft()?;
            Self::microsoft_update(&current, &prepared.smtp)?
        } else {
            self.prepare_stored(Some(&current), input.smtp.prepare()?)
                .await?
        };
        self.repository
            .update(account_id, sender_id, &name, &stored)
            .await?
            .map(|stored| stored.sender)
            .ok_or_else(|| Failure::new(ErrorCode::MailSenderNotFound))
    }

    /// Validates and seals a password sender's settings. The stored password
    /// is kept unless a new one comes, and it must be typed again when the
    /// host or user changes.
    async fn prepare_stored(
        &self,
        current: Option<&StoredMailSender>,
        prepared: PreparedSmtp,
    ) -> DomainResult<StoredAccountSmtp> {
        self.ensure_host_allowed(&prepared.smtp.host).await?;
        let stored = seal_settings(
            self.secrets.as_ref(),
            current.map(StoredMailSender::settings).as_ref(),
            prepared,
            false,
        )?;
        stored.smtp.ensure_credentials_over_tls()?;
        Ok(stored)
    }

    /// A Microsoft sender: server, port, encryption and user are fixed
    /// (disconnect to change them); the sender name and the enabled flag are
    /// editable. The sender address stays the mailbox and no password is
    /// stored.
    fn microsoft_update(
        stored: &StoredMailSender,
        requested: &AccountSmtp,
    ) -> DomainResult<StoredAccountSmtp> {
        let current = &stored.sender.smtp;
        if !current.host.eq_ignore_ascii_case(&requested.host)
            || current.port != requested.port
            || current.tls != requested.tls
            || current.username != requested.username
        {
            return Err(ErrorCode::SmtpMicrosoftFixed.into());
        }
        Ok(StoredAccountSmtp {
            smtp: AccountSmtp {
                from_name: requested.from_name.clone(),
                enabled: requested.enabled,
                ..current.clone()
            },
            sealed_password: None,
        })
    }

    /// Removes a sender, its password and tokens. Refused (`in_use`) while
    /// recurring templates use it; deleting the default promotes the oldest
    /// remaining sender.
    pub async fn delete(&self, actor: &User, account_id: i64, sender_id: i64) -> DomainResult<()> {
        self.access.require_write(actor, account_id).await?;
        match self.repository.delete(account_id, sender_id).await? {
            SenderDeletion::Deleted => Ok(()),
            SenderDeletion::NotFound => Err(ErrorCode::MailSenderNotFound.into()),
            SenderDeletion::InUse(names) => {
                Err(Failure::new(ErrorCode::MailSenderInUse)
                    .with(ErrorParam::Names, names.join(", ")))
            }
        }
    }

    pub async fn set_default(
        &self,
        actor: &User,
        account_id: i64,
        sender_id: i64,
    ) -> DomainResult<MailSender> {
        self.access.require_write(actor, account_id).await?;
        self.repository
            .set_default(account_id, sender_id)
            .await?
            .map(|stored| stored.sender)
            .ok_or_else(|| Failure::new(ErrorCode::MailSenderNotFound))
    }

    /// The sender, or `mail_sender.not_found` when it is not the account's.
    async fn require(&self, account_id: i64, sender_id: i64) -> DomainResult<StoredMailSender> {
        self.repository
            .find(account_id, sender_id)
            .await?
            .ok_or_else(|| Failure::new(ErrorCode::MailSenderNotFound))
    }

    /// Fails with `mail_sender.not_found` unless `sender_id` is one of the
    /// account's senders.
    pub async fn ensure_sender(&self, account_id: i64, sender_id: i64) -> DomainResult<()> {
        self.require(account_id, sender_id).await.map(|_| ())
    }

    /// The name the sender an email goes out through shows as (its from name,
    /// else its name): the requested sender, else the account's enabled
    /// default; empty when the server's own SMTP would be used.
    pub async fn sender_display_name(
        &self,
        account_id: i64,
        sender_id: Option<i64>,
    ) -> DomainResult<String> {
        let stored = match sender_id {
            Some(id) => self.repository.find(account_id, id).await?,
            None => self
                .repository
                .find_default(account_id)
                .await?
                .filter(|stored| stored.sender.smtp.enabled),
        };
        Ok(stored.map_or_else(String::new, |stored| {
            let from_name = stored.sender.smtp.from_name.trim();
            if from_name.is_empty() {
                stored.sender.name.trim().to_string()
            } else {
                from_name.to_string()
            }
        }))
    }

    /// Sends a test email through the sender's stored settings (enabled or
    /// not), to `request.to` or, when omitted, to the actor's own email, with
    /// the chosen subject and body or the defaults.
    pub async fn send_test(
        &self,
        actor: &User,
        account_id: i64,
        sender_id: i64,
        request: &TestEmailRequest<'_>,
    ) -> DomainResult<()> {
        self.access.require_write(actor, account_id).await?;
        let (subject, body) = test_email_content(request.subject, request.body)?;
        let key = account_id.to_string();
        self.limiter
            .check(RateScope::SmtpTest, &key)
            .map_err(rate_limited)?;
        // Every attempt counts, whatever its outcome: a test email is an
        // outbound connection the account owner chooses the target of.
        self.limiter.record_failure(RateScope::SmtpTest, &key);
        let stored = self.require(account_id, sender_id).await?;
        self.ensure_host_allowed(&stored.sender.smtp.host).await?;
        let target = match request.to.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) => value.to_string(),
            None => actor
                .email
                .clone()
                .ok_or_else(|| Failure::new(ErrorCode::EmailInvalid).with(ErrorParam::Email, ""))?,
        };
        let target = normalize_email(&target)?;
        let cc = normalize_recipients(request.cc, &[&target])?;
        let bcc = normalize_recipients(request.bcc, &[&target])?;
        let password = self.credential(account_id, &stored).await?;
        let mailer = self
            .factory
            .build(&stored.sender.smtp, password.as_deref())?;
        mailer
            .send(EmailMessage {
                to: target,
                cc,
                bcc,
                subject,
                body,
                attachments: Vec::new(),
            })
            .await
            .map_err(|failure| match failure.code {
                ErrorCode::EmailSendFailed => {
                    let reason = failure.param(ErrorParam::Reason).unwrap_or_default();
                    Failure::new(ErrorCode::SmtpTestFailed)
                        .with(ErrorParam::Reason, redact(reason, password.as_deref()))
                }
                _ => failure,
            })
    }

    /// Sends `message` through the sender `sender_id` or, when none is given,
    /// the account's default sender, else the server's SMTP. Returns the
    /// sender used (`None`: the server's). The failure's reason is redacted so
    /// the SMTP password never reaches callers. Unavailable mail (no sender
    /// and no server SMTP) is `smtp.not_configured`.
    pub async fn deliver(
        &self,
        account_id: i64,
        sender_id: Option<i64>,
        message: EmailMessage,
    ) -> DomainResult<Option<i64>> {
        let (mailer, password, used) = self.resolve(account_id, sender_id).await?;
        if !mailer.available() {
            return Err(ErrorCode::SmtpNotConfigured.into());
        }
        mailer
            .send_with_known_outcome(message)
            .await
            .map_err(|failure| match failure.code {
                ErrorCode::EmailSendFailed => {
                    let reason = failure.param(ErrorParam::Reason).unwrap_or_default();
                    let redacted = Failure::new(ErrorCode::EmailSendFailed)
                        .with(ErrorParam::Reason, redact(reason, password.as_deref()));
                    // The invoice send needs to know whether the message may
                    // have left; the rewrite must not lose it.
                    if failure.outcome_unknown {
                        redacted.with_unknown_outcome()
                    } else {
                        redacted
                    }
                }
                _ => failure,
            })?;
        Ok(used)
    }

    /// Sender resolution: the requested one (it must belong to the account,
    /// and be enabled), else the account's default when enabled, else the
    /// server's mailer.
    async fn resolve(
        &self,
        account_id: i64,
        sender_id: Option<i64>,
    ) -> DomainResult<ResolvedMailer> {
        let chosen = match sender_id {
            Some(id) => {
                let stored = self.require(account_id, id).await?;
                if !stored.sender.smtp.enabled {
                    return Err(ErrorCode::SmtpNotConfigured.into());
                }
                Some(stored)
            }
            None => self
                .repository
                .find_default(account_id)
                .await?
                .filter(|stored| stored.sender.smtp.enabled),
        };
        if let Some(stored) = chosen {
            self.ensure_host_allowed(&stored.sender.smtp.host).await?;
            let password = self.credential(account_id, &stored).await?;
            let mailer = self
                .factory
                .build(&stored.sender.smtp, password.as_deref())?;
            return Ok((mailer, password, Some(stored.sender.id)));
        }
        Ok((self.server_mailer.clone(), None, None))
    }

    /// Refuses an account SMTP host that is, or resolves to, an internal
    /// address (loopback, private, link-local, unspecified, multicast), so an
    /// account cannot use the server to reach its own network. Used when
    /// saving and again before every connection, as DNS can change. A name
    /// that does not resolve is let through: it cannot be connected to.
    async fn ensure_host_allowed(&self, host: &str) -> DomainResult<()> {
        ensure_host_allowed(self.resolver.as_ref(), self.allow_private_hosts, host).await
    }

    /// The secret the mailer authenticates with: the stored password, or for
    /// a Microsoft mailbox a valid OAuth access token (refreshed if needed).
    async fn credential(
        &self,
        account_id: i64,
        stored: &StoredMailSender,
    ) -> DomainResult<Option<String>> {
        match stored.sender.smtp.auth_method {
            SmtpAuthMethod::Password => self.open_password(stored),
            SmtpAuthMethod::Microsoft => {
                // Defense in depth: every send path passes here, so a token
                // never goes to a config other than the fixed Outlook server
                // (a row edited outside the API, or a stale one).
                let smtp = &stored.sender.smtp;
                if !smtp.host.eq_ignore_ascii_case(MICROSOFT_HOST)
                    || smtp.port != MICROSOFT_PORT
                    || smtp.tls != SmtpTls::StartTls
                {
                    return Err(ErrorCode::SmtpMicrosoftReconnectRequired.into());
                }
                self.microsoft
                    .access_token(account_id, stored.sender.id)
                    .await
                    .map(Some)
            }
        }
    }

    fn open_password(&self, stored: &StoredMailSender) -> DomainResult<Option<String>> {
        stored
            .sealed_password
            .as_deref()
            .map(|sealed| {
                let plain = self.secrets.open(sealed)?;
                String::from_utf8(plain).map_err(Failure::internal)
            })
            .transpose()
    }
}

/// Refuses an SMTP host that is, or resolves to, an internal address unless
/// `allow_private_hosts` (see `SmtpService::ensure_host_allowed`).
pub(super) async fn ensure_host_allowed(
    resolver: &dyn HostResolver,
    allow_private_hosts: bool,
    host: &str,
) -> DomainResult<()> {
    if allow_private_hosts {
        return Ok(());
    }
    let addresses = match ip_literal(host) {
        Some(ip) => vec![ip],
        None => resolver.resolve(host).await,
    };
    if addresses.into_iter().any(is_restricted_ip) {
        return Err(Failure::new(ErrorCode::SmtpHostNotAllowed).with(ErrorParam::Name, host));
    }
    Ok(())
}

/// Seals a validated password sender's settings: the stored password is kept
/// unless a new one comes (or `clear_password`), and it must be typed again
/// when the host or user changes.
pub(super) fn seal_settings(
    secrets: &dyn SecretSealer,
    current: Option<&StoredAccountSmtp>,
    mut prepared: PreparedSmtp,
    clear_password: bool,
) -> DomainResult<StoredAccountSmtp> {
    let keep = !clear_password
        && prepared.new_password.is_none()
        && current.is_some_and(|stored| stored.sealed_password.is_some());
    if keep
        && let Some(stored) = current
        && (!stored.smtp.host.eq_ignore_ascii_case(&prepared.smtp.host)
            || stored.smtp.username != prepared.smtp.username)
    {
        // The stored password was given to another server or user: it
        // must not travel to the new one without being typed again.
        return Err(ErrorCode::SmtpPasswordRequired.into());
    }
    let sealed_password = match &prepared.new_password {
        Some(password) => {
            if !secrets.available() {
                return Err(ErrorCode::SmtpSecretKeyMissing.into());
            }
            Some(secrets.seal(password.as_bytes())?)
        }
        None if clear_password => None,
        None => current.and_then(|stored| stored.sealed_password.clone()),
    };
    prepared.smtp.password_set = sealed_password.is_some();
    Ok(StoredAccountSmtp {
        smtp: prepared.smtp,
        sealed_password,
    })
}

pub(super) fn redact(reason: &str, password: Option<&str>) -> String {
    match password {
        Some(password) if !password.is_empty() => reason.replace(password, "***"),
        _ => reason.to_string(),
    }
}
