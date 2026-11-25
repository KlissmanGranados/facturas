use std::sync::Arc;

use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::statement::{BankMovement, MovementFilterInput, ReconciliationStatus};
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

    /// Ignores a movement or puts an ignored one back. A reconciled movement
    /// is changed only by unlinking it from its invoice.
    pub async fn set_status(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
        status: &str,
    ) -> DomainResult<BankMovement> {
        self.access.require_owner(actor, account_id).await?;
        let status = ReconciliationStatus::from_code(status)
            .filter(|status| *status != ReconciliationStatus::Matched)
            .ok_or(Failure::new(ErrorCode::BankMovementStatusInvalid))?;
        let current = self
            .statements
            .find_movement(account_id, id)
            .await?
            .ok_or(Failure::new(ErrorCode::BankMovementNotFound))?;
        if current.reconciliation_status == ReconciliationStatus::Matched {
            return Err(ErrorCode::BankMovementMatched.into());
        }
        self.statements
            .set_movement_status(account_id, id, status)
            .await?
            .ok_or(Failure::new(ErrorCode::BankMovementMatched))
    }
}
