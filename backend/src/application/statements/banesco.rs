//! Banesco "TXT" statements: one fixed-width line per movement,
//! `dd/mm/yyyy reference description ±amount balance`.

use chrono::NaiveDate;

use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::statement::{ParsedRow, ParsedStatement, StatementFormat, parse_ves_amount};

use super::{Confidence, StatementInput, StatementParser, parse_failure};

const DATE_FORMAT: &str = "%d/%m/%Y";
const DATE_LENGTH: usize = 10;
/// Date, reference, at least one description word, amount, balance.
const MIN_TOKENS: usize = 5;

pub struct BanescoTxtParser;

fn is_header(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("Fecha")
        && line.contains("Referencia")
        && line.contains("Monto")
        && line.contains("Saldo")
}

fn parse_row(line_no: usize, line: &str) -> Option<ParsedRow> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < MIN_TOKENS {
        return None;
    }
    let last = tokens.len() - 1;
    if tokens[0].len() != DATE_LENGTH {
        return None;
    }
    let booked_on = NaiveDate::parse_from_str(tokens[0], DATE_FORMAT).ok()?;
    let reference = tokens[1];
    if !reference.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    // The amount always carries an explicit sign; the balance may be negative.
    let amount_text = tokens[last - 1];
    if !amount_text.starts_with(['+', '-']) {
        return None;
    }
    Some(ParsedRow {
        line_no,
        booked_on,
        reference: reference.to_string(),
        description: tokens[2..last - 1].join(" "),
        amount_cents: parse_ves_amount(amount_text)?,
        balance_cents: Some(parse_ves_amount(tokens[last])?),
        bank_tx_code: None,
        raw_line: line.trim_end().to_string(),
    })
}

impl StatementParser for BanescoTxtParser {
    fn format(&self) -> StatementFormat {
        StatementFormat::BanescoTxt
    }

    fn sniff(&self, input: &StatementInput) -> Confidence {
        if input.is_pdf {
            return Confidence::NONE;
        }
        let mut lines = input
            .text
            .lines()
            .enumerate()
            .filter(|(_, line)| !line.trim().is_empty());
        match lines.next() {
            Some((_, first)) if is_header(first) => Confidence(95),
            Some((index, first)) if parse_row(index + 1, first).is_some() => Confidence(70),
            _ => Confidence::NONE,
        }
    }

    fn parse(&self, input: &StatementInput) -> DomainResult<ParsedStatement> {
        let mut rows = Vec::new();
        for (index, line) in input.text.lines().enumerate() {
            let line_no = index + 1;
            if line.trim().is_empty() || is_header(line) {
                continue;
            }
            rows.push(parse_row(line_no, line).ok_or_else(|| parse_failure(line_no))?);
        }
        let (first, last) = match (rows.first(), rows.last()) {
            (Some(first), Some(last)) => (first, last),
            _ => return Err(Failure::new(ErrorCode::StatementUnsupportedFormat)),
        };
        // The file carries no opening balance: it is what the first row started from.
        let opening = first
            .balance_cents
            .and_then(|balance| balance.checked_sub(first.amount_cents));
        let closing = last.balance_cents;
        let period_from = rows.iter().map(|row| row.booked_on).min();
        let period_to = rows.iter().map(|row| row.booked_on).max();
        Ok(ParsedStatement {
            format: StatementFormat::BanescoTxt,
            period_from,
            period_to,
            opening_balance_cents: opening,
            closing_balance_cents: closing,
            declared: None,
            rows,
        })
    }
}
