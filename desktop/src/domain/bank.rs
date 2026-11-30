use std::cmp::Reverse;

use super::InvoiceDirection;
use crate::i18n::keys;

/// Error codes the banks views react to (the rest show the server message).
pub const ERROR_AMOUNT_MISMATCH: &str = "reconciliation.amount_mismatch";
pub const ERROR_CURRENCY_MISMATCH: &str = "reconciliation.currency_mismatch";

pub const DEFAULT_BANK_CURRENCY: &str = "VES";
pub const BANK_CODE_LENGTH: usize = 4;
pub const CURRENCY_CODE_LENGTHS: std::ops::RangeInclusive<usize> = 3..=4;
pub const MAX_ACCOUNT_MASK_CHARS: usize = 40;
/// Page size of the movements list (the server default is 100, max 500).
pub const MOVEMENTS_PAGE_SIZE: i64 = 100;
/// Candidates offered by the movement picker.
pub const CANDIDATES_LIMIT: i64 = 200;

/// Banks the server names; any other 4-digit code is accepted too.
pub const KNOWN_BANKS: [(&str, &str); 5] = [
    ("0134", "Banesco"),
    ("0102", "BDV"),
    ("0105", "Mercantil"),
    ("0108", "Provincial"),
    ("9901", "Binance"),
];

pub fn known_bank_name(code: &str) -> Option<&'static str> {
    KNOWN_BANKS
        .iter()
        .find(|(known, _)| *known == code.trim())
        .map(|(_, name)| *name)
}

/// Catalog key of the translated text of a statement / reconciliation error
/// code, when the desktop has one. Codes that carry parameters (line, check,
/// amounts) are not listed: the server message already holds them.
pub fn error_key(code: &str) -> Option<&'static str> {
    Some(match code {
        "statement.already_imported" => keys::BANKS_ERR_ALREADY_IMPORTED,
        "statement.unsupported_format" => keys::BANKS_ERR_UNSUPPORTED_FORMAT,
        "statement.unreadable" => keys::BANKS_ERR_UNREADABLE,
        "bank_account.in_use" => keys::BANKS_ERR_ACCOUNT_IN_USE,
        "reconciliation.movement_already_linked" => keys::BANKS_ERR_ALREADY_LINKED,
        "reconciliation.invoice_annulled" => keys::BANKS_ERR_INVOICE_ANNULLED,
        "reconciliation.invoice_has_links" => keys::BANKS_ERR_INVOICE_HAS_LINKS,
        "reconciliation.direction_mismatch" => keys::BANKS_ERR_DIRECTION,
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct BankAccount {
    pub id: Option<i64>,
    pub bank_code: String,
    pub bank_name: Option<String>,
    pub alias: String,
    pub account_mask: String,
    pub currency_code: String,
    /// Movements already imported; an account with any cannot be deleted.
    pub movement_count: i64,
}

/// A new account starts on the first known bank, in bolivars.
impl Default for BankAccount {
    fn default() -> Self {
        Self {
            id: None,
            bank_code: KNOWN_BANKS[0].0.into(),
            bank_name: None,
            alias: String::new(),
            account_mask: String::new(),
            currency_code: DEFAULT_BANK_CURRENCY.into(),
            movement_count: 0,
        }
    }
}

impl BankAccount {
    /// Whether the account may be deleted: only when it has no movements.
    pub fn can_delete(&self) -> bool {
        self.movement_count <= 0
    }

    /// The first problem of the form as a catalog key.
    pub fn validate(&self) -> Result<(), &'static str> {
        let code = self.bank_code.trim();
        if code.chars().count() != BANK_CODE_LENGTH || !code.chars().all(|c| c.is_ascii_digit()) {
            return Err(keys::BANKS_VALIDATION_CODE);
        }
        if self.alias.trim().is_empty() {
            return Err(keys::BANKS_VALIDATION_ALIAS);
        }
        let currency = self.currency_code.trim();
        if !CURRENCY_CODE_LENGTHS.contains(&currency.chars().count())
            || !currency.chars().all(|c| c.is_ascii_alphabetic())
        {
            return Err(keys::BANKS_VALIDATION_CURRENCY);
        }
        if self.account_mask.trim().chars().count() > MAX_ACCOUNT_MASK_CHARS {
            return Err(keys::BANKS_VALIDATION_MASK);
        }
        Ok(())
    }

    /// Name shown for the bank: the server's, a known one or the code.
    pub fn bank_label(&self) -> String {
        self.bank_name
            .clone()
            .or_else(|| known_bank_name(&self.bank_code).map(str::to_string))
            .unwrap_or_else(|| self.bank_code.clone())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImportStatus {
    #[default]
    Completed,
    /// Also any status this client does not know.
    Failed,
}

impl ImportStatus {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_uppercase().as_str() {
            "COMPLETED" => Self::Completed,
            _ => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct StatementImport {
    pub id: i64,
    pub bank_account_id: i64,
    pub format: Option<String>,
    pub file_name: String,
    pub status: ImportStatus,
    pub period_from: Option<String>,
    pub period_to: Option<String>,
    pub rows_total: i64,
    pub rows_inserted: i64,
    pub rows_duplicated: i64,
    pub error_code: Option<String>,
    pub error_line: Option<i64>,
    pub uploaded_at: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PreviewRow {
    pub line_no: i64,
    pub booked_on: String,
    pub reference: String,
    pub description: String,
    pub amount_cents: i64,
    pub is_duplicate: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImportPreview {
    pub format: String,
    pub period_from: Option<String>,
    pub period_to: Option<String>,
    pub opening_balance_cents: Option<i64>,
    pub closing_balance_cents: Option<i64>,
    pub rows_total: i64,
    pub rows_new: i64,
    pub rows_duplicated: i64,
    pub total_credits_cents: i64,
    pub total_debits_cents: i64,
    pub rows: Vec<PreviewRow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovementStatus {
    Unmatched,
    Matched,
}

impl MovementStatus {
    pub const ALL: [MovementStatus; 2] = [Self::Unmatched, Self::Matched];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unmatched => "UNMATCHED",
            Self::Matched => "MATCHED",
        }
    }

    /// Unknown values read as unmatched so the movement is not hidden.
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_uppercase().as_str() {
            "MATCHED" => Self::Matched,
            _ => Self::Unmatched,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovementDirection {
    Credit,
    Debit,
}

impl MovementDirection {
    pub const ALL: [MovementDirection; 2] = [Self::Credit, Self::Debit];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Credit => "credit",
            Self::Debit => "debit",
        }
    }

    /// A credit pays an issued invoice (Cobrar), a debit a received one
    /// (Pagar).
    pub fn for_invoice(direction: InvoiceDirection) -> Self {
        match direction {
            InvoiceDirection::Issued => Self::Credit,
            InvoiceDirection::Received => Self::Debit,
        }
    }

    pub fn of(amount_cents: i64) -> Self {
        if amount_cents < 0 {
            Self::Debit
        } else {
            Self::Credit
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BankMovement {
    pub id: i64,
    pub bank_account_id: i64,
    /// A calendar date (`YYYY-MM-DD`) shown as is, never zone-converted.
    pub booked_on: String,
    pub reference: String,
    pub description: String,
    pub amount_cents: i64,
    pub status: MovementStatus,
    pub linked_invoice_id: Option<i64>,
}

impl BankMovement {
    pub fn direction(&self) -> MovementDirection {
        MovementDirection::of(self.amount_cents)
    }
}

/// Money in the currency of a bank account: `Bs 1.234,56`.
pub fn money(cents: i64, currency_code: &str) -> String {
    let symbol = super::PRESET_CURRENCIES
        .iter()
        .find(|(code, _)| code.eq_ignore_ascii_case(currency_code.trim()))
        .map_or(currency_code.trim(), |(_, symbol)| symbol);
    let text = super::format::money(cents_to_amount(cents.abs()), symbol);
    if cents < 0 { format!("-{text}") } else { text }
}

pub fn cents_to_amount(cents: i64) -> f64 {
    cents as f64 / 100.0
}

/// Filters of the movements list; empty text means "no filter".
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MovementFilter {
    pub status: Option<MovementStatus>,
    pub direction: Option<MovementDirection>,
    pub query: String,
    pub amount: String,
    pub date_from: String,
    pub date_to: String,
    pub bank_account_id: Option<i64>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BankLink {
    pub id: i64,
    pub invoice_id: i64,
    pub movement: BankMovement,
    pub linked_at: String,
}

/// The links of an invoice and what they add up to, in `currency_code`
/// (cents). Due and remaining are absent when the invoice cannot be
/// expressed in that currency.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InvoiceLinks {
    pub currency_code: String,
    pub links: Vec<BankLink>,
    pub applied_cents: i64,
    pub amount_due_cents: Option<i64>,
    pub remaining_cents: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LinkRequest {
    pub movement_id: i64,
    pub confirm_amount_mismatch: bool,
    pub mark_paid: bool,
}

/// What the movement picker asks for: the user's own search criteria; the
/// service adds the status and direction.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CandidateQuery {
    pub query: String,
    pub amount: String,
    pub date_from: String,
    pub date_to: String,
}

/// The amount the invoice expects and the total the links would reach when
/// `movement` is applied, both in cents, for the mismatch confirmation.
pub fn mismatch_amounts(links: &InvoiceLinks, movement: &BankMovement) -> Option<(i64, i64)> {
    let expected = links.amount_due_cents?;
    Some((expected, links.applied_cents + movement.amount_cents.abs()))
}

/// Orders the candidates by how close their amount is to what is left to pay
/// (all of them equally far when it is unknown), then newest first.
pub fn rank_candidates(
    mut movements: Vec<BankMovement>,
    remaining_cents: Option<i64>,
) -> Vec<BankMovement> {
    let target = remaining_cents.map(i64::abs);
    movements.sort_by_key(|m| {
        let distance = target.map_or(0, |t| (m.amount_cents.abs() - t).abs());
        (distance, Reverse(m.booked_on.clone()), Reverse(m.id))
    });
    movements
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binance_is_a_known_pseudo_bank() {
        assert_eq!(known_bank_name("9901"), Some("Binance"));
        assert_eq!(known_bank_name(" 0134 "), Some("Banesco"));
    }

    fn movement(id: i64, booked_on: &str, amount_cents: i64) -> BankMovement {
        BankMovement {
            id,
            bank_account_id: 1,
            booked_on: booked_on.into(),
            reference: format!("{id:06}"),
            description: String::new(),
            amount_cents,
            status: MovementStatus::Unmatched,
            linked_invoice_id: None,
        }
    }

    #[test]
    fn candidates_are_ordered_by_closeness_to_the_remaining_amount_then_newest_first() {
        let ranked = rank_candidates(
            vec![
                movement(1, "2026-11-01", 50_000),
                movement(2, "2026-11-02", 10_000),
                movement(3, "2026-11-03", 10_000),
                movement(4, "2026-10-01", 9_900),
            ],
            Some(10_000),
        );
        let ids: Vec<i64> = ranked.iter().map(|m| m.id).collect();
        assert_eq!(ids, vec![3, 2, 4, 1]);
    }

    #[test]
    fn debits_rank_by_absolute_amount_and_unknown_remaining_orders_by_date() {
        let ranked = rank_candidates(
            vec![
                movement(1, "2026-11-01", -10_000),
                movement(2, "2026-11-05", -500),
            ],
            Some(10_000),
        );
        assert_eq!(ranked[0].id, 1);
        let ranked = rank_candidates(
            vec![
                movement(1, "2026-11-01", 10_000),
                movement(2, "2026-11-05", 500),
            ],
            None,
        );
        assert_eq!(ranked[0].id, 2);
    }

    #[test]
    fn invoice_direction_picks_the_movement_direction() {
        assert_eq!(
            MovementDirection::for_invoice(InvoiceDirection::Issued),
            MovementDirection::Credit
        );
        assert_eq!(
            MovementDirection::for_invoice(InvoiceDirection::Received),
            MovementDirection::Debit
        );
        assert_eq!(MovementDirection::of(-1), MovementDirection::Debit);
        assert_eq!(MovementDirection::of(0), MovementDirection::Credit);
    }

    #[test]
    fn mismatch_compares_the_due_amount_with_everything_applied() {
        let links = InvoiceLinks {
            applied_cents: 4_000,
            amount_due_cents: Some(10_000),
            remaining_cents: Some(6_000),
            ..InvoiceLinks::default()
        };
        assert_eq!(
            mismatch_amounts(&links, &movement(1, "2026-11-01", -7_000)),
            Some((10_000, 11_000))
        );
        let unknown = InvoiceLinks::default();
        assert_eq!(
            mismatch_amounts(&unknown, &movement(1, "2026-11-01", 1)),
            None
        );
    }

    #[test]
    fn bank_account_form_is_validated() {
        let mut account = BankAccount::default();
        assert_eq!(account.validate(), Err(keys::BANKS_VALIDATION_ALIAS));
        account.alias = "Main".into();
        assert_eq!(account.validate(), Ok(()));
        account.bank_code = "13".into();
        assert_eq!(account.validate(), Err(keys::BANKS_VALIDATION_CODE));
        account.bank_code = "0134".into();
        account.currency_code = "V1".into();
        assert_eq!(account.validate(), Err(keys::BANKS_VALIDATION_CURRENCY));
        account.currency_code = "VE".into();
        assert_eq!(account.validate(), Err(keys::BANKS_VALIDATION_CURRENCY));
        account.currency_code = "USDTX".into();
        assert_eq!(account.validate(), Err(keys::BANKS_VALIDATION_CURRENCY));
        account.currency_code = "USDT".into();
        assert_eq!(account.validate(), Ok(()));
        account.currency_code = "USD".into();
        assert_eq!(account.validate(), Ok(()));
        account.currency_code = "VES".into();
        account.account_mask = "x".repeat(MAX_ACCOUNT_MASK_CHARS + 1);
        assert_eq!(account.validate(), Err(keys::BANKS_VALIDATION_MASK));
    }

    #[test]
    fn an_account_with_movements_cannot_be_deleted() {
        let mut account = BankAccount::default();
        assert!(account.can_delete());
        account.movement_count = 1;
        assert!(!account.can_delete());
    }

    #[test]
    fn money_uses_the_currency_symbol_or_the_code() {
        assert_eq!(money(123_456, "VES"), "Bs 1.234,56");
        assert_eq!(money(-5_000, "usd"), "-$50,00");
        assert_eq!(money(100, "XYZ"), "XYZ 1,00");
    }

    #[test]
    fn known_banks_and_statuses_parse() {
        assert_eq!(known_bank_name("0102"), Some("BDV"));
        assert_eq!(known_bank_name("9999"), None);
        assert_eq!(MovementStatus::parse("matched"), MovementStatus::Matched);
        assert_eq!(MovementStatus::parse("???"), MovementStatus::Unmatched);
        assert_eq!(
            MovementStatus::parse("UNMATCHED"),
            MovementStatus::Unmatched
        );
        assert_eq!(MovementStatus::parse("MATCHED"), MovementStatus::Matched);
        // Anything but the two known statuses reads as unmatched.
        assert_eq!(MovementStatus::parse("OBSOLETE"), MovementStatus::Unmatched);
        assert_eq!(MovementStatus::ALL.len(), 2);
        assert_eq!(ImportStatus::parse("FAILED"), ImportStatus::Failed);
        assert_eq!(ImportStatus::parse("COMPLETED"), ImportStatus::Completed);
        assert!(error_key("statement.already_imported").is_some());
        assert!(error_key("statement.parse_failed").is_none());
    }
}
