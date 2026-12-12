use std::sync::Arc;

use chrono::Utc;

use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::user::{AdminChange, User, UserInput, validate_password};

use super::auth::rate_limited;
use super::blocking;
use super::notifications::{Notice, notify_account};
use super::ports::{
    Mailer, NewUserRecord, PasswordHasher, RateLimiter, RateScope, SessionRepository,
    SettingsRepository, UserRepository,
};

pub struct UserService {
    users: Arc<dyn UserRepository>,
    hasher: Arc<dyn PasswordHasher>,
    sessions: Arc<dyn SessionRepository>,
    settings: Arc<dyn SettingsRepository>,
    mailer: Arc<dyn Mailer>,
    limiter: Arc<dyn RateLimiter>,
}

impl UserService {
    pub fn new(
        users: Arc<dyn UserRepository>,
        hasher: Arc<dyn PasswordHasher>,
        sessions: Arc<dyn SessionRepository>,
        settings: Arc<dyn SettingsRepository>,
        mailer: Arc<dyn Mailer>,
        limiter: Arc<dyn RateLimiter>,
    ) -> Self {
        Self {
            users,
            hasher,
            sessions,
            settings,
            mailer,
            limiter,
        }
    }

    pub async fn list(&self, actor: &User) -> DomainResult<Vec<User>> {
        actor.require_admin()?;
        self.users.list().await
    }

    pub async fn create(&self, actor: &User, input: &UserInput) -> DomainResult<User> {
        actor.require_admin()?;
        self.store(input).await
    }

    /// Deactivating revokes every session of the user in the same transaction.
    pub async fn set_disabled(
        &self,
        actor: &User,
        target_id: i64,
        disabled: bool,
    ) -> DomainResult<User> {
        let notice = if disabled {
            Notice::AccountDeactivated
        } else {
            Notice::AccountReactivated
        };
        self.change(actor, target_id, AdminChange::SetDisabled(disabled), notice)
            .await
    }

    /// Sets a new password, ends every session and forces a change at the
    /// next sign-in. Two-step verification is left untouched.
    pub async fn reset_password(
        &self,
        actor: &User,
        target_id: i64,
        password: &str,
    ) -> DomainResult<User> {
        actor.require_admin()?;
        validate_password(password)?;
        let password_hash = blocking::hash_password(&self.hasher, password).await?;
        self.change(
            actor,
            target_id,
            AdminChange::ResetPassword { password_hash },
            Notice::PasswordResetByAdmin,
        )
        .await
    }

    pub async fn set_admin_granted(
        &self,
        actor: &User,
        target_id: i64,
        granted: bool,
    ) -> DomainResult<User> {
        let notice = if granted {
            Notice::AdminGranted
        } else {
            Notice::AdminRevoked
        };
        self.change(
            actor,
            target_id,
            AdminChange::SetAdminGranted(granted),
            notice,
        )
        .await
    }

    /// The user's own password change: needs the current password, clears
    /// `must_change_password` and ends every other session.
    pub async fn change_own_password(
        &self,
        actor: &User,
        keep_session: i64,
        current: &str,
        new: &str,
    ) -> DomainResult<User> {
        let key = actor.id.to_string();
        self.limiter
            .check(RateScope::PasswordChange, &key)
            .map_err(rate_limited)?;
        let credentials = self.users.find_credentials(&actor.username).await?;
        let current_ok = match credentials {
            Some(credentials) => {
                blocking::verify_password(&self.hasher, current, &credentials.password_hash).await?
            }
            None => false,
        };
        if !current_ok {
            self.limiter.record_failure(RateScope::PasswordChange, &key);
            return Err(ErrorCode::UserCurrentPasswordInvalid.into());
        }
        self.limiter.reset(RateScope::PasswordChange, &key);
        validate_password(new)?;
        let password_hash = blocking::hash_password(&self.hasher, new).await?;
        self.users
            .change_own_password(actor.id, &password_hash)
            .await?;
        self.sessions
            .revoke_all(actor.id, Some(keep_session), Utc::now())
            .await?;
        self.users
            .find_by_id(actor.id)
            .await?
            .ok_or(Failure::new(ErrorCode::AuthTokenInvalid))
    }

    async fn change(
        &self,
        actor: &User,
        target_id: i64,
        change: AdminChange,
        notice: Notice<'_>,
    ) -> DomainResult<User> {
        actor.require_admin()?;
        let user = self
            .users
            .apply_admin_change(actor.id, target_id, &change, Utc::now())
            .await?
            .ok_or(Failure::new(ErrorCode::UserNotFound))?;
        if user.email_verified {
            notify_account(
                self.mailer.as_ref(),
                self.settings.as_ref(),
                user.id,
                user.email.as_deref(),
                notice,
            )
            .await;
        }
        Ok(user)
    }

    async fn store(&self, input: &UserInput) -> DomainResult<User> {
        let record = prepare_record(self.users.as_ref(), &self.hasher, input).await?;
        self.users.create(record).await
    }
}

/// Validates `input`, checks the username is free and hashes the password.
pub(super) async fn prepare_record(
    users: &dyn UserRepository,
    hasher: &Arc<dyn PasswordHasher>,
    input: &UserInput,
) -> DomainResult<NewUserRecord> {
    let new_user = input.prepare()?;
    if users.find_by_username(&new_user.username).await?.is_some() {
        return Err(ErrorCode::UserUsernameTaken.into());
    }
    let password_hash = blocking::hash_password(hasher, &new_user.password).await?;
    Ok(NewUserRecord {
        username: new_user.username,
        display_name: new_user.display_name,
        password_hash,
        role: new_user.role,
    })
}
