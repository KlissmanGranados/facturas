use std::sync::Arc;

use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::mfa::normalize_email;
use crate::domain::recipients::normalize_recipients;
use crate::domain::smtp::{
    AccountSmtp, AccountSmtpInput, MICROSOFT_HOST, MICROSOFT_PORT, SmtpAuthMethod, SmtpTls,
    StoredAccountSmtp, ip_literal, is_restricted_ip, test_email_content,
};
use crate::domain::user::User;

use super::access::AccessService;
use super::auth::rate_limited;
use super::ports::{
    AccountSmtpRepository, EmailMessage, HostResolver, Mailer, MailerFactory, RateLimiter,
    RateScope, SecretSealer,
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

/// Per-account outgoing mail. Only the account owner manages it.
pub struct SmtpService {
    access: Arc<AccessService>,
    repository: Arc<dyn AccountSmtpRepository>,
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
        repository: Arc<dyn AccountSmtpRepository>,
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

    pub async fn get(&self, actor: &User, account_id: i64) -> DomainResult<AccountSmtp> {
        self.access.require_owner(actor, account_id).await?;
        Ok(self
            .repository
            .find(account_id)
            .await?
            .map(|stored| stored.smtp)
            .unwrap_or_default())
    }

    pub async fn save(
        &self,
        actor: &User,
        account_id: i64,
        input: &AccountSmtpInput,
    ) -> DomainResult<AccountSmtp> {
        self.access.require_owner(actor, account_id).await?;
        let mut prepared = input.prepare()?;
        let current = self.repository.find(account_id).await?;
        if let Some(stored) = &current
            && stored.smtp.auth_method == SmtpAuthMethod::Microsoft
        {
            return self
                .save_microsoft(account_id, stored, &prepared.smtp)
                .await;
        }
        self.ensure_host_allowed(&prepared.smtp.host).await?;
        if prepared.new_password.is_none()
            && let Some(stored) = &current
            && stored.sealed_password.is_some()
            && (!stored.smtp.host.eq_ignore_ascii_case(&prepared.smtp.host)
                || stored.smtp.username != prepared.smtp.username)
        {
            // The stored password was given to another server or user: it
            // must not travel to the new one without being typed again.
            return Err(ErrorCode::SmtpPasswordRequired.into());
        }
        let sealed_password = match &prepared.new_password {
            Some(password) => {
                if !self.secrets.available() {
                    return Err(ErrorCode::SmtpSecretKeyMissing.into());
                }
                Some(self.secrets.seal(password.as_bytes())?)
            }
            None => current.and_then(|stored| stored.sealed_password),
        };
        prepared.smtp.password_set = sealed_password.is_some();
        let stored = StoredAccountSmtp {
            smtp: prepared.smtp,
            sealed_password,
        };
        Ok(self.repository.save(account_id, &stored).await?.smtp)
    }

    /// A connected Microsoft mailbox: server, port, encryption and user are
    /// fixed (disconnect to change them); the sender name and the enabled
    /// flag are editable. The sender address stays the mailbox and no
    /// password is stored.
    async fn save_microsoft(
        &self,
        account_id: i64,
        stored: &StoredAccountSmtp,
        requested: &AccountSmtp,
    ) -> DomainResult<AccountSmtp> {
        let current = &stored.smtp;
        if !current.host.eq_ignore_ascii_case(&requested.host)
            || current.port != requested.port
            || current.tls != requested.tls
            || current.username != requested.username
        {
            return Err(ErrorCode::SmtpMicrosoftFixed.into());
        }
        let updated = StoredAccountSmtp {
            smtp: AccountSmtp {
                from_name: requested.from_name.clone(),
                enabled: requested.enabled,
                ..current.clone()
            },
            sealed_password: None,
        };
        Ok(self.repository.save(account_id, &updated).await?.smtp)
    }

    /// Removes the account's SMTP settings, password included.
    pub async fn delete(&self, actor: &User, account_id: i64) -> DomainResult<()> {
        self.access.require_owner(actor, account_id).await?;
        self.repository.delete(account_id).await
    }

    /// Sends a test email through the stored settings (enabled or not), to
    /// `request.to` or, when omitted, to the actor's own email, with the
    /// chosen subject and body or the defaults.
    pub async fn send_test(
        &self,
        actor: &User,
        account_id: i64,
        request: &TestEmailRequest<'_>,
    ) -> DomainResult<()> {
        self.access.require_owner(actor, account_id).await?;
        let (subject, body) = test_email_content(request.subject, request.body)?;
        let key = account_id.to_string();
        self.limiter
            .check(RateScope::SmtpTest, &key)
            .map_err(rate_limited)?;
        // Every attempt counts, whatever its outcome: a test email is an
        // outbound connection the account owner chooses the target of.
        self.limiter.record_failure(RateScope::SmtpTest, &key);
        let stored = self
            .repository
            .find(account_id)
            .await?
            .ok_or_else(|| Failure::new(ErrorCode::SmtpNotConfigured))?;
        self.ensure_host_allowed(&stored.smtp.host).await?;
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
        let mailer = self.factory.build(&stored.smtp, password.as_deref())?;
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

    /// The mailer an account sends its invoices with: its own enabled SMTP,
    /// else the server's (which may be unavailable).
    pub async fn mailer_for(&self, account_id: i64) -> DomainResult<Arc<dyn Mailer>> {
        Ok(self.resolve(account_id).await?.0)
    }

    /// Sends `message` through the account's mailer. The failure's reason is
    /// redacted so the SMTP password never reaches callers. Unavailable
    /// mail (no account SMTP and no server SMTP) is `smtp.not_configured`.
    pub async fn deliver(&self, account_id: i64, message: EmailMessage) -> DomainResult<()> {
        let (mailer, password) = self.resolve(account_id).await?;
        if !mailer.available() {
            return Err(ErrorCode::SmtpNotConfigured.into());
        }
        mailer
            .send(message)
            .await
            .map_err(|failure| match failure.code {
                ErrorCode::EmailSendFailed => {
                    let reason = failure.param(ErrorParam::Reason).unwrap_or_default();
                    Failure::new(ErrorCode::EmailSendFailed)
                        .with(ErrorParam::Reason, redact(reason, password.as_deref()))
                }
                _ => failure,
            })
    }

    async fn resolve(&self, account_id: i64) -> DomainResult<(Arc<dyn Mailer>, Option<String>)> {
        if let Some(stored) = self.repository.find(account_id).await?
            && stored.smtp.enabled
        {
            self.ensure_host_allowed(&stored.smtp.host).await?;
            let password = self.credential(account_id, &stored).await?;
            let mailer = self.factory.build(&stored.smtp, password.as_deref())?;
            return Ok((mailer, password));
        }
        Ok((self.server_mailer.clone(), None))
    }

    /// Refuses an account SMTP host that is, or resolves to, an internal
    /// address (loopback, private, link-local, unspecified, multicast), so an
    /// account cannot use the server to reach its own network. Used when
    /// saving and again before every connection, as DNS can change. A name
    /// that does not resolve is let through: it cannot be connected to.
    async fn ensure_host_allowed(&self, host: &str) -> DomainResult<()> {
        if self.allow_private_hosts {
            return Ok(());
        }
        let addresses = match ip_literal(host) {
            Some(ip) => vec![ip],
            None => self.resolver.resolve(host).await,
        };
        if addresses.into_iter().any(is_restricted_ip) {
            return Err(Failure::new(ErrorCode::SmtpHostNotAllowed).with(ErrorParam::Name, host));
        }
        Ok(())
    }

    /// The secret the mailer authenticates with: the stored password, or for
    /// a Microsoft mailbox a valid OAuth access token (refreshed if needed).
    async fn credential(
        &self,
        account_id: i64,
        stored: &StoredAccountSmtp,
    ) -> DomainResult<Option<String>> {
        match stored.smtp.auth_method {
            SmtpAuthMethod::Password => self.open_password(stored),
            SmtpAuthMethod::Microsoft => {
                // Defense in depth: every send path passes here, so a token
                // never goes to a config other than the fixed Outlook server
                // (a row edited outside the API, or a stale one).
                let smtp = &stored.smtp;
                if !smtp.host.eq_ignore_ascii_case(MICROSOFT_HOST)
                    || smtp.port != MICROSOFT_PORT
                    || smtp.tls != SmtpTls::StartTls
                {
                    return Err(ErrorCode::SmtpMicrosoftReconnectRequired.into());
                }
                self.microsoft.access_token(account_id).await.map(Some)
            }
        }
    }

    fn open_password(&self, stored: &StoredAccountSmtp) -> DomainResult<Option<String>> {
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

fn redact(reason: &str, password: Option<&str>) -> String {
    match password {
        Some(password) if !password.is_empty() => reason.replace(password, "***"),
        _ => reason.to_string(),
    }
}
