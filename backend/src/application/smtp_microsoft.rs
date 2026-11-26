use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::Duration;

use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::mfa::normalize_email;
use crate::domain::smtp::{AccountSmtp, OauthStatus};
use crate::domain::user::User;

use super::access::AccessService;
use super::auth::rate_limited;
use super::ports::{
    AccountSmtpRepository, Clock, DevicePoll, MicrosoftConnection, MicrosoftOAuth, OAuthSession,
    OAuthTokens, RateLimiter, RateScope, RefreshOutcome, SecretSealer, SmtpOAuthRepository,
};

/// An access token that expires sooner than this is refreshed before use.
const REFRESH_MARGIN_MINUTES: i64 = 5;
/// Seconds added to the polling interval when Microsoft says `slow_down`.
const SLOW_DOWN_SECONDS: i64 = 5;
const SESSION_ID_BYTES: usize = 16;

/// What the owner needs to authorize the account on Microsoft's device page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSession {
    pub session_id: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    pub interval: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PollOutcome {
    Pending,
    Connected(AccountSmtp),
    Expired,
    Declined,
    Failed(ErrorCode),
}

/// The Microsoft (Outlook.com personal) side of an account's SMTP: the
/// device code connection and the tokens that authenticate every send.
pub struct MicrosoftSmtp {
    access: Arc<AccessService>,
    repository: Arc<dyn SmtpOAuthRepository>,
    smtp: Arc<dyn AccountSmtpRepository>,
    oauth: Arc<dyn MicrosoftOAuth>,
    secrets: Arc<dyn SecretSealer>,
    limiter: Arc<dyn RateLimiter>,
    clock: Arc<dyn Clock>,
    /// One in-process lock per account: callers of the same process queue up
    /// instead of all waiting on the database row lock.
    refreshing: Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>,
}

impl MicrosoftSmtp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        access: Arc<AccessService>,
        repository: Arc<dyn SmtpOAuthRepository>,
        smtp: Arc<dyn AccountSmtpRepository>,
        oauth: Arc<dyn MicrosoftOAuth>,
        secrets: Arc<dyn SecretSealer>,
        limiter: Arc<dyn RateLimiter>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            access,
            repository,
            smtp,
            oauth,
            secrets,
            limiter,
            clock,
            refreshing: Mutex::new(HashMap::new()),
        }
    }

    pub fn available(&self) -> bool {
        self.oauth.available()
    }

    /// Starts the device code flow for the account.
    pub async fn connect(&self, actor: &User, account_id: i64) -> DomainResult<DeviceSession> {
        self.access.require_owner(actor, account_id).await?;
        if !self.oauth.available() {
            return Err(ErrorCode::SmtpMicrosoftUnavailable.into());
        }
        if !self.secrets.available() {
            return Err(ErrorCode::SmtpSecretKeyMissing.into());
        }
        let key = account_id.to_string();
        self.limiter
            .check(RateScope::SmtpOAuth, &key)
            .map_err(rate_limited)?;
        // Every attempt counts: each one is a request to Microsoft.
        self.limiter.record_failure(RateScope::SmtpOAuth, &key);
        let code = self.oauth.start_device_code().await?;
        let now = self.clock.now();
        let interval = i64::try_from(code.interval)
            .map_err(Failure::internal)?
            .max(1);
        let expires_in = i64::try_from(code.expires_in).map_err(Failure::internal)?;
        let session = OAuthSession {
            id: random_id()?,
            account_id,
            user_id: actor.id,
            device_code_sealed: self.secrets.seal(code.device_code.as_bytes())?,
            expires_at: now + Duration::seconds(expires_in),
            interval_seconds: interval,
            next_poll_at: now + Duration::seconds(interval),
            created_at: now,
        };
        self.repository.create_session(&session, now).await?;
        Ok(DeviceSession {
            session_id: session.id,
            user_code: code.user_code,
            verification_uri: code.verification_uri,
            expires_at: session.expires_at,
            interval,
        })
    }

    /// Asks Microsoft whether the user authorized the device, at most once
    /// per session interval. A session of another account or user is not
    /// found.
    pub async fn poll(
        &self,
        actor: &User,
        account_id: i64,
        session_id: &str,
    ) -> DomainResult<PollOutcome> {
        self.access.require_owner(actor, account_id).await?;
        let session = self
            .repository
            .find_session(session_id)
            .await?
            .filter(|session| session.account_id == account_id && session.user_id == actor.id)
            .ok_or_else(|| Failure::new(ErrorCode::SmtpMicrosoftSessionNotFound))?;
        let now = self.clock.now();
        if session.expires_at <= now {
            self.repository.delete_session(&session.id).await?;
            return Ok(PollOutcome::Expired);
        }
        let next = now + Duration::seconds(session.interval_seconds);
        if !self.repository.claim_poll(&session.id, now, next).await? {
            return Ok(PollOutcome::Pending);
        }
        let device_code = String::from_utf8(self.secrets.open(&session.device_code_sealed)?)
            .map_err(Failure::internal)?;
        let result = match self.oauth.poll(&device_code).await {
            Ok(result) => result,
            // Transient (network, timeout, 5xx, unexpected reply): the
            // session stays valid and the claim above already spaces the
            // next attempt one interval ahead, so the pairing goes on.
            // Definitive failures arrive as `DevicePoll` values below.
            Err(failure) => {
                tracing::warn!(
                    code = ?failure.code,
                    account_id,
                    "microsoft device poll failed transiently; session kept"
                );
                return Ok(PollOutcome::Pending);
            }
        };
        match result {
            DevicePoll::Pending => Ok(PollOutcome::Pending),
            DevicePoll::SlowDown => {
                let interval = session.interval_seconds + SLOW_DOWN_SECONDS;
                self.repository
                    .reschedule_session(&session.id, interval, now + Duration::seconds(interval))
                    .await?;
                Ok(PollOutcome::Pending)
            }
            DevicePoll::Declined => self.finish(&session, PollOutcome::Declined).await,
            DevicePoll::Expired => self.finish(&session, PollOutcome::Expired).await,
            DevicePoll::Failed(_) => {
                self.finish(
                    &session,
                    PollOutcome::Failed(ErrorCode::SmtpMicrosoftFailed),
                )
                .await
            }
            DevicePoll::Granted(tokens) => self.granted(&session, tokens).await,
        }
    }

    /// Drops the tokens and disables the account's SMTP.
    pub async fn disconnect(&self, actor: &User, account_id: i64) -> DomainResult<()> {
        self.access.require_owner(actor, account_id).await?;
        self.repository.disconnect(account_id).await
    }

    /// A valid access token for the account, refreshing it first when it
    /// expires within five minutes.
    ///
    /// Single flight: refresh tokens rotate, so two refreshes at once would
    /// leave one caller with a dead token. Callers of this process queue on
    /// a per-account mutex; those of other processes queue on the database
    /// row lock taken by `lock_tokens`, and each re-checks the expiry after
    /// getting its turn, so the first refreshes and the rest reuse the result.
    pub async fn access_token(&self, account_id: i64) -> DomainResult<String> {
        let gate = self
            .refreshing
            .lock()
            .map_err(|_| Failure::internal("refresh lock poisoned"))?
            .entry(account_id)
            .or_default()
            .clone();
        let _turn = gate.lock().await;
        let reconnect = || Failure::new(ErrorCode::SmtpMicrosoftReconnectRequired);
        let lock = self
            .repository
            .lock_tokens(account_id)
            .await?
            .ok_or_else(reconnect)?;
        let stored = lock.tokens().clone();
        if stored.status == OauthStatus::ReconnectRequired {
            return Err(reconnect());
        }
        let now = self.clock.now();
        if let (Some(sealed), Some(expires)) = (&stored.access_sealed, stored.access_expires_at)
            && expires > now + Duration::minutes(REFRESH_MARGIN_MINUTES)
        {
            return self.open_text(sealed);
        }
        let refresh = self.open_text(&stored.refresh_sealed)?;
        match self.oauth.refresh(&refresh).await? {
            RefreshOutcome::InvalidGrant => {
                lock.require_reconnect().await?;
                Err(reconnect())
            }
            RefreshOutcome::Granted(tokens) => {
                let access_sealed = self.secrets.seal(tokens.access.as_bytes())?;
                let refresh_sealed = self.secrets.seal(tokens.refresh.as_bytes())?;
                lock.store(
                    refresh_sealed,
                    access_sealed,
                    now + Duration::seconds(tokens.expires_in),
                )
                .await?;
                Ok(tokens.access)
            }
        }
    }

    async fn granted(
        &self,
        session: &OAuthSession,
        tokens: OAuthTokens,
    ) -> DomainResult<PollOutcome> {
        let email = tokens
            .email
            .as_deref()
            .and_then(|email| normalize_email(email).ok());
        let Some(email) = email else {
            return self
                .finish(session, PollOutcome::Failed(ErrorCode::SmtpMicrosoftFailed))
                .await;
        };
        let now = self.clock.now();
        let from_name = self
            .smtp
            .find(session.account_id)
            .await?
            .map(|stored| stored.smtp.from_name)
            .unwrap_or_default();
        let connection = MicrosoftConnection {
            email,
            from_name,
            refresh_sealed: self.secrets.seal(tokens.refresh.as_bytes())?,
            access_sealed: self.secrets.seal(tokens.access.as_bytes())?,
            access_expires_at: now + Duration::seconds(tokens.expires_in),
        };
        let smtp = self
            .repository
            .connect(session.account_id, &session.id, &connection)
            .await?;
        Ok(PollOutcome::Connected(smtp))
    }

    async fn finish(
        &self,
        session: &OAuthSession,
        outcome: PollOutcome,
    ) -> DomainResult<PollOutcome> {
        self.repository.delete_session(&session.id).await?;
        Ok(outcome)
    }

    fn open_text(&self, sealed: &[u8]) -> DomainResult<String> {
        String::from_utf8(self.secrets.open(sealed)?).map_err(Failure::internal)
    }
}

/// 128 random bits as hex: the session id is a bearer-like handle, though it
/// is also bound to the account and the user.
fn random_id() -> DomainResult<String> {
    let mut bytes = [0u8; SESSION_ID_BYTES];
    getrandom::fill(&mut bytes).map_err(Failure::internal)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
