use std::sync::Arc;

use chrono::Duration;
use serde_json::Value;
use uuid::Uuid;

use crate::domain::error::{DomainResult, ErrorCode};
use crate::domain::passkey::{
    CHALLENGE_TTL_MINUTES, ChallengeKind, Passkey, normalize_name, user_handle, user_id_from_handle,
};
use crate::domain::user::User;

use super::auth::{AuthService, ClientContext, Session, rate_limited};
use super::blocking;
use super::ports::{
    Clock, NewChallenge, NewPasskey, PasskeyEngine, PasskeyRepository, PasswordHasher, RateLimiter,
    RateScope, StoredPasskey, UserRepository, WebauthnChallengeStore,
};

const RATE_KEY_PREFIX: &str = "passkey|";

/// A sign-in the browser still has to answer.
#[derive(Debug, Clone, PartialEq)]
pub struct PasskeyLoginOffer {
    pub challenge_id: Uuid,
    /// The WebAuthn `publicKey` request options.
    pub options: Value,
}

/// A registration the browser still has to answer.
#[derive(Debug, Clone, PartialEq)]
pub struct PasskeyRegistrationOffer {
    pub challenge_id: Uuid,
    /// The WebAuthn `publicKey` creation options.
    pub options: Value,
}

pub struct PasskeyService {
    users: Arc<dyn UserRepository>,
    passkeys: Arc<dyn PasskeyRepository>,
    challenges: Arc<dyn WebauthnChallengeStore>,
    engine: Arc<dyn PasskeyEngine>,
    hasher: Arc<dyn PasswordHasher>,
    limiter: Arc<dyn RateLimiter>,
    clock: Arc<dyn Clock>,
    auth: Arc<AuthService>,
}

/// The failures that count against a client: a sign-in that was answered wrongly.
fn is_login_rejection(code: ErrorCode) -> bool {
    matches!(
        code,
        ErrorCode::PasskeyChallengeInvalid
            | ErrorCode::PasskeyUnknownCredential
            | ErrorCode::PasskeyAuthenticationFailed
    )
}

fn summary(stored: StoredPasskey) -> Passkey {
    Passkey {
        id: stored.id,
        name: stored.name,
        created_at: stored.created_at,
        last_used_at: stored.last_used_at,
    }
}

impl PasskeyService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        users: Arc<dyn UserRepository>,
        passkeys: Arc<dyn PasskeyRepository>,
        challenges: Arc<dyn WebauthnChallengeStore>,
        engine: Arc<dyn PasskeyEngine>,
        hasher: Arc<dyn PasswordHasher>,
        limiter: Arc<dyn RateLimiter>,
        clock: Arc<dyn Clock>,
        auth: Arc<AuthService>,
    ) -> Self {
        Self {
            users,
            passkeys,
            challenges,
            engine,
            hasher,
            limiter,
            clock,
            auth,
        }
    }

    /// Starts registering a passkey for `actor`, who must confirm their password.
    pub async fn start_registration(
        &self,
        actor: &User,
        password: &str,
    ) -> DomainResult<PasskeyRegistrationOffer> {
        self.check_password(actor, password).await?;
        let existing: Vec<Vec<u8>> = self
            .passkeys
            .list(actor.id)
            .await?
            .into_iter()
            .map(|stored| stored.credential_id)
            .collect();
        let start = self.engine.start_registration(
            user_handle(actor.id),
            &actor.username,
            &actor.display_name,
            &existing,
        )?;
        let challenge_id = Uuid::new_v4();
        self.challenges
            .issue(NewChallenge {
                id: challenge_id,
                user_id: Some(actor.id),
                kind: ChallengeKind::Registration,
                state: start.state,
                expires_at: self.clock.now() + Duration::minutes(CHALLENGE_TTL_MINUTES),
            })
            .await?;
        Ok(PasskeyRegistrationOffer {
            challenge_id,
            options: start.options,
        })
    }

    /// Verifies the browser's answer to a registration started by `actor` and stores the passkey.
    pub async fn finish_registration(
        &self,
        actor: &User,
        challenge_id: Uuid,
        name: &str,
        response: &Value,
    ) -> DomainResult<Passkey> {
        let name = normalize_name(name)?;
        let challenge = self
            .challenges
            .consume(challenge_id, ChallengeKind::Registration, self.clock.now())
            .await?
            .filter(|challenge| challenge.user_id == Some(actor.id))
            .ok_or(ErrorCode::PasskeyChallengeInvalid)?;
        let verified = self
            .engine
            .finish_registration(response, &challenge.state)?;
        let stored = self
            .passkeys
            .insert(NewPasskey {
                user_id: actor.id,
                credential_id: verified.credential_id,
                credential: verified.credential,
                name,
            })
            .await?;
        Ok(summary(stored))
    }

    pub async fn list(&self, actor: &User) -> DomainResult<Vec<Passkey>> {
        Ok(self
            .passkeys
            .list(actor.id)
            .await?
            .into_iter()
            .map(summary)
            .collect())
    }

    /// Deletes one of `actor`'s own passkeys; another account's id is "not found".
    pub async fn delete(&self, actor: &User, id: i64) -> DomainResult<()> {
        if self.passkeys.delete(actor.id, id).await? {
            Ok(())
        } else {
            Err(ErrorCode::PasskeyNotFound.into())
        }
    }

    /// Starts a usernameless sign-in. Starting is not a failure: anyone may
    /// ask, and a web client may do so on every visit. Each call only uses up
    /// a generous per-client usage budget (each one stores a challenge), which
    /// a successful sign-in resets. A client that keeps failing the sign-in
    /// is turned away too.
    pub async fn start_login(&self, client: &ClientContext) -> DomainResult<PasskeyLoginOffer> {
        self.limiter
            .check(RateScope::PasskeyLogin, client.address())
            .map_err(rate_limited)?;
        self.limiter
            .check(RateScope::PasskeyLoginStart, client.address())
            .map_err(rate_limited)?;
        // The limiter only knows how to count; for this scope it counts uses.
        self.limiter
            .record_failure(RateScope::PasskeyLoginStart, client.address());
        let start = self.engine.start_authentication()?;
        let challenge_id = Uuid::new_v4();
        self.challenges
            .issue(NewChallenge {
                id: challenge_id,
                user_id: None,
                kind: ChallengeKind::Authentication,
                state: start.state,
                expires_at: self.clock.now() + Duration::minutes(CHALLENGE_TTL_MINUTES),
            })
            .await?;
        Ok(PasskeyLoginOffer {
            challenge_id,
            options: start.options,
        })
    }

    /// Verifies the browser's answer to a sign-in and opens a session. The
    /// passkey is the whole proof: neither the password nor TOTP is asked.
    pub async fn finish_login(
        &self,
        challenge_id: Uuid,
        response: &Value,
        client: &ClientContext,
    ) -> DomainResult<Session> {
        let key = client.address();
        self.limiter
            .check(RateScope::PasskeyLogin, key)
            .map_err(rate_limited)?;
        match self.verify_login(challenge_id, response).await {
            Ok(user) => {
                self.limiter.reset(RateScope::PasskeyLogin, key);
                self.limiter.reset(RateScope::PasskeyLoginStart, key);
                self.auth.open_session(user, client).await
            }
            Err(failure) => {
                if is_login_rejection(failure.code) {
                    self.limiter.record_failure(RateScope::PasskeyLogin, key);
                }
                Err(failure)
            }
        }
    }

    async fn verify_login(&self, challenge_id: Uuid, response: &Value) -> DomainResult<User> {
        let now = self.clock.now();
        let challenge = self
            .challenges
            .consume(challenge_id, ChallengeKind::Authentication, now)
            .await?
            .ok_or(ErrorCode::PasskeyChallengeInvalid)?;
        let presented = self.engine.identify_authentication(response)?;
        let stored = self
            .passkeys
            .find_by_credential_id(&presented.credential_id)
            .await?
            .filter(|stored| user_id_from_handle(presented.user_handle) == Some(stored.user_id))
            .ok_or(ErrorCode::PasskeyUnknownCredential)?;
        let user = self
            .users
            .find_by_id(stored.user_id)
            .await?
            .ok_or(ErrorCode::PasskeyUnknownCredential)?;
        let updated =
            self.engine
                .finish_authentication(response, &challenge.state, &stored.credential)?;
        self.passkeys.record_use(stored.id, &updated, now).await?;
        Ok(user)
    }

    async fn check_password(&self, actor: &User, password: &str) -> DomainResult<()> {
        let key = format!("{RATE_KEY_PREFIX}{}", actor.id);
        self.limiter
            .check(RateScope::MfaVerify, &key)
            .map_err(rate_limited)?;
        let credentials = self.users.find_credentials(&actor.username).await?;
        let password_ok = match credentials {
            Some(credentials) => {
                blocking::verify_password(&self.hasher, password, &credentials.password_hash)
                    .await?
            }
            None => false,
        };
        if password_ok {
            self.limiter.reset(RateScope::MfaVerify, &key);
            Ok(())
        } else {
            self.limiter.record_failure(RateScope::MfaVerify, &key);
            Err(ErrorCode::PasskeyPasswordInvalid.into())
        }
    }
}
