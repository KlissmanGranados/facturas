use std::sync::Arc;

use crate::domain::access::{AccountAccess, Grant, Permission};
use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::user::{User, normalize_username};

use super::ports::{GrantRepository, UserRepository};

pub struct GrantService {
    users: Arc<dyn UserRepository>,
    grants: Arc<dyn GrantRepository>,
}

impl GrantService {
    pub fn new(users: Arc<dyn UserRepository>, grants: Arc<dyn GrantRepository>) -> Self {
        Self { users, grants }
    }

    pub async fn accounts(&self, actor: &User) -> DomainResult<Vec<AccountAccess>> {
        let own = AccountAccess {
            owner: actor.summary(),
            permission: Permission::Owner,
        };
        let shared = self
            .grants
            .owners_shared_with(actor.id)
            .await?
            .into_iter()
            .map(|owner| AccountAccess {
                owner,
                permission: Permission::Read,
            });
        Ok(std::iter::once(own).chain(shared).collect())
    }

    pub async fn readers(&self, actor: &User) -> DomainResult<Vec<Grant>> {
        self.grants.readers_of(actor.id).await
    }

    pub async fn grant(&self, actor: &User, username: &str) -> DomainResult<Grant> {
        let reader = self
            .users
            .find_by_username(&normalize_username(username))
            .await?
            .ok_or(Failure::new(ErrorCode::UserNotFound))?;
        if reader.id == actor.id {
            return Err(ErrorCode::GrantSelf.into());
        }
        if self.grants.exists(actor.id, reader.id).await? {
            return Err(ErrorCode::GrantDuplicated.into());
        }
        self.grants.create(actor.id, &reader.summary()).await
    }

    pub async fn revoke(&self, actor: &User, reader_id: i64) -> DomainResult<()> {
        if self.grants.delete(actor.id, reader_id).await? {
            Ok(())
        } else {
            Err(ErrorCode::GrantNotFound.into())
        }
    }
}
