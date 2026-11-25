use std::path::Path;
use std::rc::Rc;

use super::AppError;
use super::ports::{AppResult, BankPort};
use super::services::ensure_writable;
use crate::domain::bank::{
    BankAccount, BankMovement, CANDIDATES_LIMIT, CandidateQuery, ERROR_AMOUNT_MISMATCH,
    ERROR_CURRENCY_MISMATCH, ImportPreview, InvoiceLinks, LinkRequest, MovementDirection,
    MovementFilter, MovementStatus, StatementImport, mismatch_amounts, rank_candidates,
};
use crate::domain::{AccountAccess, Invoice};

/// How linking a movement ended.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkOutcome {
    Linked(InvoiceLinks),
    /// The amount is outside the tolerance: nothing was linked and the user
    /// has to confirm. The amounts are in cents, when they can be compared.
    NeedsConfirmation {
        expected_cents: Option<i64>,
        actual_cents: Option<i64>,
        message: String,
    },
}

/// Bank accounts, statement imports, movements and the reconciliation of
/// invoices. Reads work for readers too; every write needs the owner.
pub struct BankService {
    port: Rc<dyn BankPort>,
}

impl BankService {
    pub fn new(port: Rc<dyn BankPort>) -> Self {
        Self { port }
    }

    pub fn accounts(&self, account: &AccountAccess) -> AppResult<Vec<BankAccount>> {
        self.port.list_bank_accounts(account.id())
    }

    pub fn save_account(&self, account: &AccountAccess, bank: &mut BankAccount) -> AppResult<()> {
        ensure_writable(account)?;
        *bank = if bank.id.is_some() {
            self.port.update_bank_account(account.id(), bank)?
        } else {
            self.port.create_bank_account(account.id(), bank)?
        };
        Ok(())
    }

    pub fn delete_account(&self, account: &AccountAccess, bank_account_id: i64) -> AppResult<()> {
        ensure_writable(account)?;
        self.port.delete_bank_account(account.id(), bank_account_id)
    }

    pub fn statements(
        &self,
        account: &AccountAccess,
        bank_account_id: i64,
    ) -> AppResult<Vec<StatementImport>> {
        self.port.list_statements(account.id(), bank_account_id)
    }

    pub fn delete_statement(&self, account: &AccountAccess, statement_id: i64) -> AppResult<()> {
        ensure_writable(account)?;
        self.port.delete_statement(account.id(), statement_id)
    }

    /// Dry run: what importing the file would do. Nothing is stored.
    pub fn preview(
        &self,
        account: &AccountAccess,
        bank_account_id: i64,
        file: &Path,
    ) -> AppResult<ImportPreview> {
        ensure_writable(account)?;
        self.port
            .preview_statement(account.id(), bank_account_id, file)
    }

    pub fn import(
        &self,
        account: &AccountAccess,
        bank_account_id: i64,
        file: &Path,
    ) -> AppResult<StatementImport> {
        ensure_writable(account)?;
        self.port
            .import_statement(account.id(), bank_account_id, file)
    }

    pub fn movements(
        &self,
        account: &AccountAccess,
        filter: &MovementFilter,
    ) -> AppResult<Vec<BankMovement>> {
        self.port.list_movements(account.id(), filter)
    }

    /// Ignores a movement, or restores an ignored one.
    pub fn set_ignored(
        &self,
        account: &AccountAccess,
        movement_id: i64,
        ignored: bool,
    ) -> AppResult<BankMovement> {
        ensure_writable(account)?;
        let status = if ignored {
            MovementStatus::Ignored
        } else {
            MovementStatus::Unmatched
        };
        self.port
            .set_movement_status(account.id(), movement_id, status)
    }

    pub fn links(&self, account: &AccountAccess, invoice_id: i64) -> AppResult<InvoiceLinks> {
        self.port.invoice_links(account.id(), invoice_id)
    }

    /// The movements the picker offers for an invoice: unmatched ones of the
    /// invoice's direction that match the search, the closest to what is
    /// left to pay first.
    pub fn candidates(
        &self,
        account: &AccountAccess,
        invoice: &Invoice,
        links: &InvoiceLinks,
        query: &CandidateQuery,
    ) -> AppResult<Vec<BankMovement>> {
        let direction = MovementDirection::for_invoice(invoice.direction);
        let filter = MovementFilter {
            status: Some(MovementStatus::Unmatched),
            direction: Some(direction),
            query: query.query.clone(),
            amount: query.amount.clone(),
            date_from: query.date_from.clone(),
            date_to: query.date_to.clone(),
            limit: Some(CANDIDATES_LIMIT),
            ..MovementFilter::default()
        };
        let found = self.port.list_movements(account.id(), &filter)?;
        let usable = found
            .into_iter()
            .filter(|m| m.status == MovementStatus::Unmatched && m.direction() == direction)
            .collect();
        Ok(rank_candidates(usable, links.remaining_cents))
    }

    /// Links the movement without confirming an amount mismatch: when the
    /// server reports one, the outcome asks the user instead of failing.
    pub fn link(
        &self,
        account: &AccountAccess,
        invoice_id: i64,
        movement: &BankMovement,
        links: &InvoiceLinks,
        mark_paid: bool,
    ) -> AppResult<LinkOutcome> {
        ensure_writable(account)?;
        let request = LinkRequest {
            movement_id: movement.id,
            confirm_amount_mismatch: false,
            mark_paid,
        };
        match self.port.link_movement(account.id(), invoice_id, &request) {
            Ok(updated) => Ok(LinkOutcome::Linked(updated)),
            Err(AppError::Server { code, message, .. })
                if code == ERROR_AMOUNT_MISMATCH || code == ERROR_CURRENCY_MISMATCH =>
            {
                let amounts = mismatch_amounts(links, movement);
                Ok(LinkOutcome::NeedsConfirmation {
                    expected_cents: amounts.map(|(expected, _)| expected),
                    actual_cents: amounts.map(|(_, actual)| actual),
                    message,
                })
            }
            Err(error) => Err(error),
        }
    }

    /// Links the movement after the user confirmed the amount mismatch.
    pub fn link_confirmed(
        &self,
        account: &AccountAccess,
        invoice_id: i64,
        movement_id: i64,
        mark_paid: bool,
    ) -> AppResult<InvoiceLinks> {
        ensure_writable(account)?;
        let request = LinkRequest {
            movement_id,
            confirm_amount_mismatch: true,
            mark_paid,
        };
        self.port.link_movement(account.id(), invoice_id, &request)
    }

    pub fn unlink(
        &self,
        account: &AccountAccess,
        invoice_id: i64,
        movement_id: i64,
    ) -> AppResult<()> {
        ensure_writable(account)?;
        self.port
            .unlink_movement(account.id(), invoice_id, movement_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::fakes::{Call, FakeApi, account, bank_movement};
    use crate::domain::{InvoiceDirection, Permission};

    fn owner() -> AccountAccess {
        account(1, "ana", Permission::Owner)
    }

    fn reader() -> AccountAccess {
        account(1, "ana", Permission::Read)
    }

    fn mismatch() -> AppError {
        AppError::Server {
            status: 422,
            code: ERROR_AMOUNT_MISMATCH.into(),
            message: "No coincide".into(),
        }
    }

    fn links(due: Option<i64>, applied: i64) -> InvoiceLinks {
        InvoiceLinks {
            currency_code: "VES".into(),
            applied_cents: applied,
            amount_due_cents: due,
            remaining_cents: due.map(|d| d - applied),
            ..InvoiceLinks::default()
        }
    }

    #[test]
    fn candidates_ask_for_unmatched_movements_of_the_invoice_direction() {
        let api = Rc::new(FakeApi::default());
        let service = BankService::new(api.clone());
        let invoice = Invoice {
            direction: InvoiceDirection::Received,
            ..Invoice::new()
        };
        let query = CandidateQuery {
            query: "0123".into(),
            amount: "100".into(),
            ..CandidateQuery::default()
        };
        service
            .candidates(&owner(), &invoice, &links(Some(10_000), 0), &query)
            .unwrap();
        let Call::ListMovements(1, filter) = &api.calls()[0] else {
            panic!("expected a movements list");
        };
        assert_eq!(filter.status, Some(MovementStatus::Unmatched));
        assert_eq!(filter.direction, Some(MovementDirection::Debit));
        assert_eq!(filter.query, "0123");
        assert_eq!(filter.amount, "100");
        assert_eq!(filter.limit, Some(CANDIDATES_LIMIT));
    }

    #[test]
    fn candidates_are_sorted_and_the_wrong_ones_dropped() {
        let api = Rc::new(FakeApi::default());
        *api.movements.borrow_mut() = vec![
            bank_movement(1, "2026-11-01", 50_000, MovementStatus::Unmatched),
            bank_movement(2, "2026-11-02", 9_900, MovementStatus::Unmatched),
            bank_movement(3, "2026-11-03", 10_000, MovementStatus::Matched),
            bank_movement(4, "2026-11-04", -10_000, MovementStatus::Unmatched),
            bank_movement(5, "2026-11-05", 10_000, MovementStatus::Unmatched),
        ];
        let invoice = Invoice::new();
        let found = BankService::new(api)
            .candidates(
                &owner(),
                &invoice,
                &links(Some(10_000), 0),
                &CandidateQuery::default(),
            )
            .unwrap();
        let ids: Vec<i64> = found.iter().map(|m| m.id).collect();
        assert_eq!(ids, vec![5, 2, 1]);
    }

    #[test]
    fn an_amount_mismatch_asks_for_confirmation_with_expected_and_actual() {
        let api = Rc::new(FakeApi::default());
        api.fail_next(mismatch());
        let service = BankService::new(api.clone());
        let movement = bank_movement(9, "2026-11-30", 7_000, MovementStatus::Unmatched);
        let outcome = service
            .link(&owner(), 5, &movement, &links(Some(10_000), 1_000), true)
            .unwrap();
        assert_eq!(
            outcome,
            LinkOutcome::NeedsConfirmation {
                expected_cents: Some(10_000),
                actual_cents: Some(8_000),
                message: "No coincide".into(),
            }
        );
        assert_eq!(
            api.calls(),
            vec![Call::LinkMovement(
                1,
                5,
                LinkRequest {
                    movement_id: 9,
                    confirm_amount_mismatch: false,
                    mark_paid: true,
                }
            )]
        );
    }

    #[test]
    fn confirming_resends_the_link_with_the_confirm_flag() {
        let api = Rc::new(FakeApi::default());
        BankService::new(api.clone())
            .link_confirmed(&owner(), 5, 9, false)
            .unwrap();
        assert_eq!(
            api.calls(),
            vec![Call::LinkMovement(
                1,
                5,
                LinkRequest {
                    movement_id: 9,
                    confirm_amount_mismatch: true,
                    mark_paid: false,
                }
            )]
        );
    }

    #[test]
    fn other_link_errors_are_returned_and_success_is_linked() {
        let api = Rc::new(FakeApi::default());
        let service = BankService::new(api.clone());
        let movement = bank_movement(9, "2026-11-30", 7_000, MovementStatus::Unmatched);
        api.fail_next(AppError::Server {
            status: 409,
            code: "reconciliation.movement_already_linked".into(),
            message: "Ya vinculado".into(),
        });
        let error = service
            .link(&owner(), 5, &movement, &links(None, 0), false)
            .unwrap_err();
        assert!(error.has_code("reconciliation.movement_already_linked"));
        let outcome = service
            .link(&owner(), 5, &movement, &links(None, 0), false)
            .unwrap();
        assert!(matches!(outcome, LinkOutcome::Linked(_)));
    }

    #[test]
    fn readers_can_read_but_never_write() {
        let api = Rc::new(FakeApi::default());
        let service = BankService::new(api.clone());
        let movement = bank_movement(9, "2026-11-30", 7_000, MovementStatus::Unmatched);
        service.accounts(&reader()).unwrap();
        service.links(&reader(), 5).unwrap();
        service
            .movements(&reader(), &MovementFilter::default())
            .unwrap();
        service.statements(&reader(), 3).unwrap();
        let before = api.calls().len();
        assert_eq!(
            service.save_account(&reader(), &mut BankAccount::default()),
            Err(AppError::ReadOnly)
        );
        assert_eq!(
            service.delete_account(&reader(), 3),
            Err(AppError::ReadOnly)
        );
        assert_eq!(
            service.delete_statement(&reader(), 4),
            Err(AppError::ReadOnly)
        );
        assert_eq!(
            service.preview(&reader(), 3, Path::new("a.txt")),
            Err(AppError::ReadOnly)
        );
        assert!(service.import(&reader(), 3, Path::new("a.txt")).is_err());
        assert!(service.set_ignored(&reader(), 9, true).is_err());
        assert!(
            service
                .link(&reader(), 5, &movement, &links(None, 0), false)
                .is_err()
        );
        assert!(service.link_confirmed(&reader(), 5, 9, false).is_err());
        assert_eq!(service.unlink(&reader(), 5, 9), Err(AppError::ReadOnly));
        assert_eq!(api.calls().len(), before, "no write reached the server");
    }

    #[test]
    fn ignoring_and_restoring_set_the_matching_status() {
        let api = Rc::new(FakeApi::default());
        let service = BankService::new(api.clone());
        service.set_ignored(&owner(), 9, true).unwrap();
        service.set_ignored(&owner(), 9, false).unwrap();
        assert_eq!(
            api.calls(),
            vec![
                Call::SetMovementStatus(1, 9, MovementStatus::Ignored),
                Call::SetMovementStatus(1, 9, MovementStatus::Unmatched),
            ]
        );
    }

    #[test]
    fn saving_an_account_creates_or_updates_by_id() {
        let api = Rc::new(FakeApi::default());
        let service = BankService::new(api.clone());
        let mut bank = BankAccount {
            alias: "Main".into(),
            ..BankAccount::default()
        };
        service.save_account(&owner(), &mut bank).unwrap();
        assert_eq!(bank.id, Some(FakeApi::CREATED_ID));
        service.save_account(&owner(), &mut bank).unwrap();
        let calls = api.calls();
        assert!(matches!(calls[0], Call::CreateBankAccount(1, _)));
        assert!(matches!(calls[1], Call::UpdateBankAccount(1, _)));
    }

    #[test]
    fn previews_and_imports_send_the_file_of_the_bank_account() {
        let api = Rc::new(FakeApi::default());
        let service = BankService::new(api.clone());
        service.preview(&owner(), 3, Path::new("a.txt")).unwrap();
        service.import(&owner(), 3, Path::new("a.txt")).unwrap();
        assert_eq!(
            api.calls(),
            vec![
                Call::PreviewStatement(1, 3, "a.txt".into()),
                Call::ImportStatement(1, 3, "a.txt".into()),
            ]
        );
    }
}
