use std::sync::Arc;

use crate::domain::error::{DomainResult, ErrorCode};
use crate::domain::user::User;
use crate::domain::withholding::{Withholding, WithholdingDraft, WithholdingInput};

use super::access::AccessService;
use super::ports::{TaxRepository, WithholdingRepository};

pub struct WithholdingService {
    access: Arc<AccessService>,
    withholdings: Arc<dyn WithholdingRepository>,
    taxes: Arc<dyn TaxRepository>,
}

impl WithholdingService {
    pub fn new(
        access: Arc<AccessService>,
        withholdings: Arc<dyn WithholdingRepository>,
        taxes: Arc<dyn TaxRepository>,
    ) -> Self {
        Self {
            access,
            withholdings,
            taxes,
        }
    }

    /// The tax a `tax` base points to must be in the account's catalog.
    async fn require_base_tax(
        &self,
        account_id: i64,
        draft: &WithholdingDraft,
    ) -> DomainResult<()> {
        match draft.base_tax_id {
            Some(tax_id) if !self.taxes.exists(account_id, tax_id).await? => {
                Err(ErrorCode::TaxNotFound.into())
            }
            _ => Ok(()),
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
        self.require_base_tax(account_id, &draft).await?;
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
        self.require_base_tax(account_id, &draft).await?;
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
