use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::application::reconciliation::LinkRequest;
use crate::application::statement_imports::{ImportPreview, PreviewRow};
use crate::domain::bank::{BankAccount, BankAccountInput};
use crate::domain::reconciliation::{InvoiceBankLink, InvoiceLinks};
use crate::domain::statement::{
    BankMovement, MovementDirection, MovementFilterInput, StatementFormat, StatementImport,
};

use super::dto::timestamp;

const CENTS_PER_UNIT: f64 = 100.0;

/// A money amount as a decimal number for display next to its exact cents.
pub(super) fn decimal(cents: i64) -> f64 {
    cents as f64 / CENTS_PER_UNIT
}

#[derive(Serialize)]
pub struct BankAccountDto {
    pub id: i64,
    pub bank_code: String,
    pub bank_name: Option<&'static str>,
    pub alias: String,
    pub account_mask: String,
    pub currency_code: String,
    pub movement_count: i64,
    pub created_at: String,
}

impl From<BankAccount> for BankAccountDto {
    fn from(account: BankAccount) -> Self {
        Self {
            id: account.id,
            bank_name: account.bank_name(),
            bank_code: account.bank_code,
            alias: account.alias,
            account_mask: account.account_mask,
            currency_code: account.currency_code,
            movement_count: account.movement_count,
            created_at: timestamp(account.created_at),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct BankAccountRequest {
    pub bank_code: String,
    pub alias: String,
    pub account_mask: String,
    pub currency_code: String,
}

impl From<BankAccountRequest> for BankAccountInput {
    fn from(request: BankAccountRequest) -> Self {
        Self {
            bank_code: request.bank_code,
            alias: request.alias,
            account_mask: request.account_mask,
            currency_code: request.currency_code,
        }
    }
}

#[derive(Serialize)]
pub struct StatementImportDto {
    pub id: i64,
    pub bank_account_id: i64,
    pub format: Option<&'static str>,
    pub file_name: String,
    pub file_sha256: String,
    pub status: &'static str,
    pub period_from: Option<NaiveDate>,
    pub period_to: Option<NaiveDate>,
    pub opening_balance: Option<f64>,
    pub opening_balance_cents: Option<i64>,
    pub closing_balance: Option<f64>,
    pub closing_balance_cents: Option<i64>,
    pub rows_total: i32,
    pub rows_inserted: i32,
    pub rows_duplicated: i32,
    pub error_code: Option<String>,
    pub error_line: Option<i32>,
    pub uploaded_by: Option<i64>,
    pub uploaded_at: String,
}

impl From<StatementImport> for StatementImportDto {
    fn from(import: StatementImport) -> Self {
        Self {
            id: import.id,
            bank_account_id: import.bank_account_id,
            format: import.format.map(StatementFormat::as_str),
            file_name: import.file_name,
            file_sha256: import.file_sha256,
            status: import.status.as_str(),
            period_from: import.period_from,
            period_to: import.period_to,
            opening_balance: import.opening_balance_cents.map(decimal),
            opening_balance_cents: import.opening_balance_cents,
            closing_balance: import.closing_balance_cents.map(decimal),
            closing_balance_cents: import.closing_balance_cents,
            rows_total: import.rows_total,
            rows_inserted: import.rows_inserted,
            rows_duplicated: import.rows_duplicated,
            error_code: import.error_code,
            error_line: import.error_line,
            uploaded_by: import.uploaded_by,
            uploaded_at: timestamp(import.uploaded_at),
        }
    }
}

#[derive(Serialize)]
pub struct PreviewRowDto {
    pub line_no: usize,
    pub booked_on: NaiveDate,
    pub reference: String,
    pub description: String,
    pub amount: f64,
    pub amount_cents: i64,
    pub direction: &'static str,
    pub balance: Option<f64>,
    pub balance_cents: Option<i64>,
    pub bank_tx_code: Option<String>,
    pub is_duplicate: bool,
}

fn direction_name(amount_cents: i64) -> &'static str {
    match MovementDirection::of(amount_cents) {
        MovementDirection::Credit => "credit",
        MovementDirection::Debit => "debit",
    }
}

impl From<PreviewRow> for PreviewRowDto {
    fn from(preview: PreviewRow) -> Self {
        let row = preview.row;
        Self {
            line_no: row.line_no,
            booked_on: row.booked_on,
            reference: row.reference,
            description: row.description,
            amount: decimal(row.amount_cents),
            amount_cents: row.amount_cents,
            direction: direction_name(row.amount_cents),
            balance: row.balance_cents.map(decimal),
            balance_cents: row.balance_cents,
            bank_tx_code: row.bank_tx_code,
            is_duplicate: preview.is_duplicate,
        }
    }
}

#[derive(Serialize)]
pub struct ImportPreviewDto {
    pub dry_run: bool,
    pub format: &'static str,
    pub period_from: Option<NaiveDate>,
    pub period_to: Option<NaiveDate>,
    pub opening_balance: Option<f64>,
    pub opening_balance_cents: Option<i64>,
    pub closing_balance: Option<f64>,
    pub closing_balance_cents: Option<i64>,
    pub rows_total: usize,
    pub rows_new: usize,
    pub rows_duplicated: usize,
    pub total_credits: f64,
    pub total_credits_cents: i64,
    pub total_debits: f64,
    pub total_debits_cents: i64,
    pub rows: Vec<PreviewRowDto>,
}

impl From<ImportPreview> for ImportPreviewDto {
    fn from(preview: ImportPreview) -> Self {
        Self {
            dry_run: true,
            format: preview.format.as_str(),
            period_from: preview.period_from,
            period_to: preview.period_to,
            opening_balance: preview.opening_balance_cents.map(decimal),
            opening_balance_cents: preview.opening_balance_cents,
            closing_balance: preview.closing_balance_cents.map(decimal),
            closing_balance_cents: preview.closing_balance_cents,
            rows_total: preview.rows_total,
            rows_new: preview.rows_new,
            rows_duplicated: preview.rows_duplicated,
            total_credits: decimal(preview.total_credits_cents),
            total_credits_cents: preview.total_credits_cents,
            total_debits: decimal(preview.total_debits_cents),
            total_debits_cents: preview.total_debits_cents,
            rows: preview.rows.into_iter().map(PreviewRowDto::from).collect(),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ImportQuery {
    pub dry_run: bool,
    pub format: Option<String>,
}

#[derive(Serialize)]
pub struct BankMovementDto {
    pub id: i64,
    pub bank_account_id: i64,
    pub import_id: i64,
    pub booked_on: NaiveDate,
    pub reference: String,
    pub description: String,
    pub amount: f64,
    pub amount_cents: i64,
    pub direction: &'static str,
    pub balance: Option<f64>,
    pub balance_cents: Option<i64>,
    pub bank_tx_code: Option<String>,
    pub line_no: i32,
    pub reconciliation_status: &'static str,
    pub linked_invoice_id: Option<i64>,
    pub linked_pocket_id: Option<i64>,
}

impl From<BankMovement> for BankMovementDto {
    fn from(movement: BankMovement) -> Self {
        Self {
            id: movement.id,
            bank_account_id: movement.bank_account_id,
            import_id: movement.import_id,
            booked_on: movement.booked_on,
            reference: movement.reference,
            description: movement.description,
            amount: decimal(movement.amount_cents),
            amount_cents: movement.amount_cents,
            direction: direction_name(movement.amount_cents),
            balance: movement.balance_cents.map(decimal),
            balance_cents: movement.balance_cents,
            bank_tx_code: movement.bank_tx_code,
            line_no: movement.line_no,
            reconciliation_status: movement.reconciliation_status.as_str(),
            linked_invoice_id: movement.linked_invoice_id,
            linked_pocket_id: movement.linked_pocket_id,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct MovementQuery {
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

impl From<MovementQuery> for MovementFilterInput {
    fn from(query: MovementQuery) -> Self {
        Self {
            status: query.status,
            direction: query.direction,
            q: query.q,
            amount: query.amount,
            amount_cents: query.amount_cents,
            from: query.from,
            to: query.to,
            bank_account_id: query.bank_account_id,
            limit: query.limit,
            offset: query.offset,
        }
    }
}

#[derive(Deserialize)]
pub struct MovementExportRequest {
    pub movement_ids: Option<Vec<i64>>,
    pub filter: Option<MovementQuery>,
    pub file_name: String,
}

#[derive(Deserialize)]
pub struct BankLinkRequest {
    pub movement_id: i64,
    #[serde(default)]
    pub confirm_amount_mismatch: bool,
    #[serde(default)]
    pub mark_paid: bool,
}

impl From<BankLinkRequest> for LinkRequest {
    fn from(request: BankLinkRequest) -> Self {
        Self {
            movement_id: request.movement_id,
            confirm_amount_mismatch: request.confirm_amount_mismatch,
            mark_paid: request.mark_paid,
        }
    }
}

#[derive(Serialize)]
pub struct BankLinkDto {
    pub id: i64,
    pub invoice_id: i64,
    pub movement_id: i64,
    pub linked_by: Option<i64>,
    pub linked_at: String,
    pub movement: BankMovementDto,
}

impl From<InvoiceBankLink> for BankLinkDto {
    fn from(link: InvoiceBankLink) -> Self {
        Self {
            id: link.id,
            invoice_id: link.invoice_id,
            movement_id: link.movement.id,
            linked_by: link.linked_by,
            linked_at: timestamp(link.linked_at),
            movement: link.movement.into(),
        }
    }
}

/// The links of an invoice with what they add up to, in `currency_code`
/// (the currency of the linked bank accounts, VES when there are none).
/// Totals are `null` when the invoice cannot be expressed in that currency.
#[derive(Serialize)]
pub struct BankLinksDto {
    pub currency_code: String,
    pub links: Vec<BankLinkDto>,
    pub applied: f64,
    pub applied_cents: i64,
    pub amount_due: Option<f64>,
    pub amount_due_cents: Option<i64>,
    pub remaining: Option<f64>,
    pub remaining_cents: Option<i64>,
}

impl From<InvoiceLinks> for BankLinksDto {
    fn from(summary: InvoiceLinks) -> Self {
        Self {
            currency_code: summary.currency_code,
            applied: decimal(summary.applied_cents),
            applied_cents: summary.applied_cents,
            amount_due: summary.amount_due_cents.map(decimal),
            amount_due_cents: summary.amount_due_cents,
            remaining: summary.remaining_cents.map(decimal),
            remaining_cents: summary.remaining_cents,
            links: summary.links.into_iter().map(BankLinkDto::from).collect(),
        }
    }
}
