use std::sync::Arc;

use crate::domain::error::{DomainResult, ErrorCode};
use crate::domain::user::{Role, User, UserInput};

use super::ports::{NewUserRecord, PasswordHasher, UserRepository};

const REDACTED: &str = "<redacted>";

#[derive(Clone, PartialEq)]
pub struct AdminBootstrap {
    pub username: String,
    pub password: String,
    pub display_name: Option<String>,
}

impl std::fmt::Debug for AdminBootstrap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdminBootstrap")
            .field("username", &self.username)
            .field("password", &REDACTED)
            .field("display_name", &self.display_name)
            .finish()
    }
}

pub struct UserService {
    users: Arc<dyn UserRepository>,
    hasher: Arc<dyn PasswordHasher>,
}

impl UserService {
    pub fn new(users: Arc<dyn UserRepository>, hasher: Arc<dyn PasswordHasher>) -> Self {
        Self { users, hasher }
    }

    pub async fn list(&self, actor: &User) -> DomainResult<Vec<User>> {
        require_admin(actor)?;
        self.users.list().await
    }

    pub async fn create(&self, actor: &User, input: &UserInput) -> DomainResult<User> {
        require_admin(actor)?;
        self.store(input).await
    }

    pub async fn bootstrap_admin(&self, bootstrap: &AdminBootstrap) -> DomainResult<Option<User>> {
        if self.users.admin_exists().await? {
            return Ok(None);
        }
        let display_name = bootstrap
            .display_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| bootstrap.username.trim().to_lowercase());
        let input = UserInput {
            username: bootstrap.username.clone(),
            display_name,
            password: bootstrap.password.clone(),
            role: Role::Admin.as_str().to_string(),
        };
        self.store(&input).await.map(Some)
    }

    async fn store(&self, input: &UserInput) -> DomainResult<User> {
        let new_user = input.prepare()?;
        if self
            .users
            .find_by_username(&new_user.username)
            .await?
            .is_some()
        {
            return Err(ErrorCode::UserUsernameTaken.into());
        }
        let password_hash = self.hasher.hash(&new_user.password)?;
        self.users
            .create(NewUserRecord {
                username: new_user.username,
                display_name: new_user.display_name,
                password_hash,
                role: new_user.role,
            })
            .await
    }
}

fn require_admin(actor: &User) -> DomainResult<()> {
    if actor.is_admin() {
        Ok(())
    } else {
        Err(ErrorCode::AccessAdminRequired.into())
    }
}
