use std::sync::{Arc, RwLock};

use async_trait::async_trait;

use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::mfa::normalize_email;
use crate::domain::smtp::{AccountSmtpInput, StoredAccountSmtp, test_email_content};
use crate::domain::system_mail::StoredSystemMail;
use crate::domain::user::User;

use super::auth::rate_limited;
use super::ports::{
    EmailMessage, HostResolver, Mailer, MailerFactory, RateLimiter, RateScope, SecretSealer,
    SystemMailSettingsRepository,
};
use super::smtp::{ensure_host_allowed, redact, seal_settings};

/// The server's own mailer, built from the settings an administrator saved.
/// It is unavailable (like no SMTP at all) while there are no settings or
/// they are disabled. The built mailer is cached: `refresh` loads it, and the
/// settings service calls it after every save, so no restart is needed.
pub struct SystemMailer {
    repository: Arc<dyn SystemMailSettingsRepository>,
    secrets: Arc<dyn SecretSealer>,
    factory: Arc<dyn MailerFactory>,
    cached: RwLock<Option<Arc<dyn Mailer>>>,
}

impl SystemMailer {
    pub fn new(
        repository: Arc<dyn SystemMailSettingsRepository>,
        secrets: Arc<dyn SecretSealer>,
        factory: Arc<dyn MailerFactory>,
    ) -> Self {
        Self {
            repository,
            secrets,
            factory,
            cached: RwLock::new(None),
        }
    }

    /// Rebuilds the cached mailer from the stored settings. A failure (an
    /// unreadable row, a password that cannot be opened) leaves the mailer
    /// unavailable and is reported to the caller.
    pub async fn refresh(&self) -> DomainResult<()> {
        let built = self.build().await;
        let mailer = built.as_ref().ok().cloned().flatten();
        *self.cached.write().unwrap_or_else(|e| e.into_inner()) = mailer;
        built.map(|_| ())
    }

    async fn build(&self) -> DomainResult<Option<Arc<dyn Mailer>>> {
        let Some(row) = self.repository.get().await? else {
            return Ok(None);
        };
        if !row.stored.smtp.enabled {
            return Ok(None);
        }
        let password = open_password(self.secrets.as_ref(), &row.stored)?;
        self.factory
            .build(&row.stored.smtp, password.as_deref())
            .map(Some)
    }

    fn current(&self) -> Option<Arc<dyn Mailer>> {
        self.cached
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

#[async_trait]
impl Mailer for SystemMailer {
    fn available(&self) -> bool {
        self.current().is_some_and(|mailer| mailer.available())
    }

    async fn send(&self, message: EmailMessage) -> DomainResult<()> {
        match self.current() {
            Some(mailer) => mailer.send(message).await,
            None => Err(ErrorCode::MfaEmailUnavailable.into()),
        }
    }

    async fn send_with_known_outcome(&self, message: EmailMessage) -> DomainResult<()> {
        match self.current() {
            Some(mailer) => mailer.send_with_known_outcome(message).await,
            None => Err(ErrorCode::MfaEmailUnavailable.into()),
        }
    }
}

fn open_password(
    secrets: &dyn SecretSealer,
    stored: &StoredAccountSmtp,
) -> DomainResult<Option<String>> {
    stored
        .sealed_password
        .as_deref()
        .map(|sealed| {
            let plain = secrets.open(sealed)?;
            String::from_utf8(plain).map_err(Failure::internal)
        })
        .transpose()
}

/// What the administrator submits for the server's mail settings.
#[derive(Debug, Clone)]
pub struct SystemMailInput {
    pub smtp: AccountSmtpInput,
    /// Removes the stored password (unless a new one is sent).
    pub clear_password: bool,
}

/// What happened to the environment seed at startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeedOutcome {
    /// No `SMTP_*` environment to seed from.
    NotConfigured,
    /// The environment values were stored.
    Seeded,
    /// Settings already exist: the environment is ignored.
    RowExists,
    /// No encryption key to seal the password with: nothing was stored.
    KeyMissing,
}

/// Administration of the server's outgoing mail.
pub struct SystemMailService {
    repository: Arc<dyn SystemMailSettingsRepository>,
    mailer: Arc<SystemMailer>,
    secrets: Arc<dyn SecretSealer>,
    factory: Arc<dyn MailerFactory>,
    resolver: Arc<dyn HostResolver>,
    allow_private_hosts: bool,
    limiter: Arc<dyn RateLimiter>,
}

impl SystemMailService {
    pub fn new(
        repository: Arc<dyn SystemMailSettingsRepository>,
        mailer: Arc<SystemMailer>,
        secrets: Arc<dyn SecretSealer>,
        factory: Arc<dyn MailerFactory>,
        resolver: Arc<dyn HostResolver>,
        allow_private_hosts: bool,
        limiter: Arc<dyn RateLimiter>,
    ) -> Self {
        Self {
            repository,
            mailer,
            secrets,
            factory,
            resolver,
            allow_private_hosts,
            limiter,
        }
    }

    /// Whether the runtime mailer can send.
    pub fn available(&self) -> bool {
        self.mailer.available()
    }

    /// The saved settings (the password never leaves: only `password_set`),
    /// or `None` while nothing was configured.
    pub async fn get(&self) -> DomainResult<Option<StoredSystemMail>> {
        self.repository.get().await
    }

    /// Validates and saves the settings, then reloads the mailer.
    pub async fn update(
        &self,
        actor: &User,
        input: &SystemMailInput,
    ) -> DomainResult<StoredSystemMail> {
        let stored = self.prepare(input).await?;
        stored.smtp.ensure_credentials_over_tls()?;
        let saved = self.repository.save(&stored, Some(actor.id)).await?;
        if let Err(failure) = self.mailer.refresh().await {
            // Saved but unusable (for instance the key changed): the mailer
            // stays unavailable rather than failing the save.
            tracing::warn!(code = %failure.code, "system mail settings could not be loaded");
        }
        Ok(saved)
    }

    /// Sends a test email to `to` with `submitted` (not saved) or, without
    /// them, the saved settings, enabled or not.
    pub async fn send_test(
        &self,
        actor: &User,
        to: &str,
        submitted: Option<&SystemMailInput>,
    ) -> DomainResult<()> {
        let (subject, body) = test_email_content(None, None)?;
        let key = format!("system:{}", actor.id);
        self.limiter
            .check(RateScope::SmtpTest, &key)
            .map_err(rate_limited)?;
        self.limiter.record_failure(RateScope::SmtpTest, &key);
        let target = normalize_email(to)?;
        let stored = match submitted {
            Some(input) => self.prepare(input).await?,
            None => {
                let row = self
                    .repository
                    .get()
                    .await?
                    .ok_or_else(|| Failure::new(ErrorCode::SmtpNotConfigured))?;
                self.ensure_host_allowed(&row.stored.smtp.host).await?;
                row.stored
            }
        };
        let password = open_password(self.secrets.as_ref(), &stored)?;
        let mailer = self.factory.build(&stored.smtp, password.as_deref())?;
        mailer
            .send(EmailMessage {
                to: target,
                cc: Vec::new(),
                bcc: Vec::new(),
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

    /// Startup: stores the environment's settings when there are none, then
    /// loads the mailer. The environment is trusted (no private-host check).
    pub async fn seed_and_load(&self, env: Option<&AccountSmtpInput>) -> DomainResult<SeedOutcome> {
        let outcome = match env {
            None => SeedOutcome::NotConfigured,
            Some(_) if self.repository.get().await?.is_some() => SeedOutcome::RowExists,
            Some(_) if !self.secrets.available() => SeedOutcome::KeyMissing,
            Some(input) => {
                let stored = seal_settings(self.secrets.as_ref(), None, input.prepare()?, false)?;
                if self.repository.seed(&stored).await? {
                    SeedOutcome::Seeded
                } else {
                    SeedOutcome::RowExists
                }
            }
        };
        self.mailer.refresh().await?;
        Ok(outcome)
    }

    /// Validated, host-checked and sealed settings; the stored password is
    /// kept unless a new one comes or `clear_password`.
    async fn prepare(&self, input: &SystemMailInput) -> DomainResult<StoredAccountSmtp> {
        let prepared = input.smtp.prepare()?;
        self.ensure_host_allowed(&prepared.smtp.host).await?;
        let current = self.repository.get().await?.map(|row| row.stored);
        seal_settings(
            self.secrets.as_ref(),
            current.as_ref(),
            prepared,
            input.clear_password,
        )
    }

    async fn ensure_host_allowed(&self, host: &str) -> DomainResult<()> {
        ensure_host_allowed(self.resolver.as_ref(), self.allow_private_hosts, host).await
    }
}
