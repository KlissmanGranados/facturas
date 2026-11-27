use serde::{Deserialize, Serialize};

use crate::domain::bank::{
    BankAccount, BankLink, BankMovement, ImportPreview, ImportStatus, InvoiceLinks, LinkRequest,
    MovementStatus, PreviewRow, StatementImport,
};

#[derive(Debug, Deserialize)]
pub struct BankAccountDto {
    pub id: i64,
    #[serde(default)]
    pub bank_code: String,
    #[serde(default)]
    pub bank_name: Option<String>,
    #[serde(default)]
    pub alias: String,
    #[serde(default)]
    pub account_mask: String,
    #[serde(default)]
    pub currency_code: String,
    #[serde(default)]
    pub movement_count: i64,
}

impl From<BankAccountDto> for BankAccount {
    fn from(dto: BankAccountDto) -> Self {
        BankAccount {
            id: Some(dto.id),
            bank_code: dto.bank_code,
            bank_name: dto.bank_name,
            alias: dto.alias,
            account_mask: dto.account_mask,
            currency_code: dto.currency_code,
            movement_count: dto.movement_count,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct BankAccountRequest<'a> {
    pub bank_code: &'a str,
    pub alias: &'a str,
    pub account_mask: &'a str,
    pub currency_code: &'a str,
}

impl<'a> From<&'a BankAccount> for BankAccountRequest<'a> {
    fn from(account: &'a BankAccount) -> Self {
        Self {
            bank_code: account.bank_code.trim(),
            alias: account.alias.trim(),
            account_mask: account.account_mask.trim(),
            currency_code: account.currency_code.trim(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct StatementImportDto {
    pub id: i64,
    #[serde(default)]
    pub bank_account_id: i64,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub file_name: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub period_from: Option<String>,
    #[serde(default)]
    pub period_to: Option<String>,
    #[serde(default)]
    pub rows_total: i64,
    #[serde(default)]
    pub rows_inserted: i64,
    #[serde(default)]
    pub rows_duplicated: i64,
    #[serde(default)]
    pub error_code: Option<String>,
    #[serde(default)]
    pub error_line: Option<i64>,
    #[serde(default)]
    pub uploaded_at: String,
}

impl From<StatementImportDto> for StatementImport {
    fn from(dto: StatementImportDto) -> Self {
        StatementImport {
            id: dto.id,
            bank_account_id: dto.bank_account_id,
            format: dto.format,
            file_name: dto.file_name,
            status: ImportStatus::parse(&dto.status),
            period_from: dto.period_from,
            period_to: dto.period_to,
            rows_total: dto.rows_total,
            rows_inserted: dto.rows_inserted,
            rows_duplicated: dto.rows_duplicated,
            error_code: dto.error_code,
            error_line: dto.error_line,
            uploaded_at: dto.uploaded_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct PreviewRowDto {
    #[serde(default)]
    pub line_no: i64,
    #[serde(default)]
    pub booked_on: String,
    #[serde(default)]
    pub reference: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub amount_cents: i64,
    #[serde(default)]
    pub is_duplicate: bool,
}

#[derive(Debug, Deserialize)]
pub struct ImportPreviewDto {
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub period_from: Option<String>,
    #[serde(default)]
    pub period_to: Option<String>,
    #[serde(default)]
    pub opening_balance_cents: Option<i64>,
    #[serde(default)]
    pub closing_balance_cents: Option<i64>,
    #[serde(default)]
    pub rows_total: i64,
    #[serde(default)]
    pub rows_new: i64,
    #[serde(default)]
    pub rows_duplicated: i64,
    #[serde(default)]
    pub total_credits_cents: i64,
    #[serde(default)]
    pub total_debits_cents: i64,
    #[serde(default)]
    pub rows: Vec<PreviewRowDto>,
}

impl From<ImportPreviewDto> for ImportPreview {
    fn from(dto: ImportPreviewDto) -> Self {
        ImportPreview {
            format: dto.format,
            period_from: dto.period_from,
            period_to: dto.period_to,
            opening_balance_cents: dto.opening_balance_cents,
            closing_balance_cents: dto.closing_balance_cents,
            rows_total: dto.rows_total,
            rows_new: dto.rows_new,
            rows_duplicated: dto.rows_duplicated,
            total_credits_cents: dto.total_credits_cents,
            total_debits_cents: dto.total_debits_cents,
            rows: dto
                .rows
                .into_iter()
                .map(|row| PreviewRow {
                    line_no: row.line_no,
                    booked_on: row.booked_on,
                    reference: row.reference,
                    description: row.description,
                    amount_cents: row.amount_cents,
                    is_duplicate: row.is_duplicate,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct BankMovementDto {
    pub id: i64,
    #[serde(default)]
    pub bank_account_id: i64,
    #[serde(default)]
    pub booked_on: String,
    #[serde(default)]
    pub reference: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub amount_cents: i64,
    #[serde(default)]
    pub reconciliation_status: String,
    #[serde(default)]
    pub linked_invoice_id: Option<i64>,
}

impl From<BankMovementDto> for BankMovement {
    fn from(dto: BankMovementDto) -> Self {
        BankMovement {
            id: dto.id,
            bank_account_id: dto.bank_account_id,
            booked_on: dto.booked_on,
            reference: dto.reference,
            description: dto.description,
            amount_cents: dto.amount_cents,
            status: MovementStatus::parse(&dto.reconciliation_status),
            linked_invoice_id: dto.linked_invoice_id,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct BankLinkDto {
    pub id: i64,
    #[serde(default)]
    pub invoice_id: i64,
    #[serde(default)]
    pub linked_at: String,
    pub movement: BankMovementDto,
}

#[derive(Debug, Deserialize)]
pub struct BankLinksDto {
    #[serde(default)]
    pub currency_code: String,
    #[serde(default)]
    pub links: Vec<BankLinkDto>,
    #[serde(default)]
    pub applied_cents: i64,
    #[serde(default)]
    pub amount_due_cents: Option<i64>,
    #[serde(default)]
    pub remaining_cents: Option<i64>,
}

impl From<BankLinksDto> for InvoiceLinks {
    fn from(dto: BankLinksDto) -> Self {
        InvoiceLinks {
            currency_code: dto.currency_code,
            links: dto
                .links
                .into_iter()
                .map(|link| BankLink {
                    id: link.id,
                    invoice_id: link.invoice_id,
                    movement: link.movement.into(),
                    linked_at: link.linked_at,
                })
                .collect(),
            applied_cents: dto.applied_cents,
            amount_due_cents: dto.amount_due_cents,
            remaining_cents: dto.remaining_cents,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct BankLinkRequest {
    pub movement_id: i64,
    pub confirm_amount_mismatch: bool,
    pub mark_paid: bool,
}

impl From<&LinkRequest> for BankLinkRequest {
    fn from(request: &LinkRequest) -> Self {
        Self {
            movement_id: request.movement_id,
            confirm_amount_mismatch: request.confirm_amount_mismatch,
            mark_paid: request.mark_paid,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_count_is_read_and_defaults_to_zero_for_older_servers() {
        let with: BankAccountDto = serde_json::from_str(r#"{"id":3,"movement_count":5}"#).unwrap();
        assert_eq!(BankAccount::from(with).movement_count, 5);
        let without: BankAccountDto = serde_json::from_str(r#"{"id":3}"#).unwrap();
        assert_eq!(BankAccount::from(without).movement_count, 0);
    }
}
