use std::sync::Arc;

use crate::domain::error::{DomainResult, ErrorCode};
use crate::domain::tax::{Tax, TaxInput};
use crate::domain::user::User;

use super::access::AccessService;
use super::ports::TaxRepository;

pub struct TaxService {
    access: Arc<AccessService>,
    taxes: Arc<dyn TaxRepository>,
}

impl TaxService {
    pub fn new(access: Arc<AccessService>, taxes: Arc<dyn TaxRepository>) -> Self {
        Self { access, taxes }
    }

    pub async fn list(&self, actor: &User, account_id: i64) -> DomainResult<Vec<Tax>> {
        self.access.require_read(actor, account_id).await?;
        self.taxes.list(account_id).await
    }

    pub async fn create(
        &self,
        actor: &User,
        account_id: i64,
        input: &TaxInput,
    ) -> DomainResult<Tax> {
        self.access.require_write(actor, account_id).await?;
        let draft = input.prepare()?;
        if self
            .taxes
            .name_exists(account_id, &draft.name, None)
            .await?
        {
            return Err(draft.duplicated_failure());
        }
        self.taxes.create(account_id, &draft).await
    }

    pub async fn update(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
        input: &TaxInput,
    ) -> DomainResult<Tax> {
        self.access.require_write(actor, account_id).await?;
        if !self.taxes.exists(account_id, id).await? {
            return Err(ErrorCode::TaxNotFound.into());
        }
        let draft = input.prepare()?;
        if self
            .taxes
            .name_exists(account_id, &draft.name, Some(id))
            .await?
        {
            return Err(draft.duplicated_failure());
        }
        self.taxes
            .update(account_id, id, &draft)
            .await?
            .ok_or(ErrorCode::TaxNotFound.into())
    }

    pub async fn delete(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<()> {
        self.access.require_write(actor, account_id).await?;
        if self.taxes.delete(account_id, id).await? {
            Ok(())
        } else {
            Err(ErrorCode::TaxNotFound.into())
        }
    }
}
