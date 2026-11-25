//! Banco de Venezuela PDF statements, read from the text layer that
//! `pdftotext -layout` extracts. The header block (totals, period) repeats on
//! every page and the page footer is unreliable, so only table rows and the
//! first totals block are used.

use chrono::NaiveDate;

use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::statement::{
    DeclaredTotals, ParsedRow, ParsedStatement, StatementFormat, parse_ves_amount,
};

use super::{Confidence, StatementInput, StatementParser, parse_failure};

const DATE_FORMAT: &str = "%d/%m/%Y";
const TYPE_OPENING: &str = "SI";
const TYPES: [&str; 3] = ["NC", "ND", TYPE_OPENING];
const MIN_REFERENCE_DIGITS: usize = 6;
/// Saldo inicial, promedio, final, total débitos, total créditos, transacciones.
const TOTALS_VALUES: usize = 6;
/// reference, description, date, type, debit, credit, balance.
const MIN_ROW_TOKENS: usize = 7;
const TAIL_COLUMNS: usize = 5;

pub struct BdvPdfParser;

struct Tail {
    booked_on: NaiveDate,
    tx_code: String,
    debit: i64,
    credit: i64,
    balance: i64,
}

/// The last five columns: date, type, debit, credit, balance.
fn parse_tail(tokens: &[&str]) -> Option<Tail> {
    let count = tokens.len();
    if count < TAIL_COLUMNS + 1 {
        return None;
    }
    let tx_code = tokens[count - 4];
    if !TYPES.contains(&tx_code) {
        return None;
    }
    Some(Tail {
        booked_on: NaiveDate::parse_from_str(tokens[count - 5], DATE_FORMAT).ok()?,
        tx_code: tx_code.to_string(),
        debit: parse_ves_amount(tokens[count - 3])?,
        credit: parse_ves_amount(tokens[count - 2])?,
        balance: parse_ves_amount(tokens[count - 1])?,
    })
}

fn find_totals(lines: &[&str]) -> DomainResult<Option<(DeclaredTotals, i64, i64)>> {
    let Some(label) = lines
        .iter()
        .position(|line| line.contains("Saldo inicial") && line.contains("Total transacciones"))
    else {
        return Ok(None);
    };
    let Some(offset) = lines[label + 1..]
        .iter()
        .position(|line| !line.trim().is_empty())
    else {
        return Ok(None);
    };
    let index = label + 1 + offset;
    let fail = || parse_failure(index + 1);
    let tokens: Vec<&str> = lines[index].split_whitespace().collect();
    if tokens.len() != TOTALS_VALUES {
        return Err(fail());
    }
    let amount = |position: usize| parse_ves_amount(tokens[position]).ok_or_else(fail);
    let opening = amount(0)?;
    let closing = amount(2)?;
    let debits = amount(3)?;
    let credits = amount(4)?;
    let count = tokens[5].parse::<usize>().map_err(|_| fail())?;
    Ok(Some((
        DeclaredTotals {
            credits_cents: credits,
            // Banks print the debit total negative; normalize if one does not.
            debits_cents: -debits.abs(),
            count,
        },
        opening,
        closing,
    )))
}

fn find_period(lines: &[&str]) -> Option<(NaiveDate, NaiveDate)> {
    lines.iter().find_map(|line| {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        tokens.windows(3).find_map(|window| {
            if window[1] != "-" {
                return None;
            }
            let from = NaiveDate::parse_from_str(window[0], DATE_FORMAT).ok()?;
            let to = NaiveDate::parse_from_str(window[2], DATE_FORMAT).ok()?;
            Some((from, to))
        })
    })
}

impl StatementParser for BdvPdfParser {
    fn format(&self) -> StatementFormat {
        StatementFormat::BdvPdf
    }

    fn sniff(&self, input: &StatementInput) -> Confidence {
        let text = &input.text;
        let markers = [
            "Estado de cuenta",
            "Saldo inicial",
            "Total transacciones",
            "Referencia",
        ];
        if input.is_pdf && markers.iter().all(|marker| text.contains(marker)) {
            Confidence(95)
        } else {
            Confidence::NONE
        }
    }

    fn parse(&self, input: &StatementInput) -> DomainResult<ParsedStatement> {
        let lines: Vec<&str> = input.text.lines().collect();
        let (declared, declared_opening, declared_closing) =
            find_totals(&lines)?.ok_or_else(|| parse_failure(1))?;
        let mut opening: Option<i64> = None;
        let mut rows = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            let line_no = index + 1;
            let trimmed = line.trim();
            let tokens: Vec<&str> = trimmed.split_whitespace().collect();
            let Some(tail) = parse_tail(&tokens) else {
                continue;
            };
            if tail.tx_code == TYPE_OPENING {
                opening.get_or_insert(tail.balance);
                continue;
            }
            let reference = tokens[0];
            if tokens.len() < MIN_ROW_TOKENS
                || reference.len() < MIN_REFERENCE_DIGITS
                || !reference.bytes().all(|byte| byte.is_ascii_digit())
            {
                return Err(parse_failure(line_no));
            }
            rows.push(ParsedRow {
                line_no,
                booked_on: tail.booked_on,
                reference: reference.to_string(),
                description: tokens[1..tokens.len() - TAIL_COLUMNS].join(" "),
                amount_cents: tail
                    .debit
                    .checked_add(tail.credit)
                    .ok_or_else(|| parse_failure(line_no))?,
                balance_cents: Some(tail.balance),
                bank_tx_code: Some(tail.tx_code),
                raw_line: trimmed.to_string(),
            });
        }
        if rows.is_empty() {
            return Err(parse_failure(1));
        }
        let opening = opening.unwrap_or(declared_opening);
        if opening != declared_opening {
            return Err(Failure::new(ErrorCode::StatementTotalsMismatch)
                .with(ErrorParam::Check, "opening_balance"));
        }
        let (period_from, period_to) = match find_period(&lines) {
            Some((from, to)) => (Some(from), Some(to)),
            None => (
                rows.iter().map(|row| row.booked_on).min(),
                rows.iter().map(|row| row.booked_on).max(),
            ),
        };
        Ok(ParsedStatement {
            format: StatementFormat::BdvPdf,
            period_from,
            period_to,
            opening_balance_cents: Some(opening),
            closing_balance_cents: Some(declared_closing),
            declared: Some(declared),
            rows,
        })
    }
}
