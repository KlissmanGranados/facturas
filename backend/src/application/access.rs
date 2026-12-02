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
        if actor.is_admin() {
            // A pure admin only manages the system; it has no business access.
            return Err(ErrorCode::AccessBusinessForbidden.into());
        }
        if actor.id == account_id {
            return Ok(Permission::Owner);
        }
        match self.grants.level_of(account_id, actor.id).await? {
            Some(level) => Ok(level.permission()),
            None => Err(ErrorCode::AccessDenied.into()),
        }
    }

    pub async fn require_read(&self, actor: &User, account_id: i64) -> DomainResult<Permission> {
        self.permission(actor, account_id).await
    }

    /// Owner or full grantee; a read-only grantee is refused.
    pub async fn require_write(&self, actor: &User, account_id: i64) -> DomainResult<()> {
        match self.permission(actor, account_id).await? {
            Permission::Owner | Permission::Full => Ok(()),
            Permission::Read => Err(ErrorCode::AccessReadOnly.into()),
        }
    }
}
