use std::sync::Arc;

use crate::domain::error::{DomainResult, ErrorCode};
use crate::domain::user::User;
use crate::domain::withholding::{Withholding, WithholdingInput};

use super::access::AccessService;
use super::ports::WithholdingRepository;

pub struct WithholdingService {
    access: Arc<AccessService>,
    withholdings: Arc<dyn WithholdingRepository>,
}

impl WithholdingService {
    pub fn new(access: Arc<AccessService>, withholdings: Arc<dyn WithholdingRepository>) -> Self {
        Self {
            access,
            withholdings,
        }
    }

    pub async fn list(&self, actor: &User, account_id: i64) -> DomainResult<Vec<Withholding>> {
        self.access.require_read(actor, account_id).await?;
        self.withholdings.list(account_id).await
    }

    pub async fn create(
        &self,
        actor: &User,
        account_id: i64,
        input: &WithholdingInput,
    ) -> DomainResult<Withholding> {
        self.access.require_owner(actor, account_id).await?;
        let draft = input.prepare()?;
        if self
            .withholdings
            .name_exists(account_id, &draft.name, None)
            .await?
        {
            return Err(draft.duplicated_failure());
        }
        self.withholdings.create(account_id, &draft).await
    }

    pub async fn update(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
        input: &WithholdingInput,
    ) -> DomainResult<Withholding> {
        self.access.require_owner(actor, account_id).await?;
        if !self.withholdings.exists(account_id, id).await? {
            return Err(ErrorCode::WithholdingNotFound.into());
        }
        let draft = input.prepare()?;
        if self
            .withholdings
            .name_exists(account_id, &draft.name, Some(id))
            .await?
        {
            return Err(draft.duplicated_failure());
        }
        self.withholdings
            .update(account_id, id, &draft)
            .await?
            .ok_or(ErrorCode::WithholdingNotFound.into())
    }

    pub async fn delete(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<()> {
        self.access.require_owner(actor, account_id).await?;
        if self.withholdings.delete(account_id, id).await? {
            Ok(())
        } else {
            Err(ErrorCode::WithholdingNotFound.into())
        }
    }
}
