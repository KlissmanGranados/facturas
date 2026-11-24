use std::sync::{Arc, OnceLock};

use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::user::{User, normalize_username};

use super::ports::{IssuedToken, PasswordHasher, TokenService, UserRepository};

const TIMING_DECOY_PASSWORD: &str = "timing-decoy-password";

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub token: IssuedToken,
    pub user: User,
}

pub struct AuthService {
    users: Arc<dyn UserRepository>,
    hasher: Arc<dyn PasswordHasher>,
    tokens: Arc<dyn TokenService>,
    decoy_hash: OnceLock<Option<String>>,
}

impl AuthService {
    pub fn new(
        users: Arc<dyn UserRepository>,
        hasher: Arc<dyn PasswordHasher>,
        tokens: Arc<dyn TokenService>,
    ) -> Self {
        Self {
            users,
            hasher,
            tokens,
            decoy_hash: OnceLock::new(),
        }
    }

    pub async fn login(&self, username: &str, password: &str) -> DomainResult<Session> {
        let credentials = self
            .users
            .find_credentials(&normalize_username(username))
            .await?;
        let Some(credentials) = credentials else {
            self.spend_decoy_verification(password);
            return Err(ErrorCode::AuthInvalidCredentials.into());
        };
        if !self.hasher.verify(password, &credentials.password_hash) {
            return Err(ErrorCode::AuthInvalidCredentials.into());
        }
        let token = self.tokens.issue(credentials.user.id)?;
        Ok(Session {
            token,
            user: credentials.user,
        })
    }

    pub async fn authenticate(&self, token: &str) -> DomainResult<User> {
        let user_id = self.tokens.verify(token)?;
        self.users
            .find_by_id(user_id)
            .await?
            .ok_or(Failure::new(ErrorCode::AuthTokenInvalid))
    }

    fn spend_decoy_verification(&self, password: &str) {
        let decoy = self
            .decoy_hash
            .get_or_init(|| self.hasher.hash(TIMING_DECOY_PASSWORD).ok());
        if let Some(hash) = decoy {
            let _ = self.hasher.verify(password, hash);
        }
    }
}
