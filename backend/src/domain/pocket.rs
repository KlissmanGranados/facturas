use chrono::{DateTime, NaiveDate, Utc};

use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use super::exchange_rate::CURRENCY_CODE_LENGTHS;
use super::reconciliation::{format_cents, to_cents, tolerance_cents};
use super::statement::ReconciliationStatus;

pub const DEFAULT_POCKET_MOVEMENT_LIMIT: i64 = 100;
pub const MAX_POCKET_MOVEMENT_LIMIT: i64 = 500;
/// Largest amount of one movement; keeps `f64` input exact to the cent.
pub const MAX_AMOUNT_CENTS: i64 = 100_000_000_000_000;
const MAX_NAME_CHARS: usize = 80;
const MAX_DESCRIPTION_CHARS: usize = 500;
const DATE_FORMAT: &str = "%Y-%m-%d";

/// A saving: deposits and withdrawals in one currency.
#[derive(Debug, Clone, PartialEq)]
pub struct Pocket {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub currency_code: String,
    /// Any movement makes the pocket undeletable and locks its currency.
    pub movement_count: i64,
    /// Cents that arrived, without the fees.
    pub deposited_cents: i64,
    /// Absolute cents taken out.
    pub withdrawn_cents: i64,
    /// Fees paid by every movement; informative, already out of the balance.
    pub fees_cents: i64,
    pub created_at: DateTime<Utc>,
}

impl Pocket {
    pub fn balance_cents(&self) -> i64 {
        self.deposited_cents - self.withdrawn_cents
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PocketInput {
    pub name: String,
    pub description: String,
    pub currency_code: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PocketDraft {
    pub name: String,
    pub description: String,
    pub currency_code: String,
}

impl PocketInput {
    pub fn prepare(&self) -> DomainResult<PocketDraft> {
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
            return Err(
                Failure::new(ErrorCode::PocketNameInvalid).with(ErrorParam::Max, MAX_NAME_CHARS)
            );
        }
        let currency = self.currency_code.trim();
        if !CURRENCY_CODE_LENGTHS.contains(&currency.len())
            || !currency.chars().all(|c| c.is_ascii_alphabetic())
        {
            return Err(ErrorCode::PocketCurrencyInvalid.into());
        }
        Ok(PocketDraft {
            name: name.to_string(),
            description: description(&self.description)?,
            currency_code: currency.to_ascii_uppercase(),
        })
    }
}

fn description(raw: &str) -> DomainResult<String> {
    let text = raw.trim();
    if text.chars().count() > MAX_DESCRIPTION_CHARS {
        return Err(Failure::new(ErrorCode::PocketDescriptionTooLong)
            .with(ErrorParam::Max, MAX_DESCRIPTION_CHARS));
    }
    Ok(text.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PocketMovementKind {
    Deposit,
    Withdrawal,
}

impl PocketMovementKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deposit => "deposit",
            Self::Withdrawal => "withdrawal",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim() {
            "deposit" => Some(Self::Deposit),
            "withdrawal" => Some(Self::Withdrawal),
            _ => None,
        }
    }

    pub fn of(amount_cents: i64) -> Self {
        if amount_cents < 0 {
            Self::Withdrawal
        } else {
            Self::Deposit
        }
    }
}

/// The bank movement behind a pocket movement, as shown next to it.
#[derive(Debug, Clone, PartialEq)]
pub struct BackingBankMovement {
    pub id: i64,
    pub booked_on: NaiveDate,
    pub reference: String,
    pub description: String,
    pub amount_cents: i64,
    pub account_alias: String,
    pub account_currency: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PocketMovement {
    pub id: i64,
    pub pocket_id: i64,
    pub booked_on: NaiveDate,
    pub description: String,
    /// Signed cents that left the origin, fee included: deposit > 0,
    /// withdrawal < 0.
    pub amount_cents: i64,
    /// Part of the amount lost on the way.
    pub fee_cents: i64,
    /// What it adds to the balance; see [`balance_change_cents`].
    pub balance_change_cents: i64,
    pub bank_movement: Option<BackingBankMovement>,
    pub attachment_count: i64,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
}

impl PocketMovement {
    pub fn received_cents(&self) -> i64 {
        self.amount_cents.abs() - self.fee_cents
    }
}

/// What a movement adds to the balance: a deposit, only what arrived; a
/// withdrawal, everything that was sent. The stored rows compute the same in
/// the generated column `pocket_movements.balance_change_cents`.
pub fn balance_change_cents(amount_cents: i64, fee_cents: i64) -> i64 {
    match PocketMovementKind::of(amount_cents) {
        PocketMovementKind::Deposit => amount_cents - fee_cents,
        PocketMovementKind::Withdrawal => amount_cents,
    }
}

/// A receipt of a pocket movement.
#[derive(Debug, Clone, PartialEq)]
pub struct PocketAttachment {
    pub id: i64,
    pub movement_id: i64,
    pub file_name: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredPocketAttachment {
    pub attachment: PocketAttachment,
    pub stored_name: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PocketMovementInput {
    pub kind: String,
    pub booked_on: String,
    /// What left the origin, fee included. Positive; the kind gives the sign.
    pub amount: f64,
    /// Part of the amount lost on the way; 0 when there is none.
    pub fee: f64,
    pub description: String,
    pub bank_movement_id: Option<i64>,
    /// Accept a bank movement whose amount or currency differs, after the
    /// user has seen the difference.
    pub confirm_amount_mismatch: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PocketMovementDraft {
    pub booked_on: NaiveDate,
    pub amount_cents: i64,
    pub fee_cents: i64,
    pub description: String,
    pub bank_movement_id: Option<i64>,
    pub confirm_amount_mismatch: bool,
}

impl PocketMovementDraft {
    pub fn balance_change_cents(&self) -> i64 {
        balance_change_cents(self.amount_cents, self.fee_cents)
    }
}

impl PocketMovementInput {
    pub fn prepare(&self) -> DomainResult<PocketMovementDraft> {
        let kind = PocketMovementKind::from_code(&self.kind)
            .ok_or(Failure::new(ErrorCode::PocketMovementKindInvalid))?;
        let booked_on = NaiveDate::parse_from_str(self.booked_on.trim(), DATE_FORMAT)
            .map_err(|_| Failure::new(ErrorCode::PocketMovementDateInvalid))?;
        let cents = to_cents(self.amount);
        if !self.amount.is_finite() || !(1..=MAX_AMOUNT_CENTS).contains(&cents) {
            return Err(ErrorCode::PocketMovementAmountInvalid.into());
        }
        let fee_cents = to_cents(self.fee);
        if !self.fee.is_finite() || !(0..cents).contains(&fee_cents) {
            return Err(ErrorCode::PocketMovementFeeInvalid.into());
        }
        Ok(PocketMovementDraft {
            booked_on,
            amount_cents: match kind {
                PocketMovementKind::Deposit => cents,
                PocketMovementKind::Withdrawal => -cents,
            },
            fee_cents,
            description: description(&self.description)?,
            bank_movement_id: self.bank_movement_id,
            confirm_amount_mismatch: self.confirm_amount_mismatch,
        })
    }
}

/// A pocket never holds less than nothing. `available_cents` is the balance
/// without the movement being written, `change_cents` what it will add.
pub fn check_balance(available_cents: i64, change_cents: i64) -> DomainResult<()> {
    if available_cents + change_cents < 0 {
        return Err(Failure::new(ErrorCode::PocketInsufficientFunds)
            .with(ErrorParam::Amount, format_cents(available_cents.max(0))));
    }
    Ok(())
}

/// The bank movement as read, under lock, right before it is linked.
#[derive(Debug, Clone, PartialEq)]
pub struct BankCandidate {
    pub reconciliation_status: ReconciliationStatus,
    pub amount_cents: i64,
    pub account_currency: String,
}

/// A bank movement can back a pocket movement only while it is free: it is
/// used once, by an invoice or by a pocket.
pub fn check_free(candidate: &BankCandidate) -> DomainResult<()> {
    match candidate.reconciliation_status {
        ReconciliationStatus::Unmatched => Ok(()),
        ReconciliationStatus::Matched => Err(ErrorCode::ReconciliationMovementAlreadyLinked.into()),
    }
}

/// Compares absolute amounts: the bank direction depends on which account is
/// loaded (the one the money left or the one it reached), so either is fine.
/// For the same reason it may match what was sent or what arrived.
pub fn check_amount(
    candidate: &BankCandidate,
    pocket_currency: &str,
    amount_cents: i64,
    fee_cents: i64,
) -> DomainResult<()> {
    if !candidate
        .account_currency
        .eq_ignore_ascii_case(pocket_currency)
    {
        return Err(Failure::new(ErrorCode::PocketBankCurrencyMismatch)
            .with(ErrorParam::Currency, &candidate.account_currency));
    }
    let (sent, actual) = (amount_cents.abs(), candidate.amount_cents.abs());
    let received = sent - fee_cents;
    let matches = |figure: i64| (actual - figure).abs() <= tolerance_cents(figure);
    if !matches(sent) && !matches(received) {
        let expected = if (actual - received).abs() < (actual - sent).abs() {
            received
        } else {
            sent
        };
        return Err(Failure::new(ErrorCode::PocketBankAmountMismatch)
            .with(ErrorParam::Expected, format_cents(expected))
            .with(ErrorParam::Actual, format_cents(actual)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn movement(kind: &str, amount: f64) -> PocketMovementInput {
        PocketMovementInput {
            kind: kind.into(),
            booked_on: "2026-12-01".into(),
            amount,
            ..PocketMovementInput::default()
        }
    }

    fn candidate(amount_cents: i64) -> BankCandidate {
        BankCandidate {
            reconciliation_status: ReconciliationStatus::Unmatched,
            amount_cents,
            account_currency: "VES".into(),
        }
    }

    #[test]
    fn the_kind_gives_the_sign() {
        assert_eq!(
            movement("deposit", 10.5).prepare().unwrap().amount_cents,
            1_050
        );
        assert_eq!(
            movement("withdrawal", 10.5).prepare().unwrap().amount_cents,
            -1_050
        );
        assert_eq!(
            movement("other", 1.0).prepare().unwrap_err().code,
            ErrorCode::PocketMovementKindInvalid
        );
    }

    #[test]
    fn amounts_must_be_positive_and_bounded() {
        for amount in [0.0, -5.0, 0.001, f64::NAN, f64::INFINITY, 1e18] {
            assert_eq!(
                movement("deposit", amount).prepare().unwrap_err().code,
                ErrorCode::PocketMovementAmountInvalid,
                "{amount}"
            );
        }
    }

    #[test]
    fn the_fee_is_part_of_the_amount_and_never_all_of_it() {
        let with_fee = |kind: &str, fee: f64| PocketMovementInput {
            fee,
            ..movement(kind, 10.0)
        };
        let deposit = with_fee("deposit", 0.25).prepare().unwrap();
        assert_eq!((deposit.amount_cents, deposit.fee_cents), (1_000, 25));
        assert_eq!(deposit.balance_change_cents(), 975);
        let withdrawal = with_fee("withdrawal", 0.25).prepare().unwrap();
        assert_eq!(withdrawal.balance_change_cents(), -1_000);
        for fee in [-0.01, 10.0, 11.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                with_fee("deposit", fee).prepare().unwrap_err().code,
                ErrorCode::PocketMovementFeeInvalid,
                "{fee}"
            );
        }
    }

    #[test]
    fn a_mismatch_names_the_closest_of_sent_and_received() {
        assert!(check_amount(&candidate(90_000), "VES", 100_000, 10_000).is_ok());
        assert!(check_amount(&candidate(-100_000), "VES", 100_000, 10_000).is_ok());
        let expected = |actual: i64| {
            let failure = check_amount(&candidate(actual), "VES", 100_000, 10_000).unwrap_err();
            failure.param(ErrorParam::Expected).unwrap().to_string()
        };
        assert_eq!(expected(92_000), "900.00");
        assert_eq!(expected(98_000), "1000.00");
    }

    #[test]
    fn being_within_the_tolerance_of_either_figure_is_enough() {
        // Closer to what arrived, but only within the tolerance of what was sent.
        assert!(check_amount(&candidate(995_010), "VES", 1_000_000, 9_960).is_ok());
    }

    #[test]
    fn a_pocket_needs_a_name_and_a_currency() {
        let input = |name: &str, currency: &str| PocketInput {
            name: name.into(),
            description: String::new(),
            currency_code: currency.into(),
        };
        let draft = input(" Trip ", "usd").prepare().unwrap();
        assert_eq!(
            (draft.name.as_str(), draft.currency_code.as_str()),
            ("Trip", "USD")
        );
        assert_eq!(
            input(" ", "USD").prepare().unwrap_err().code,
            ErrorCode::PocketNameInvalid
        );
        assert_eq!(
            input("Trip", "").prepare().unwrap_err().code,
            ErrorCode::PocketCurrencyInvalid
        );
    }

    #[test]
    fn the_balance_may_reach_zero_but_not_less() {
        assert!(check_balance(1_000, -1_000).is_ok());
        let failure = check_balance(1_000, -1_001).unwrap_err();
        assert_eq!(failure.code, ErrorCode::PocketInsufficientFunds);
        assert_eq!(failure.param(ErrorParam::Amount), Some("10.00"));
    }

    #[test]
    fn the_bank_amount_is_compared_without_its_sign() {
        assert!(check_amount(&candidate(-100_000), "VES", 100_000, 0).is_ok());
        assert!(check_amount(&candidate(100_500), "ves", 100_000, 0).is_ok());
        assert_eq!(
            check_amount(&candidate(100_501), "VES", 100_000, 0)
                .unwrap_err()
                .code,
            ErrorCode::PocketBankAmountMismatch
        );
        assert_eq!(
            check_amount(&candidate(100_000), "USD", 100_000, 0)
                .unwrap_err()
                .code,
            ErrorCode::PocketBankCurrencyMismatch
        );
    }
}
