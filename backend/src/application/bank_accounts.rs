use std::sync::Arc;

use crate::domain::bank::{BankAccount, BankAccountInput};
use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::user::User;

use super::access::AccessService;
use super::ports::BankAccountRepository;

pub struct BankAccountService {
    access: Arc<AccessService>,
    accounts: Arc<dyn BankAccountRepository>,
}

impl BankAccountService {
    pub fn new(access: Arc<AccessService>, accounts: Arc<dyn BankAccountRepository>) -> Self {
        Self { access, accounts }
    }

    pub async fn list(&self, actor: &User, account_id: i64) -> DomainResult<Vec<BankAccount>> {
        self.access.require_read(actor, account_id).await?;
        self.accounts.list(account_id).await
    }

    pub async fn get(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<BankAccount> {
        self.access.require_read(actor, account_id).await?;
        self.accounts
            .find(account_id, id)
            .await?
            .ok_or(Failure::new(ErrorCode::BankAccountNotFound))
    }

    pub async fn create(
        &self,
        actor: &User,
        account_id: i64,
        input: &BankAccountInput,
    ) -> DomainResult<BankAccount> {
        self.access.require_owner(actor, account_id).await?;
        let draft = input.prepare()?;
        self.accounts.create(account_id, &draft).await
    }

    pub async fn update(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
        input: &BankAccountInput,
    ) -> DomainResult<BankAccount> {
        self.access.require_owner(actor, account_id).await?;
        let draft = input.prepare()?;
        self.accounts
            .update(account_id, id, &draft)
            .await?
            .ok_or(Failure::new(ErrorCode::BankAccountNotFound))
    }

    pub async fn delete(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<()> {
        self.access.require_owner(actor, account_id).await?;
        if self.accounts.delete(account_id, id).await? {
            Ok(())
        } else {
            Err(ErrorCode::BankAccountNotFound.into())
        }
    }
}
