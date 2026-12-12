use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};

use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::user::{User, normalize_username};

use super::blocking;
use super::mfa::{MfaService, RecoveryNotice};
use super::ports::{
    IssuedToken, NewSession, PasswordHasher, RateLimiter, RateScope, SessionRepository,
    StoredSession, TokenService, UserCredentials, UserRepository,
};

const TIMING_DECOY_PASSWORD: &str = "timing-decoy-password";
const CLIENT_LABEL_MAX_CHARS: usize = 120;
const UNKNOWN_CLIENT: &str = "unknown";
const KEY_SEPARATOR: char = '|';

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub token: IssuedToken,
    pub refresh_token: String,
    pub session_expires_at: DateTime<Utc>,
    pub user: User,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MfaChallenge {
    pub token: IssuedToken,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LoginOutcome {
    Session(Session),
    MfaRequired(MfaChallenge),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClientContext {
    pub ip: Option<String>,
    pub user_agent: Option<String>,
}

impl ClientContext {
    pub(super) fn address(&self) -> &str {
        self.ip.as_deref().unwrap_or(UNKNOWN_CLIENT)
    }

    fn label(&self) -> Option<String> {
        self.user_agent
            .as_deref()
            .map(str::trim)
            .filter(|agent| !agent.is_empty())
            .map(|agent| agent.chars().take(CLIENT_LABEL_MAX_CHARS).collect())
    }
}

pub struct AuthService {
    users: Arc<dyn UserRepository>,
    hasher: Arc<dyn PasswordHasher>,
    tokens: Arc<dyn TokenService>,
    sessions: Arc<dyn SessionRepository>,
    limiter: Arc<dyn RateLimiter>,
    mfa: Arc<MfaService>,
    session_lifetime: chrono::Duration,
    decoy_hash: tokio::sync::OnceCell<String>,
}

pub(super) fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut difference = a.len() ^ b.len();
    for index in 0..a.len().max(b.len()) {
        difference |=
            usize::from(a.get(index).copied().unwrap_or(0) ^ b.get(index).copied().unwrap_or(0));
    }
    difference == 0
}

/// A deactivated account can neither sign in nor keep using a session.
pub(super) fn reject_disabled(user: &User) -> DomainResult<()> {
    if user.is_disabled() {
        Err(ErrorCode::AuthAccountDisabled.into())
    } else {
        Ok(())
    }
}

pub(super) fn rate_limited(retry_after: Duration) -> Failure {
    Failure::new(ErrorCode::AuthRateLimited).with(ErrorParam::Seconds, retry_after.as_secs().max(1))
}

impl AuthService {
    pub fn new(
        users: Arc<dyn UserRepository>,
        hasher: Arc<dyn PasswordHasher>,
        tokens: Arc<dyn TokenService>,
        sessions: Arc<dyn SessionRepository>,
        limiter: Arc<dyn RateLimiter>,
        mfa: Arc<MfaService>,
        session_lifetime: chrono::Duration,
    ) -> Self {
        Self {
            users,
            hasher,
            tokens,
            sessions,
            limiter,
            mfa,
            session_lifetime,
            decoy_hash: tokio::sync::OnceCell::new(),
        }
    }

    pub async fn login(
        &self,
        username: &str,
        password: &str,
        client: &ClientContext,
    ) -> DomainResult<LoginOutcome> {
        let normalized = normalize_username(username);
        let key = format!("{}{KEY_SEPARATOR}{normalized}", client.address());
        self.limiter
            .check(RateScope::Login, &key)
            .map_err(rate_limited)?;
        self.limiter
            .check(RateScope::LoginUser, &normalized)
            .map_err(rate_limited)?;
        let credentials = match self.verify_credentials(&normalized, password).await {
            Ok(credentials) => credentials,
            Err(failure) => {
                if failure.code == ErrorCode::AuthInvalidCredentials {
                    self.limiter.record_failure(RateScope::Login, &key);
                    self.limiter
                        .record_failure(RateScope::LoginUser, &normalized);
                }
                return Err(failure);
            }
        };
        self.limiter.reset(RateScope::Login, &key);
        // Only after the password is proven: a wrong one never learns the status.
        reject_disabled(&credentials.user)?;
        if credentials.user.mfa_enabled {
            let token = self.tokens.issue_mfa(credentials.user.id)?;
            return Ok(LoginOutcome::MfaRequired(MfaChallenge { token }));
        }
        self.open_session(credentials.user, client)
            .await
            .map(LoginOutcome::Session)
    }

    pub async fn login_mfa(
        &self,
        mfa_token: &str,
        code: &str,
        client: &ClientContext,
    ) -> DomainResult<Session> {
        let claims = self.tokens.verify_mfa(mfa_token)?;
        let user = self
            .mfa
            .confirm_login_code(claims.user_id, &claims.token_id, code)
            .await?;
        self.open_session(user, client).await
    }

    pub async fn login_mfa_email(&self, mfa_token: &str) -> DomainResult<RecoveryNotice> {
        let claims = self.tokens.verify_mfa(mfa_token)?;
        self.mfa.send_recovery_code(claims.user_id).await
    }

    pub async fn login_mfa_recover(
        &self,
        mfa_token: &str,
        code: &str,
        client: &ClientContext,
    ) -> DomainResult<Session> {
        let claims = self.tokens.verify_mfa(mfa_token)?;
        let user = self.mfa.recover(claims.user_id, code).await?;
        self.open_session(user, client).await
    }

    pub async fn authenticate(&self, token: &str) -> DomainResult<User> {
        let claims = self.tokens.verify(token)?;
        let user = self
            .sessions
            .find_active_user(claims.session_id, claims.user_id, Utc::now())
            .await?
            .ok_or(Failure::new(ErrorCode::AuthTokenInvalid))?;
        reject_disabled(&user)?;
        Ok(user)
    }

    pub async fn refresh(&self, token: &str, refresh_token: Option<&str>) -> DomainResult<Session> {
        let claims = self.tokens.verify(token)?;
        let key = claims.session_id.to_string();
        self.limiter
            .check(RateScope::Refresh, &key)
            .map_err(rate_limited)?;
        let now = Utc::now();
        let session = self
            .active_session(claims.session_id, claims.user_id, now)
            .await?;
        let user = self
            .users
            .find_by_id(session.user_id)
            .await?
            .ok_or(Failure::new(ErrorCode::AuthTokenInvalid))?;
        reject_disabled(&user)?;
        let presented = refresh_token
            .map(str::trim)
            .filter(|presented| !presented.is_empty())
            .map(|presented| self.tokens.hash_refresh_token(presented));
        let Some(presented) = presented else {
            self.limiter.record_failure(RateScope::Refresh, &key);
            return Err(ErrorCode::AuthRefreshInvalid.into());
        };
        if !constant_time_eq(&presented, &session.refresh_token_hash) {
            self.sessions
                .revoke(session.id, session.user_id, now)
                .await?;
            self.limiter.record_failure(RateScope::Refresh, &key);
            return Err(ErrorCode::AuthRefreshInvalid.into());
        }
        let next_refresh = self.tokens.new_refresh_token()?;
        let rotated = self
            .sessions
            .rotate(
                session.id,
                &session.refresh_token_hash,
                &self.tokens.hash_refresh_token(&next_refresh),
                now,
            )
            .await?;
        if !rotated {
            return Err(ErrorCode::AuthRefreshInvalid.into());
        }
        let token = self.tokens.issue(user.id, session.id)?;
        self.limiter.reset(RateScope::Refresh, &key);
        Ok(Session {
            token,
            refresh_token: next_refresh,
            session_expires_at: session.expires_at,
            user,
        })
    }

    /// An expired but correctly signed token may still end its own session.
    pub fn session_id_of(&self, token: &str) -> DomainResult<i64> {
        self.tokens.verify(token).map(|claims| claims.session_id)
    }

    pub async fn logout(&self, token: &str) -> DomainResult<()> {
        let claims = self.tokens.verify_ignoring_expiry(token)?;
        self.sessions
            .revoke(claims.session_id, claims.user_id, Utc::now())
            .await
    }

    async fn verify_credentials(
        &self,
        normalized_username: &str,
        password: &str,
    ) -> DomainResult<UserCredentials> {
        let Some(credentials) = self.users.find_credentials(normalized_username).await? else {
            self.spend_decoy_verification(password).await;
            return Err(ErrorCode::AuthInvalidCredentials.into());
        };
        if !blocking::verify_password(&self.hasher, password, &credentials.password_hash).await? {
            return Err(ErrorCode::AuthInvalidCredentials.into());
        }
        Ok(credentials)
    }

    /// Opens a session for a user a trusted first factor already verified
    /// (a passkey): no password and no second step.
    pub(super) async fn open_session(
        &self,
        user: User,
        client: &ClientContext,
    ) -> DomainResult<Session> {
        reject_disabled(&user)?;
        let refresh_token = self.tokens.new_refresh_token()?;
        let stored = self
            .sessions
            .create(NewSession {
                user_id: user.id,
                refresh_token_hash: self.tokens.hash_refresh_token(&refresh_token),
                expires_at: Utc::now() + self.session_lifetime,
                client_label: client.label(),
            })
            .await?;
        let token = self.tokens.issue(user.id, stored.id)?;
        Ok(Session {
            token,
            refresh_token,
            session_expires_at: stored.expires_at,
            user,
        })
    }

    async fn active_session(
        &self,
        session_id: i64,
        user_id: i64,
        now: DateTime<Utc>,
    ) -> DomainResult<StoredSession> {
        self.sessions
            .find(session_id)
            .await?
            .filter(|session| session.user_id == user_id && session.is_active(now))
            .ok_or(Failure::new(ErrorCode::AuthTokenInvalid))
    }

    /// Spends the time of one verification so an unknown username answers as
    /// slowly as a known one. The outcome is discarded: a failure here must
    /// not change the response.
    async fn spend_decoy_verification(&self, password: &str) {
        // A failed hash is not cached: the next unknown user tries again, so
        // the decoy is never disabled for good.
        let decoy = self
            .decoy_hash
            .get_or_try_init(|| blocking::hash_password(&self.hasher, TIMING_DECOY_PASSWORD))
            .await
            .ok();
        if let Some(hash) = decoy {
            let _ = blocking::verify_password(&self.hasher, password, hash).await;
        }
    }
}
