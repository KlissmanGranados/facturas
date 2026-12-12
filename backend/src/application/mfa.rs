use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::mfa::{
    CODE_MAX_ATTEMPTS, CODE_TTL_MINUTES, EmailPurpose, mask_email, normalize_code, normalize_email,
};
use crate::domain::settings::Language;
use crate::domain::user::User;

use super::auth::{constant_time_eq, rate_limited, reject_disabled};
use super::blocking;
use super::notifications::{Notice, Notifier, compose};
use super::ports::{
    EmailCodeRepository, Mailer, NewEmailCode, PasswordHasher, RateLimiter, RateScope,
    SecurityRecord, SecurityRepository, SessionRepository, SettingsRepository, StoredEmailCode,
    TokenService, TotpEngine, UserRepository,
};

const KEY_SEPARATOR: char = '|';
const VERIFY_KEY: &str = "verify";
const RECOVERY_KEY: &str = "recovery";
const DISABLE_KEY: &str = "disable";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MfaSetup {
    pub secret: String,
    pub otpauth_url: String,
    pub qr_png_base64: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryNotice {
    pub email_hint: String,
    pub expires_at: DateTime<Utc>,
}

pub struct MfaService {
    users: Arc<dyn UserRepository>,
    security: Arc<dyn SecurityRepository>,
    codes: Arc<dyn EmailCodeRepository>,
    mailer: Arc<dyn Mailer>,
    totp: Arc<dyn TotpEngine>,
    tokens: Arc<dyn TokenService>,
    hasher: Arc<dyn PasswordHasher>,
    settings: Arc<dyn SettingsRepository>,
    sessions: Arc<dyn SessionRepository>,
    limiter: Arc<dyn RateLimiter>,
    notifier: Notifier,
}

fn scoped_key(kind: &str, user_id: i64) -> String {
    format!("{kind}{KEY_SEPARATOR}{user_id}")
}

impl MfaService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        users: Arc<dyn UserRepository>,
        security: Arc<dyn SecurityRepository>,
        codes: Arc<dyn EmailCodeRepository>,
        mailer: Arc<dyn Mailer>,
        totp: Arc<dyn TotpEngine>,
        tokens: Arc<dyn TokenService>,
        hasher: Arc<dyn PasswordHasher>,
        settings: Arc<dyn SettingsRepository>,
        sessions: Arc<dyn SessionRepository>,
        limiter: Arc<dyn RateLimiter>,
    ) -> Self {
        Self {
            notifier: Notifier::new(mailer.clone(), settings.clone()),
            users,
            security,
            codes,
            mailer,
            totp,
            tokens,
            hasher,
            settings,
            sessions,
            limiter,
        }
    }

    /// The queue of the notices sent after a change to two-step verification.
    pub fn notifier(&self) -> &Notifier {
        &self.notifier
    }

    pub async fn set_email(&self, actor: &User, raw: &str) -> DomainResult<User> {
        self.require_mailer()?;
        let key = scoped_key(VERIFY_KEY, actor.id);
        self.limiter
            .check(RateScope::EmailSend, &key)
            .map_err(rate_limited)?;
        let email = match normalize_email(raw) {
            Ok(email) => email,
            Err(failure) => {
                self.limiter.record_failure(RateScope::EmailSend, &key);
                return Err(failure);
            }
        };
        let record = self.security.find(actor.id).await?;
        if record.mfa_enabled {
            return Err(ErrorCode::MfaEmailLocked.into());
        }
        let unchanged = record.email.as_deref() == Some(email.as_str());
        if unchanged && record.email_verified {
            return self.reload(actor.id).await;
        }
        if !unchanged {
            self.security.set_email(actor.id, &email).await?;
        }
        self.send_code(actor.id, EmailPurpose::VerifyEmail, &email, &key)
            .await?;
        self.reload(actor.id).await
    }

    pub async fn verify_email(&self, actor: &User, code: &str) -> DomainResult<User> {
        let key = actor.id.to_string();
        self.limiter
            .check(RateScope::EmailVerify, &key)
            .map_err(rate_limited)?;
        let outcome = self
            .check_code(
                actor.id,
                EmailPurpose::VerifyEmail,
                code,
                ErrorCode::EmailCodeInvalid,
            )
            .await;
        let stored = self.settle(RateScope::EmailVerify, &key, outcome)?;
        let verified = self
            .security
            .mark_email_verified(actor.id, &stored.target_email, Utc::now())
            .await?;
        if !verified {
            return Err(ErrorCode::EmailCodeInvalid.into());
        }
        self.reload(actor.id).await
    }

    pub async fn setup(&self, actor: &User) -> DomainResult<MfaSetup> {
        self.require_totp()?;
        let record = self.security.find(actor.id).await?;
        if record.mfa_enabled {
            return Err(ErrorCode::MfaAlreadyEnabled.into());
        }
        if record.email.is_none() || !record.email_verified {
            return Err(ErrorCode::MfaEmailUnverified.into());
        }
        let enrollment = self.totp.enroll(&actor.username)?;
        self.security
            .set_pending_secret(actor.id, &enrollment.sealed_secret)
            .await?;
        Ok(MfaSetup {
            secret: enrollment.secret,
            otpauth_url: enrollment.otpauth_url,
            qr_png_base64: enrollment.qr_png_base64,
        })
    }

    pub async fn enable(&self, actor: &User, password: &str, code: &str) -> DomainResult<User> {
        self.require_totp()?;
        self.require_mailer()?;
        let record = self.security.find(actor.id).await?;
        if record.mfa_enabled {
            return Err(ErrorCode::MfaAlreadyEnabled.into());
        }
        let pending = record
            .mfa_pending_secret
            .as_deref()
            .ok_or(Failure::new(ErrorCode::MfaSetupRequired))?;
        let key = actor.id.to_string();
        self.limiter
            .check(RateScope::MfaVerify, &key)
            .map_err(rate_limited)?;
        self.check_password(actor, password, &key).await?;
        let step = self
            .totp
            .verify(pending, &normalize_code(code), Utc::now())?;
        let Some(step) = step else {
            return Err(self.reject_code(RateScope::MfaVerify, &key));
        };
        if !self.security.enable_mfa(actor.id, step, Utc::now()).await? {
            return Err(ErrorCode::MfaAlreadyEnabled.into());
        }
        self.limiter.reset(RateScope::MfaVerify, &key);
        self.notify(&record, Notice::MfaEnabled, actor.id);
        self.reload(actor.id).await
    }

    pub async fn disable(
        &self,
        actor: &User,
        keep_session: i64,
        password: &str,
        email_code: &str,
    ) -> DomainResult<User> {
        let record = self.security.find(actor.id).await?;
        if !record.mfa_enabled {
            return Err(ErrorCode::MfaNotEnabled.into());
        }
        let key = actor.id.to_string();
        self.limiter
            .check(RateScope::MfaVerify, &key)
            .map_err(rate_limited)?;
        self.check_password(actor, password, &key).await?;
        let outcome = self
            .check_code(
                actor.id,
                EmailPurpose::MfaDisable,
                email_code,
                ErrorCode::EmailCodeInvalid,
            )
            .await;
        if outcome.is_err() {
            self.limiter.record_failure(RateScope::MfaVerify, &key);
        }
        outcome?;
        self.security.disable_mfa(actor.id).await?;
        self.sessions
            .revoke_all(actor.id, Some(keep_session), Utc::now())
            .await?;
        self.limiter.reset(RateScope::MfaVerify, &key);
        self.notify(&record, Notice::MfaDisabled, actor.id);
        self.reload(actor.id).await
    }

    pub async fn send_disable_code(&self, actor: &User) -> DomainResult<RecoveryNotice> {
        self.require_mailer()?;
        let record = self.security.find(actor.id).await?;
        if !record.mfa_enabled {
            return Err(ErrorCode::MfaNotEnabled.into());
        }
        let email = record
            .email
            .as_deref()
            .filter(|_| record.email_verified)
            .ok_or(Failure::new(ErrorCode::MfaEmailUnverified))?;
        let key = scoped_key(DISABLE_KEY, actor.id);
        self.limiter
            .check(RateScope::EmailSend, &key)
            .map_err(rate_limited)?;
        let expires_at = self
            .send_code(actor.id, EmailPurpose::MfaDisable, email, &key)
            .await?;
        Ok(RecoveryNotice {
            email_hint: mask_email(email),
            expires_at,
        })
    }

    pub async fn confirm_login_code(
        &self,
        user_id: i64,
        token_id: &str,
        code: &str,
    ) -> DomainResult<User> {
        self.require_totp()?;
        let key = user_id.to_string();
        self.limiter
            .check(RateScope::MfaToken, token_id)
            .map_err(rate_limited)?;
        self.limiter
            .check(RateScope::MfaUser, &key)
            .map_err(rate_limited)?;
        let user = self.challenged_user(user_id).await?;
        let record = self.security.find(user_id).await?;
        let secret = record
            .mfa_secret
            .as_deref()
            .ok_or(Failure::new(ErrorCode::MfaTokenInvalid))?;
        if !self.claim_code(user_id, secret, code).await? {
            self.limiter.record_failure(RateScope::MfaToken, token_id);
            self.limiter.record_failure(RateScope::MfaUser, &key);
            return Err(ErrorCode::MfaCodeInvalid.into());
        }
        self.limiter.reset(RateScope::MfaToken, token_id);
        self.limiter.reset(RateScope::MfaUser, &key);
        Ok(user)
    }

    pub async fn send_recovery_code(&self, user_id: i64) -> DomainResult<RecoveryNotice> {
        self.require_mailer()?;
        self.challenged_user(user_id).await?;
        let record = self.security.find(user_id).await?;
        let email = record
            .email
            .as_deref()
            .filter(|_| record.email_verified)
            .ok_or(Failure::new(ErrorCode::MfaEmailUnverified))?;
        let key = scoped_key(RECOVERY_KEY, user_id);
        self.limiter
            .check(RateScope::EmailSend, &key)
            .map_err(rate_limited)?;
        let expires_at = self
            .send_code(user_id, EmailPurpose::MfaRecovery, email, &key)
            .await?;
        Ok(RecoveryNotice {
            email_hint: mask_email(email),
            expires_at,
        })
    }

    pub async fn recover(&self, user_id: i64, code: &str) -> DomainResult<User> {
        self.challenged_user(user_id).await?;
        let key = scoped_key(RECOVERY_KEY, user_id);
        self.limiter
            .check(RateScope::EmailVerify, &key)
            .map_err(rate_limited)?;
        let outcome = self
            .check_code(
                user_id,
                EmailPurpose::MfaRecovery,
                code,
                ErrorCode::MfaCodeInvalid,
            )
            .await;
        self.settle(RateScope::EmailVerify, &key, outcome)?;
        let record = self.security.find(user_id).await?;
        self.security.disable_mfa(user_id).await?;
        self.sessions.revoke_all(user_id, None, Utc::now()).await?;
        self.notify(&record, Notice::MfaRecoveryLogin, user_id);
        self.reload(user_id).await
    }

    async fn check_password(&self, actor: &User, password: &str, key: &str) -> DomainResult<()> {
        let credentials = self.users.find_credentials(&actor.username).await?;
        let password_ok = match credentials {
            Some(credentials) => {
                blocking::verify_password(&self.hasher, password, &credentials.password_hash)
                    .await?
            }
            None => false,
        };
        if password_ok {
            Ok(())
        } else {
            self.limiter.record_failure(RateScope::MfaVerify, key);
            Err(ErrorCode::MfaPasswordInvalid.into())
        }
    }

    fn require_mailer(&self) -> DomainResult<()> {
        if self.mailer.available() {
            Ok(())
        } else {
            Err(ErrorCode::MfaEmailUnavailable.into())
        }
    }

    fn require_totp(&self) -> DomainResult<()> {
        if self.totp.available() {
            Ok(())
        } else {
            Err(ErrorCode::MfaUnavailable.into())
        }
    }

    async fn reload(&self, user_id: i64) -> DomainResult<User> {
        self.users
            .find_by_id(user_id)
            .await?
            .ok_or(Failure::new(ErrorCode::AuthTokenInvalid))
    }

    async fn challenged_user(&self, user_id: i64) -> DomainResult<User> {
        self.users
            .find_by_id(user_id)
            .await?
            .filter(|user| user.mfa_enabled)
            .ok_or(Failure::new(ErrorCode::MfaTokenInvalid))
            .and_then(|user| reject_disabled(&user).map(|()| user))
    }

    fn reject_code(&self, scope: RateScope, key: &str) -> Failure {
        self.limiter.record_failure(scope, key);
        Failure::new(ErrorCode::MfaCodeInvalid)
    }

    async fn claim_code(&self, user_id: i64, secret: &[u8], code: &str) -> DomainResult<bool> {
        let step = self
            .totp
            .verify(secret, &normalize_code(code), Utc::now())?;
        match step {
            Some(step) => self.security.claim_step(user_id, step).await,
            None => Ok(false),
        }
    }

    fn settle<T>(&self, scope: RateScope, key: &str, outcome: DomainResult<T>) -> DomainResult<T> {
        match &outcome {
            Ok(_) => self.limiter.reset(scope, key),
            Err(_) => self.limiter.record_failure(scope, key),
        }
        outcome
    }

    async fn check_code(
        &self,
        user_id: i64,
        purpose: EmailPurpose,
        raw: &str,
        invalid: ErrorCode,
    ) -> DomainResult<StoredEmailCode> {
        let now = Utc::now();
        let stored = self
            .codes
            .take_attempt(user_id, purpose, now, CODE_MAX_ATTEMPTS)
            .await?
            .ok_or(Failure::new(invalid))?;
        let presented = self
            .tokens
            .hash_email_code(user_id, purpose, &normalize_code(raw));
        if !constant_time_eq(&presented, &stored.code_hash) {
            return Err(invalid.into());
        }
        if !self.codes.consume(stored.id, now).await? {
            return Err(invalid.into());
        }
        Ok(stored)
    }

    async fn send_code(
        &self,
        user_id: i64,
        purpose: EmailPurpose,
        email: &str,
        limiter_key: &str,
    ) -> DomainResult<DateTime<Utc>> {
        let code = self.tokens.new_email_code()?;
        let expires_at = Utc::now() + chrono::Duration::minutes(CODE_TTL_MINUTES);
        self.codes
            .issue(NewEmailCode {
                user_id,
                purpose,
                code_hash: self.tokens.hash_email_code(user_id, purpose, &code),
                target_email: email.to_string(),
                expires_at,
            })
            .await?;
        let notice = match purpose {
            EmailPurpose::VerifyEmail => Notice::VerifyEmail { code: &code },
            EmailPurpose::MfaRecovery => Notice::MfaRecoveryCode { code: &code },
            EmailPurpose::MfaDisable => Notice::MfaDisableCode { code: &code },
        };
        let language = self.language_of(user_id).await;
        self.mailer.send(compose(email, language, &notice)).await?;
        self.limiter
            .record_failure(RateScope::EmailSend, limiter_key);
        Ok(expires_at)
    }

    /// Tells the owner about a change to their two-step verification. Sent
    /// from a task of its own: the request does not wait for the mail host.
    fn notify(&self, record: &SecurityRecord, notice: Notice<'static>, user_id: i64) {
        self.notifier
            .notify(user_id, record.email.as_deref(), notice);
    }

    async fn language_of(&self, user_id: i64) -> Language {
        self.settings
            .find(user_id)
            .await
            .ok()
            .flatten()
            .unwrap_or_default()
            .locale
    }
}
