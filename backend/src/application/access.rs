use std::sync::Arc;

use crate::domain::access::Permission;
use crate::domain::error::{DomainResult, ErrorCode};
use crate::domain::user::User;

use super::ports::GrantRepository;

pub struct AccessService {
    grants: Arc<dyn GrantRepository>,
}

impl AccessService {
    pub fn new(grants: Arc<dyn GrantRepository>) -> Self {
        Self { grants }
    }

    pub async fn permission(&self, actor: &User, account_id: i64) -> DomainResult<Permission> {
        if actor.id == account_id {
            return Ok(Permission::Owner);
        }
        if self.grants.exists(account_id, actor.id).await? {
            Ok(Permission::Read)
        } else {
            Err(ErrorCode::AccessDenied.into())
        }
    }

    pub async fn require_read(&self, actor: &User, account_id: i64) -> DomainResult<Permission> {
        self.permission(actor, account_id).await
    }

    pub async fn require_owner(&self, actor: &User, account_id: i64) -> DomainResult<()> {
        match self.permission(actor, account_id).await? {
            Permission::Owner => Ok(()),
            Permission::Read => Err(ErrorCode::AccessReadOnly.into()),
        }
    }
}
