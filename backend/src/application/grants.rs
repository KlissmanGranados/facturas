use std::sync::Arc;

use crate::domain::access::{AccountAccess, Grant, GrantLevel, Permission};
use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::user::{User, normalize_username};

use super::access::AccessService;
use super::ports::{GrantRepository, UserRepository};

pub struct GrantService {
    users: Arc<dyn UserRepository>,
    grants: Arc<dyn GrantRepository>,
    access: Arc<AccessService>,
}

impl GrantService {
    pub fn new(
        users: Arc<dyn UserRepository>,
        grants: Arc<dyn GrantRepository>,
        access: Arc<AccessService>,
    ) -> Self {
        Self {
            users,
            grants,
            access,
        }
    }

    pub async fn accounts(&self, actor: &User) -> DomainResult<Vec<AccountAccess>> {
        if actor.is_admin() {
            return Ok(Vec::new());
        }
        let own = AccountAccess {
            owner: actor.summary(),
            permission: Permission::Owner,
        };
        let shared = self
            .grants
            .owners_shared_with(actor.id)
            .await?
            .into_iter()
            .map(|(owner, level)| AccountAccess {
                owner,
                permission: level.permission(),
            });
        Ok(std::iter::once(own).chain(shared).collect())
    }

    /// Who the account is shared with; owner or full grantee only.
    pub async fn readers(&self, actor: &User, account_id: i64) -> DomainResult<Vec<Grant>> {
        self.access.require_write(actor, account_id).await?;
        self.grants.readers_of(account_id).await
    }

    /// `level` is the raw request value; absent means read-only.
    pub async fn grant(
        &self,
        actor: &User,
        account_id: i64,
        username: &str,
        level: Option<&str>,
    ) -> DomainResult<Grant> {
        self.access.require_write(actor, account_id).await?;
        let level = match level {
            None => GrantLevel::Read,
            Some(value) => parse_level(value)?,
        };
        let reader = self
            .users
            .find_by_username(&normalize_username(username))
            .await?
            .ok_or(Failure::new(ErrorCode::UserNotFound))?;
        if reader.id == account_id {
            return Err(ErrorCode::GrantSelf.into());
        }
        if self.grants.level_of(account_id, reader.id).await?.is_some() {
            return Err(ErrorCode::GrantDuplicated.into());
        }
        self.grants
            .create(account_id, &reader.summary(), level)
            .await
    }

    pub async fn set_level(
        &self,
        actor: &User,
        account_id: i64,
        reader_id: i64,
        level: &str,
    ) -> DomainResult<Grant> {
        self.access.require_write(actor, account_id).await?;
        let level = parse_level(level)?;
        self.grants
            .set_level(account_id, reader_id, level)
            .await?
            .ok_or_else(|| ErrorCode::GrantNotFound.into())
    }

    pub async fn revoke(&self, actor: &User, account_id: i64, reader_id: i64) -> DomainResult<()> {
        if actor.is_admin() {
            return Err(ErrorCode::AccessBusinessForbidden.into());
        }
        // Any grantee may leave an account shared with them, even read-only.
        let leaving = reader_id == actor.id && actor.id != account_id;
        if !leaving {
            self.access.require_write(actor, account_id).await?;
        }
        if self.grants.delete(account_id, reader_id).await? {
            Ok(())
        } else {
            Err(ErrorCode::GrantNotFound.into())
        }
    }
}

fn parse_level(value: &str) -> DomainResult<GrantLevel> {
    GrantLevel::parse(value).ok_or_else(|| ErrorCode::GrantLevelInvalid.into())
}
