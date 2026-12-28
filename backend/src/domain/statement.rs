//! Bank statements: what the parsers produce, what gets stored, and the
//! rules that make an import trustworthy (balance chain, declared totals,
//! idempotent fingerprints).

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use super::invoice::parse_date;

pub const DEFAULT_MOVEMENT_LIMIT: i64 = 100;
pub const MAX_MOVEMENT_LIMIT: i64 = 500;
const CENTS: i64 = 100;
const FRACTION_DIGITS: usize = 2;

/// The statement formats the importer understands. A new upload format adds
/// a variant here and a `StatementParser` implementation; a format only
/// bank-sync produces (its rows arrive already parsed) has no parser, so a
/// manual upload of it is refused as unsupported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatementFormat {
    BanescoTxt,
    BdvPdf,
    /// BDVenlínea's last-movements table, read by bank-sync. Sync only.
    BdvOnline,
    /// Binance account movements (USDT) read through its API. Sync only.
    BinanceApi,
    /// Mercantil Online movements read by bank-sync. Sync only.
    MercantilOnline,
}

impl StatementFormat {
    pub const ALL: [Self; 5] = [
        Self::BanescoTxt,
        Self::BdvPdf,
        Self::BdvOnline,
        Self::BinanceApi,
        Self::MercantilOnline,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::BanescoTxt => "BANESCO_TXT",
            Self::BdvPdf => "BDV_PDF",
            Self::BdvOnline => "BDV_ONLINE",
            Self::BinanceApi => "BINANCE_API",
            Self::MercantilOnline => "MERCANTIL_ONLINE",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|format| format.as_str().eq_ignore_ascii_case(code.trim()))
    }
}

/// Parses an amount written the Venezuelan way (`-1.234,56`, `+0,00`,
/// `1234,50`) or with a dot decimal (`0.00`). Exactly two decimals are
/// required, so `1.234` (a thousands group) is rejected as ambiguous.
pub fn parse_ves_amount(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let (negative, unsigned) = match raw.chars().next()? {
        '-' => (true, &raw[1..]),
        '+' => (false, &raw[1..]),
        _ => (false, raw),
    };
    let (integer, fraction) = match unsigned.rsplit_once(',') {
        Some(split) => split,
        None => unsigned
            .rsplit_once('.')
            .filter(|(integer, _)| !integer.contains('.'))?,
    };
    if fraction.len() != FRACTION_DIGITS || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut groups = integer.split('.');
    let first = groups.next()?;
    let rest: Vec<&str> = groups.collect();
    let grouped_ok = rest.iter().all(|group| group.len() == 3)
        && (rest.is_empty() || (1..=3).contains(&first.len()));
    let digits_ok = std::iter::once(first)
        .chain(rest.iter().copied())
        .all(|group| !group.is_empty() && group.bytes().all(|b| b.is_ascii_digit()));
    if !grouped_ok || !digits_ok {
        return None;
    }
    let whole: i64 = std::iter::once(first)
        .chain(rest.iter().copied())
        .collect::<String>()
        .parse()
        .ok()?;
    let cents = whole
        .checked_mul(CENTS)?
        .checked_add(fraction.parse().ok()?)?;
    Some(if negative { -cents } else { cents })
}

/// A search amount as a person types it: `92072.43`, `92.072,43`, `100`.
/// Returns the cents and whether the text carried an explicit sign.
pub fn parse_amount_filter(raw: &str) -> Option<(i64, bool)> {
    let raw = raw.trim();
    let (negative, signed, unsigned) = match raw.chars().next()? {
        '-' => (true, true, &raw[1..]),
        '+' => (false, true, &raw[1..]),
        _ => (false, false, raw),
    };
    let (integer, fraction) = match unsigned.rsplit_once(',') {
        Some((integer, fraction)) => (integer.replace('.', ""), fraction),
        None => match unsigned.rsplit_once('.') {
            Some((integer, fraction)) if !integer.contains('.') => (integer.to_string(), fraction),
            Some(_) => return None,
            None => (unsigned.to_string(), ""),
        },
    };
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    if integer.is_empty()
        || !digits(&integer)
        || fraction.len() > FRACTION_DIGITS
        || !digits(fraction)
    {
        return None;
    }
    let padded = format!("{fraction:0<width$}", width = FRACTION_DIGITS);
    let cents = integer
        .parse::<i64>()
        .ok()?
        .checked_mul(CENTS)?
        .checked_add(padded.parse().ok()?)?;
    Some((if negative { -cents } else { cents }, signed))
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedRow {
    /// 1-based line of the text the row was read from.
    pub line_no: usize,
    pub booked_on: NaiveDate,
    pub reference: String,
    pub description: String,
    /// Signed: credits positive, debits negative.
    pub amount_cents: i64,
    pub balance_cents: Option<i64>,
    pub bank_tx_code: Option<String>,
    pub raw_line: String,
}

/// Totals a statement declares about itself, checked against its rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeclaredTotals {
    pub credits_cents: i64,
    /// Negative or zero.
    pub debits_cents: i64,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedStatement {
    pub format: StatementFormat,
    pub period_from: Option<NaiveDate>,
    pub period_to: Option<NaiveDate>,
    pub opening_balance_cents: Option<i64>,
    pub closing_balance_cents: Option<i64>,
    pub declared: Option<DeclaredTotals>,
    pub rows: Vec<ParsedRow>,
}

/// Cents as bank statements print them in Venezuela: "." for thousands, "," for decimals.
pub fn format_ves_cents(cents: i64) -> String {
    let abs = cents.unsigned_abs();
    let units = (abs / CENTS as u64).to_string();
    let mut grouped = String::new();
    for (index, digit) in units.chars().enumerate() {
        if index > 0 && (units.len() - index).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    let sign = if cents < 0 { "-" } else { "" };
    format!("{sign}{grouped},{:02}", abs % CENTS as u64)
}

fn display_date(date: NaiveDate) -> String {
    date.format("%d/%m/%Y").to_string()
}

/// The chain broke at `row`: the bank's own balance moved by `missing_cents` more than the row explains,
/// so a movement (credit when positive, debit when negative) is absent from the file. It is placed after
/// the previous row's date, or after the statement period start (else the row's own date) for the first row.
fn validation_failure(row: &ParsedRow, missing_cents: i64, since: Option<NaiveDate>) -> Failure {
    Failure::new(ErrorCode::StatementValidationFailed)
        .with(ErrorParam::Line, row.line_no)
        .with(ErrorParam::Amount, format_ves_cents(missing_cents))
        .with(
            ErrorParam::From,
            display_date(since.unwrap_or(row.booked_on)),
        )
        .with(ErrorParam::To, display_date(row.booked_on))
}

fn totals_failure(check: &str) -> Failure {
    Failure::new(ErrorCode::StatementTotalsMismatch).with(ErrorParam::Check, check)
}

impl ParsedStatement {
    pub fn total_credits_cents(&self) -> i64 {
        self.rows
            .iter()
            .map(|row| row.amount_cents)
            .filter(|amount| *amount > 0)
            .sum()
    }

    pub fn total_debits_cents(&self) -> i64 {
        self.rows
            .iter()
            .map(|row| row.amount_cents)
            .filter(|amount| *amount < 0)
            .sum()
    }

    /// Checks the running-balance chain and the declared totals. A failure
    /// means the file was misread (or is not what it claims to be), so
    /// nothing from it may be stored.
    pub fn validate(&self) -> DomainResult<()> {
        let mut previous = self.opening_balance_cents;
        let mut since = self.period_from;
        for row in &self.rows {
            if let (Some(before), Some(after)) = (previous, row.balance_cents)
                && before.checked_add(row.amount_cents) != Some(after)
            {
                let missing = after
                    .saturating_sub(before)
                    .saturating_sub(row.amount_cents);
                return Err(validation_failure(row, missing, since));
            }
            previous = row.balance_cents;
            since = Some(row.booked_on);
        }
        if let Some(declared) = &self.declared {
            if self.total_credits_cents() != declared.credits_cents {
                return Err(totals_failure("credits"));
            }
            if self.total_debits_cents() != declared.debits_cents {
                return Err(totals_failure("debits"));
            }
            if self.rows.len() != declared.count {
                return Err(totals_failure("count"));
            }
        }
        let last_balance = self.rows.last().and_then(|row| row.balance_cents);
        if let (Some(closing), Some(last)) = (self.closing_balance_cents, last_balance)
            && closing != last
        {
            return Err(totals_failure("closing_balance"));
        }
        Ok(())
    }

    /// The idempotency key of each row, in row order: sha256 of
    /// `booked_on|reference|amount_cents|occurrence`. The running balance is
    /// not part of it (the bank reorders a day's movements between exports, so
    /// it changes). The occurrence counts, from 0, the rows of this file that
    /// share date, reference and amount, so identical rows are not collapsed.
    pub fn fingerprints(&self) -> Vec<String> {
        let mut seen: HashMap<(NaiveDate, &str, i64), usize> = HashMap::new();
        self.rows
            .iter()
            .map(|row| {
                let occurrence = seen
                    .entry((row.booked_on, row.reference.as_str(), row.amount_cents))
                    .or_insert(0);
                let index = *occurrence;
                *occurrence += 1;
                hash_hex(&format!(
                    "{}|{}|{}|{index}",
                    row.booked_on, row.reference, row.amount_cents
                ))
            })
            .collect()
    }
}

pub fn hash_hex(text: &str) -> String {
    sha256_hex(text.as_bytes())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportStatus {
    Completed,
    Failed,
}

impl ImportStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "COMPLETED",
            Self::Failed => "FAILED",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "COMPLETED" => Some(Self::Completed),
            "FAILED" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StatementImport {
    pub id: i64,
    pub bank_account_id: i64,
    pub format: Option<StatementFormat>,
    pub file_name: String,
    pub file_sha256: String,
    pub status: ImportStatus,
    pub period_from: Option<NaiveDate>,
    pub period_to: Option<NaiveDate>,
    pub opening_balance_cents: Option<i64>,
    pub closing_balance_cents: Option<i64>,
    pub rows_total: i32,
    pub rows_inserted: i32,
    pub rows_duplicated: i32,
    pub error_code: Option<String>,
    pub error_line: Option<i32>,
    pub uploaded_by: Option<i64>,
    pub uploaded_at: DateTime<Utc>,
}

/// What is persisted for one import attempt.
#[derive(Debug, Clone, PartialEq)]
pub struct NewImport {
    pub bank_account_id: i64,
    pub format: Option<StatementFormat>,
    pub file_name: String,
    pub file_sha256: String,
    pub storage_key: Option<String>,
    pub status: ImportStatus,
    pub period_from: Option<NaiveDate>,
    pub period_to: Option<NaiveDate>,
    pub opening_balance_cents: Option<i64>,
    pub closing_balance_cents: Option<i64>,
    pub rows_total: i32,
    pub error_code: Option<String>,
    pub error_line: Option<i32>,
    pub uploaded_by: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewMovement {
    pub row: ParsedRow,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReconciliationStatus {
    Unmatched,
    Matched,
}

impl ReconciliationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unmatched => "UNMATCHED",
            Self::Matched => "MATCHED",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_uppercase().as_str() {
            "UNMATCHED" => Some(Self::Unmatched),
            "MATCHED" => Some(Self::Matched),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MovementDirection {
    Credit,
    Debit,
}

impl MovementDirection {
    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "credit" => Some(Self::Credit),
            "debit" => Some(Self::Debit),
            _ => None,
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
    pub import_id: i64,
    pub booked_on: NaiveDate,
    pub reference: String,
    pub description: String,
    pub amount_cents: i64,
    pub balance_cents: Option<i64>,
    pub bank_tx_code: Option<String>,
    pub line_no: i32,
    pub reconciliation_status: ReconciliationStatus,
    /// Invoice the movement is linked to, when it is reconciled.
    pub linked_invoice_id: Option<i64>,
    /// Pocket whose movement it backs, when it is reconciled with a saving.
    pub linked_pocket_id: Option<i64>,
}

/// The search amount: exact signed cents when the text carried a sign,
/// otherwise the absolute value (a person looking for 100 wants the credit
/// and the debit alike).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmountMatch {
    Signed(i64),
    Absolute(i64),
}

/// Position of a movement in the list ordering (`booked_on`, `import_id`,
/// `line_no`, `id`, all descending): the next keyset page starts strictly
/// after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MovementCursor {
    pub booked_on: NaiveDate,
    pub import_id: i64,
    pub line_no: i32,
    pub id: i64,
}

impl From<&BankMovement> for MovementCursor {
    fn from(movement: &BankMovement) -> Self {
        Self {
            booked_on: movement.booked_on,
            import_id: movement.import_id,
            line_no: movement.line_no,
            id: movement.id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MovementFilter {
    pub status: Option<ReconciliationStatus>,
    pub direction: Option<MovementDirection>,
    /// Reference prefix or suffix, or a piece of the description.
    pub text: Option<String>,
    pub amount: Option<AmountMatch>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub bank_account_id: Option<i64>,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MovementFilterInput {
    pub status: String,
    pub direction: String,
    pub q: String,
    pub amount: String,
    pub amount_cents: Option<i64>,
    pub from: String,
    pub to: String,
    pub bank_account_id: Option<i64>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

fn optional_date(value: &str) -> DomainResult<Option<NaiveDate>> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    parse_date(value)
        .map(Some)
        .ok_or(Failure::new(ErrorCode::BankMovementDateInvalid))
}

impl MovementFilterInput {
    pub fn prepare(&self) -> DomainResult<MovementFilter> {
        let status = match self.status.trim() {
            "" => None,
            code => Some(
                ReconciliationStatus::from_code(code)
                    .ok_or(Failure::new(ErrorCode::BankMovementStatusInvalid))?,
            ),
        };
        let direction = match self.direction.trim() {
            "" => None,
            code => Some(
                MovementDirection::from_code(code)
                    .ok_or(Failure::new(ErrorCode::BankMovementDirectionInvalid))?,
            ),
        };
        let amount = match (self.amount_cents, self.amount.trim()) {
            (Some(cents), _) => Some(AmountMatch::Signed(cents)),
            (None, "") => None,
            (None, text) => {
                let (cents, signed) = parse_amount_filter(text)
                    .ok_or(Failure::new(ErrorCode::BankMovementAmountInvalid))?;
                Some(if signed {
                    AmountMatch::Signed(cents)
                } else {
                    AmountMatch::Absolute(cents)
                })
            }
        };
        let text = Some(self.q.trim().to_string()).filter(|text| !text.is_empty());
        let from = optional_date(&self.from)?;
        let to = optional_date(&self.to)?;
        Ok(MovementFilter {
            status,
            direction,
            text,
            amount,
            from,
            to,
            bank_account_id: self.bank_account_id,
            limit: self
                .limit
                .unwrap_or(DEFAULT_MOVEMENT_LIMIT)
                .clamp(1, MAX_MOVEMENT_LIMIT),
            offset: self.offset.unwrap_or(0).max(0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(line: usize, reference: &str, amount: i64, balance: Option<i64>) -> ParsedRow {
        ParsedRow {
            line_no: line,
            booked_on: NaiveDate::from_ymd_opt(2026, 9, 2).unwrap(),
            reference: reference.into(),
            description: String::new(),
            amount_cents: amount,
            balance_cents: balance,
            bank_tx_code: None,
            raw_line: String::new(),
        }
    }

    fn statement(rows: Vec<ParsedRow>) -> ParsedStatement {
        ParsedStatement {
            format: StatementFormat::BanescoTxt,
            period_from: None,
            period_to: None,
            opening_balance_cents: None,
            closing_balance_cents: None,
            declared: None,
            rows,
        }
    }

    #[test]
    fn format_codes_round_trip() {
        for (format, code) in [
            (StatementFormat::BanescoTxt, "BANESCO_TXT"),
            (StatementFormat::BdvPdf, "BDV_PDF"),
            (StatementFormat::BdvOnline, "BDV_ONLINE"),
            (StatementFormat::BinanceApi, "BINANCE_API"),
            (StatementFormat::MercantilOnline, "MERCANTIL_ONLINE"),
        ] {
            assert_eq!(format.as_str(), code);
            assert_eq!(StatementFormat::from_code(code), Some(format));
        }
        assert_eq!(
            StatementFormat::from_code(" bdv_online "),
            Some(StatementFormat::BdvOnline)
        );
        assert_eq!(StatementFormat::from_code("OFX"), None);
    }

    #[test]
    fn amounts_parse_in_every_form_the_banks_print() {
        assert_eq!(parse_ves_amount("-1.234,56"), Some(-123_456));
        assert_eq!(parse_ves_amount("+101.181,00"), Some(10_118_100));
        assert_eq!(parse_ves_amount("264.118,08"), Some(26_411_808));
        assert_eq!(parse_ves_amount("0,00"), Some(0));
        assert_eq!(parse_ves_amount("-0,00"), Some(0));
        assert_eq!(parse_ves_amount("0.00"), Some(0));
        assert_eq!(parse_ves_amount("12.50"), Some(1250));
        assert_eq!(parse_ves_amount("1234,50"), Some(123_450));
        assert_eq!(parse_ves_amount(" -54,00 "), Some(-5400));
        assert_eq!(parse_ves_amount("1.234.567,89"), Some(123_456_789));
    }

    #[test]
    fn amounts_reject_garbage_and_ambiguity() {
        for bad in [
            "",
            "-",
            "+",
            "abc",
            "1.234",
            "1,2",
            "1,234",
            "12,345,67",
            "1..234,56",
            "1.23,45",
            "1234.567,89",
            "--1,00",
            "1 000,00",
            "99999999999999999999,00",
            ",50",
            "1,5a",
        ] {
            assert_eq!(parse_ves_amount(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn filter_amounts_are_lenient() {
        assert_eq!(parse_amount_filter("92072.43"), Some((9_207_243, false)));
        assert_eq!(parse_amount_filter("92.072,43"), Some((9_207_243, false)));
        assert_eq!(parse_amount_filter("100"), Some((10_000, false)));
        assert_eq!(parse_amount_filter("10,5"), Some((1050, false)));
        assert_eq!(parse_amount_filter("-54,00"), Some((-5400, true)));
        assert_eq!(parse_amount_filter("1.2.3"), None);
        assert_eq!(parse_amount_filter("abc"), None);
        assert_eq!(parse_amount_filter("1,234"), None);
    }

    #[test]
    fn fingerprints_are_stable_and_tell_identical_rows_apart() {
        let rows = vec![
            row(1, "1001", -500, Some(9500)),
            row(2, "1001", -500, Some(9000)),
        ];
        let prints = statement(rows).fingerprints();
        assert_ne!(prints[0], prints[1]);
        assert_eq!(prints[0].len(), 64);
        assert_eq!(
            prints[0],
            hash_hex("2026-09-02|1001|-500|0"),
            "documented format"
        );
        assert_eq!(prints[1], hash_hex("2026-09-02|1001|-500|1"));
        let twins = statement(vec![row(1, "7", 0, Some(10)), row(2, "7", 0, Some(10))]);
        let twin_prints = twins.fingerprints();
        assert_ne!(twin_prints[0], twin_prints[1]);
        let no_balance = statement(vec![row(1, "7", 5, None), row(2, "7", 5, None)]);
        let unbalanced = no_balance.fingerprints();
        assert_ne!(unbalanced[0], unbalanced[1]);
        assert_eq!(unbalanced, no_balance.fingerprints());
    }

    #[test]
    fn validation_follows_the_balance_chain_and_names_the_line() {
        let mut ok = statement(vec![
            row(5, "1", -100, Some(900)),
            row(6, "2", 50, Some(950)),
        ]);
        ok.opening_balance_cents = Some(1000);
        assert!(ok.validate().is_ok());
        ok.rows[1].balance_cents = Some(951);
        let failure = ok.validate().unwrap_err();
        assert_eq!(failure.code, ErrorCode::StatementValidationFailed);
        assert_eq!(failure.param(ErrorParam::Line), Some("6"));
    }

    fn dated(mut row: ParsedRow, day: u32, month: u32) -> ParsedRow {
        row.booked_on = NaiveDate::from_ymd_opt(2026, month, day).unwrap();
        row
    }

    #[test]
    fn a_chain_break_states_the_missing_credit_and_the_dates() {
        let mut broken = statement(vec![
            dated(row(126, "1", 100, Some(49_914)), 29, 5),
            dated(row(127, "2", -695_400, Some(453_714)), 2, 6),
        ]);
        broken.opening_balance_cents = Some(49_814);
        let failure = broken.validate().unwrap_err();
        assert_eq!(failure.param(ErrorParam::Line), Some("127"));
        assert_eq!(failure.param(ErrorParam::Amount), Some("10.992,00"));
        assert_eq!(failure.param(ErrorParam::From), Some("29/05/2026"));
        assert_eq!(failure.param(ErrorParam::To), Some("02/06/2026"));
    }

    #[test]
    fn a_chain_break_states_a_missing_debit_with_its_sign() {
        let mut broken = statement(vec![
            dated(row(1, "1", 0, Some(1_000_000)), 1, 3),
            dated(row(2, "2", 50, Some(1_000_050 - 123_456)), 5, 3),
        ]);
        broken.opening_balance_cents = Some(1_000_000);
        let failure = broken.validate().unwrap_err();
        assert_eq!(failure.param(ErrorParam::Amount), Some("-1.234,56"));
        assert_eq!(failure.param(ErrorParam::From), Some("01/03/2026"));
    }

    #[test]
    fn a_first_row_break_starts_at_the_period_or_the_row_itself() {
        let mut broken = statement(vec![dated(row(3, "1", 100, Some(1_500)), 2, 6)]);
        broken.opening_balance_cents = Some(1_000);
        broken.period_from = NaiveDate::from_ymd_opt(2026, 5, 1);
        let failure = broken.validate().unwrap_err();
        assert_eq!(failure.param(ErrorParam::Amount), Some("4,00"));
        assert_eq!(failure.param(ErrorParam::From), Some("01/05/2026"));
        assert_eq!(failure.param(ErrorParam::To), Some("02/06/2026"));
        broken.period_from = None;
        let failure = broken.validate().unwrap_err();
        assert_eq!(failure.param(ErrorParam::From), Some("02/06/2026"));
    }

    #[test]
    fn ves_amounts_group_thousands_with_dots() {
        assert_eq!(format_ves_cents(1_099_200), "10.992,00");
        assert_eq!(format_ves_cents(-5), "-0,05");
        assert_eq!(format_ves_cents(123_456_789), "1.234.567,89");
    }

    #[test]
    fn validation_compares_the_declared_totals() {
        let mut declared = statement(vec![
            row(1, "1", -100, Some(900)),
            row(2, "2", 50, Some(950)),
        ]);
        declared.opening_balance_cents = Some(1000);
        declared.closing_balance_cents = Some(950);
        declared.declared = Some(DeclaredTotals {
            credits_cents: 50,
            debits_cents: -100,
            count: 2,
        });
        assert!(declared.validate().is_ok());
        let mut bad = declared.clone();
        bad.declared.as_mut().unwrap().credits_cents = 51;
        assert_eq!(
            bad.validate().unwrap_err().param(ErrorParam::Check),
            Some("credits")
        );
        let mut bad = declared.clone();
        bad.declared.as_mut().unwrap().count = 3;
        assert_eq!(
            bad.validate().unwrap_err().param(ErrorParam::Check),
            Some("count")
        );
        let mut bad = declared;
        bad.closing_balance_cents = Some(1);
        assert_eq!(
            bad.validate().unwrap_err().param(ErrorParam::Check),
            Some("closing_balance")
        );
    }

    #[test]
    fn movement_filter_validates_and_clamps() {
        let input = MovementFilterInput {
            status: "unmatched".into(),
            direction: "Credit".into(),
            q: " 1234 ".into(),
            amount: "92.072,43".into(),
            from: "2026-09-01".into(),
            limit: Some(10_000),
            offset: Some(-4),
            ..MovementFilterInput::default()
        };
        let filter = input.prepare().unwrap();
        assert_eq!(filter.status, Some(ReconciliationStatus::Unmatched));
        assert_eq!(filter.direction, Some(MovementDirection::Credit));
        assert_eq!(filter.text.as_deref(), Some("1234"));
        assert_eq!(filter.amount, Some(AmountMatch::Absolute(9_207_243)));
        assert_eq!(filter.limit, MAX_MOVEMENT_LIMIT);
        assert_eq!(filter.offset, 0);
        let bad = MovementFilterInput {
            status: "nope".into(),
            ..MovementFilterInput::default()
        };
        assert_eq!(
            bad.prepare().unwrap_err().code,
            ErrorCode::BankMovementStatusInvalid
        );
        let bad_date = MovementFilterInput {
            to: "09/01/2026".into(),
            ..MovementFilterInput::default()
        };
        assert_eq!(
            bad_date.prepare().unwrap_err().code,
            ErrorCode::BankMovementDateInvalid
        );
        let cents = MovementFilterInput {
            amount_cents: Some(-5),
            ..MovementFilterInput::default()
        };
        assert_eq!(
            cents.prepare().unwrap().amount,
            Some(AmountMatch::Signed(-5))
        );
    }
}
