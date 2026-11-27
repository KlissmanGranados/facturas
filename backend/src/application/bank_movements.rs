use std::sync::Arc;

use crate::domain::error::DomainResult;
use crate::domain::statement::{BankMovement, MovementFilterInput};
use crate::domain::user::User;

use super::access::AccessService;
use super::ports::StatementRepository;

pub struct BankMovementService {
    access: Arc<AccessService>,
    statements: Arc<dyn StatementRepository>,
}

impl BankMovementService {
    pub fn new(access: Arc<AccessService>, statements: Arc<dyn StatementRepository>) -> Self {
        Self { access, statements }
    }

    pub async fn list(
        &self,
        actor: &User,
        account_id: i64,
        input: &MovementFilterInput,
    ) -> DomainResult<Vec<BankMovement>> {
        self.access.require_read(actor, account_id).await?;
        let filter = input.prepare()?;
        self.statements.list_movements(account_id, &filter).await
    }
}
