use chrono::{DateTime, Utc};

use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use super::invoice::{Invoice, InvoiceDirection, InvoiceStatus};
use super::money::CENTS_PER_UNIT;
use super::statement::{BankMovement, MovementDirection, ReconciliationStatus};

/// Smallest difference, in cents, between the linked and the invoiced amount
/// that is still accepted without confirmation.
pub const TOLERANCE_MIN_CENTS: i64 = 100;
/// Share of the invoice amount due accepted without confirmation, in thousandths
/// (5 = 0.5 %).
pub const TOLERANCE_PER_MILLE: i64 = 5;
const PER_MILLE: i64 = 1000;

/// Accepted difference for an invoice of `amount_due_cents`: the larger of
/// `TOLERANCE_MIN_CENTS` and `TOLERANCE_PER_MILLE` of the amount due.
pub fn tolerance_cents(amount_due_cents: i64) -> i64 {
    (amount_due_cents.abs() * TOLERANCE_PER_MILLE / PER_MILLE).max(TOLERANCE_MIN_CENTS)
}

pub fn to_cents(amount: f64) -> i64 {
    (amount * CENTS_PER_UNIT).round() as i64
}

pub fn format_cents(cents: i64) -> String {
    format!("{:.2}", cents as f64 / CENTS_PER_UNIT)
}

/// The invoice amount due (total minus withholdings), in cents, in the two currencies a bank movement can be
/// compared with: the invoice currency and its rate currency.
#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceAmounts {
    pub currency_code: String,
    pub amount_due_cents: i64,
    pub rate_currency_code: String,
    pub amount_due_in_rate_currency_cents: i64,
}

impl InvoiceAmounts {
    pub fn of(invoice: &Invoice) -> Self {
        let totals = invoice.totals();
        Self {
            currency_code: invoice.currency_code.clone(),
            amount_due_cents: to_cents(totals.amount_due),
            rate_currency_code: invoice.rate_currency_code.clone(),
            amount_due_in_rate_currency_cents: to_cents(totals.amount_due_in_rate_currency),
        }
    }

    /// The amount due in `currency_code`, when the invoice carries it (as its own
    /// currency or through its exchange rate).
    pub fn amount_due_in(&self, currency_code: &str) -> Option<i64> {
        if self.currency_code.eq_ignore_ascii_case(currency_code) {
            Some(self.amount_due_cents)
        } else if self.rate_currency_code.eq_ignore_ascii_case(currency_code) {
            Some(self.amount_due_in_rate_currency_cents)
        } else {
            None
        }
    }
}

/// A movement applied to an invoice.
#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceBankLink {
    pub id: i64,
    pub invoice_id: i64,
    pub linked_by: Option<i64>,
    pub linked_at: DateTime<Utc>,
    /// Currency of the bank account the movement belongs to.
    pub account_currency: String,
    pub movement: BankMovement,
}

/// What the repository read, under lock, right before a link is made.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkContext {
    pub invoice_status: InvoiceStatus,
    pub invoice_direction: InvoiceDirection,
    pub movement: BankMovement,
    pub account_currency: String,
    /// Absolute cents of the movements already linked to the invoice.
    pub applied_cents: i64,
}

/// The rules a link must satisfy. Run under the row locks, so a concurrent
/// link or annulment cannot slip past them.
pub fn check_link(
    context: &LinkContext,
    amounts: &InvoiceAmounts,
    confirm_amount_mismatch: bool,
) -> DomainResult<()> {
    if context.invoice_status == InvoiceStatus::Voided {
        return Err(ErrorCode::ReconciliationInvoiceAnnulled.into());
    }
    let expected_direction = match context.invoice_direction {
        InvoiceDirection::Issued => MovementDirection::Credit,
        InvoiceDirection::Received => MovementDirection::Debit,
    };
    if MovementDirection::of(context.movement.amount_cents) != expected_direction {
        return Err(ErrorCode::ReconciliationDirectionMismatch.into());
    }
    match context.movement.reconciliation_status {
        ReconciliationStatus::Unmatched => {}
        ReconciliationStatus::Ignored => {
            return Err(ErrorCode::ReconciliationMovementNotAvailable.into());
        }
        ReconciliationStatus::Matched => {
            return Err(ErrorCode::ReconciliationMovementAlreadyLinked.into());
        }
    }
    if confirm_amount_mismatch {
        return Ok(());
    }
    let Some(expected) = amounts.amount_due_in(&context.account_currency) else {
        return Err(Failure::new(ErrorCode::ReconciliationCurrencyMismatch)
            .with(ErrorParam::Currency, &context.account_currency));
    };
    let actual = context.applied_cents + context.movement.amount_cents.abs();
    if (actual - expected).abs() > tolerance_cents(expected) {
        return Err(Failure::new(ErrorCode::ReconciliationAmountMismatch)
            .with(ErrorParam::Expected, format_cents(expected))
            .with(ErrorParam::Actual, format_cents(actual)));
    }
    Ok(())
}

/// The links of an invoice with what they add up to.
#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceLinks {
    pub links: Vec<InvoiceBankLink>,
    pub currency_code: String,
    pub applied_cents: i64,
    /// `None` when the invoice cannot be expressed in `currency_code`.
    pub amount_due_cents: Option<i64>,
    pub remaining_cents: Option<i64>,
}

impl InvoiceLinks {
    /// Totals are expressed in the currency of the first link's bank account,
    /// or in `default_currency` when there are none.
    pub fn summarize(
        links: Vec<InvoiceBankLink>,
        amounts: &InvoiceAmounts,
        default_currency: &str,
    ) -> Self {
        let currency_code = links
            .first()
            .map(|link| link.account_currency.clone())
            .unwrap_or_else(|| default_currency.to_string());
        let applied_cents = links
            .iter()
            .filter(|link| link.account_currency.eq_ignore_ascii_case(&currency_code))
            .map(|link| link.movement.amount_cents.abs())
            .sum();
        let amount_due_cents = amounts.amount_due_in(&currency_code);
        Self {
            links,
            applied_cents,
            amount_due_cents,
            remaining_cents: amount_due_cents.map(|due| due - applied_cents),
            currency_code,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn movement(amount_cents: i64, status: ReconciliationStatus) -> BankMovement {
        BankMovement {
            id: 1,
            bank_account_id: 1,
            import_id: 1,
            booked_on: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            reference: "1".into(),
            description: String::new(),
            amount_cents,
            balance_cents: None,
            bank_tx_code: None,
            line_no: 1,
            reconciliation_status: status,
            linked_invoice_id: None,
        }
    }

    fn amounts() -> InvoiceAmounts {
        InvoiceAmounts {
            currency_code: "VES".into(),
            amount_due_cents: 100_000,
            rate_currency_code: "USD".into(),
            amount_due_in_rate_currency_cents: 2_500,
        }
    }

    fn context(amount_cents: i64, applied_cents: i64) -> LinkContext {
        LinkContext {
            invoice_status: InvoiceStatus::Pending,
            invoice_direction: InvoiceDirection::Issued,
            movement: movement(amount_cents, ReconciliationStatus::Unmatched),
            account_currency: "VES".into(),
            applied_cents,
        }
    }

    #[test]
    fn tolerance_is_the_larger_of_one_unit_and_half_a_percent() {
        assert_eq!(tolerance_cents(10_000), 100);
        assert_eq!(tolerance_cents(100_000), 500);
        assert_eq!(tolerance_cents(0), 100);
    }

    #[test]
    fn the_tolerance_boundary_is_inclusive() {
        assert!(check_link(&context(100_500, 0), &amounts(), false).is_ok());
        assert!(check_link(&context(99_500, 0), &amounts(), false).is_ok());
        let failure = check_link(&context(100_501, 0), &amounts(), false).unwrap_err();
        assert_eq!(failure.code, ErrorCode::ReconciliationAmountMismatch);
        assert_eq!(failure.param(ErrorParam::Expected), Some("1000.00"));
        assert_eq!(failure.param(ErrorParam::Actual), Some("1005.01"));
        assert!(check_link(&context(100_501, 0), &amounts(), true).is_ok());
    }

    #[test]
    fn already_applied_cents_count_towards_the_amount_due() {
        assert!(check_link(&context(40_000, 60_000), &amounts(), false).is_ok());
        assert!(check_link(&context(40_000, 0), &amounts(), false).is_err());
    }

    #[test]
    fn the_invoice_can_be_compared_in_its_rate_currency() {
        let mut ctx = context(2_500, 0);
        ctx.account_currency = "usd".into();
        assert!(check_link(&ctx, &amounts(), false).is_ok());
        ctx.account_currency = "EUR".into();
        assert_eq!(
            check_link(&ctx, &amounts(), false).unwrap_err().code,
            ErrorCode::ReconciliationCurrencyMismatch
        );
    }

    #[test]
    fn state_and_direction_rules_come_before_the_amount() {
        let mut ctx = context(100_000, 0);
        ctx.invoice_status = InvoiceStatus::Voided;
        assert_eq!(
            check_link(&ctx, &amounts(), true).unwrap_err().code,
            ErrorCode::ReconciliationInvoiceAnnulled
        );
        let ctx = context(-100_000, 0);
        assert_eq!(
            check_link(&ctx, &amounts(), true).unwrap_err().code,
            ErrorCode::ReconciliationDirectionMismatch
        );
        let mut ctx = context(100_000, 0);
        ctx.invoice_direction = InvoiceDirection::Received;
        assert_eq!(
            check_link(&ctx, &amounts(), true).unwrap_err().code,
            ErrorCode::ReconciliationDirectionMismatch
        );
        let mut ctx = context(100_000, 0);
        ctx.movement.reconciliation_status = ReconciliationStatus::Ignored;
        assert_eq!(
            check_link(&ctx, &amounts(), true).unwrap_err().code,
            ErrorCode::ReconciliationMovementNotAvailable
        );
        ctx.movement.reconciliation_status = ReconciliationStatus::Matched;
        assert_eq!(
            check_link(&ctx, &amounts(), true).unwrap_err().code,
            ErrorCode::ReconciliationMovementAlreadyLinked
        );
    }
}
