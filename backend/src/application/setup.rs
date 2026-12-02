use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::user::{Role, User, UserInput};

use super::auth::{constant_time_eq, rate_limited};
use super::ports::{PasswordHasher, RateLimiter, RateScope, UserRepository};
use super::users::prepare_record;

const TOKEN_BYTES: usize = 32;
const UNKNOWN_ADDRESS: &str = "unknown";

/// First-run setup: while no admin exists, whoever holds the token printed in
/// the backend log may create the first (pure) admin.
pub struct SetupService {
    users: Arc<dyn UserRepository>,
    hasher: Arc<dyn PasswordHasher>,
    limiter: Arc<dyn RateLimiter>,
    token: Mutex<Option<String>>,
}

impl SetupService {
    pub fn new(
        users: Arc<dyn UserRepository>,
        hasher: Arc<dyn PasswordHasher>,
        limiter: Arc<dyn RateLimiter>,
    ) -> Self {
        Self {
            users,
            hasher,
            limiter,
            token: Mutex::new(None),
        }
    }

    /// Computed live, so it turns false the moment the first admin exists.
    pub async fn needs_setup(&self) -> DomainResult<bool> {
        Ok(!self.users.admin_exists().await?)
    }

    /// Generates (or replaces) the in-memory setup token. Returns it only when
    /// setup is needed; otherwise no token is kept.
    pub async fn issue_token(&self) -> DomainResult<Option<String>> {
        if !self.needs_setup().await? {
            self.store_token(None);
            return Ok(None);
        }
        let mut bytes = [0u8; TOKEN_BYTES];
        getrandom::fill(&mut bytes).map_err(Failure::internal)?;
        let token = URL_SAFE_NO_PAD.encode(bytes);
        self.store_token(Some(token.clone()));
        Ok(Some(token))
    }

    /// Creates the first admin (role `admin`). `address` keys the rate limit.
    pub async fn create_admin(
        &self,
        address: Option<&str>,
        token: &str,
        input: &UserInput,
    ) -> DomainResult<User> {
        let key = address.unwrap_or(UNKNOWN_ADDRESS);
        self.limiter
            .check(RateScope::Setup, key)
            .map_err(rate_limited)?;
        if !self.needs_setup().await? {
            return Err(ErrorCode::SetupAlreadyDone.into());
        }
        if !self.token_matches(token) {
            self.limiter.record_failure(RateScope::Setup, key);
            return Err(ErrorCode::SetupTokenInvalid.into());
        }
        let input = UserInput {
            role: Role::Admin.as_str().to_string(),
            ..input.clone()
        };
        let record = prepare_record(self.users.as_ref(), self.hasher.as_ref(), &input).await?;
        let user = self
            .users
            .create_first_admin(record)
            .await?
            .ok_or(Failure::new(ErrorCode::SetupAlreadyDone))?;
        self.store_token(None);
        self.limiter.reset(RateScope::Setup, key);
        Ok(user)
    }

    fn token_matches(&self, presented: &str) -> bool {
        let stored = self.token.lock().unwrap_or_else(|p| p.into_inner());
        match stored.as_deref() {
            Some(expected) => constant_time_eq(presented, expected),
            None => false,
        }
    }

    fn store_token(&self, token: Option<String>) {
        *self.token.lock().unwrap_or_else(|p| p.into_inner()) = token;
    }
}
