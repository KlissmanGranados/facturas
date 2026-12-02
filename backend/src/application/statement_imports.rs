use std::sync::Arc;

use chrono::NaiveDate;

use crate::domain::attachment::UploadedFile;
use crate::domain::error::{DomainResult, ErrorCategory, ErrorCode, ErrorParam, Failure};
use crate::domain::statement::{
    ImportStatus, NewImport, NewMovement, ParsedRow, ParsedStatement, StatementFormat,
    StatementImport, sha256_hex,
};
use crate::domain::user::User;

use super::access::AccessService;
use super::ports::{BankAccountRepository, FileStorage, PdfTextExtractor, StatementRepository};
use super::statements::{ParserRegistry, StatementInput, decode_text};

const PDF_MAGIC: &[u8] = b"%PDF-";

/// One row of a dry-run preview.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewRow {
    pub row: ParsedRow,
    pub is_duplicate: bool,
}

/// What an import would do, computed without writing anything.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportPreview {
    pub format: StatementFormat,
    pub period_from: Option<NaiveDate>,
    pub period_to: Option<NaiveDate>,
    pub opening_balance_cents: Option<i64>,
    pub closing_balance_cents: Option<i64>,
    pub rows_total: usize,
    pub rows_new: usize,
    pub rows_duplicated: usize,
    pub total_credits_cents: i64,
    pub total_debits_cents: i64,
    pub rows: Vec<PreviewRow>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImportOutcome {
    Imported(StatementImport),
    Preview(ImportPreview),
}

/// What importing already-parsed rows did (bank-sync results).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ParsedImportOutcome {
    /// The statement import, `None` for an empty file (nothing to record).
    pub import_id: Option<i64>,
    pub rows_total: i32,
    pub rows_inserted: i32,
    pub rows_duplicated: i32,
}

pub struct StatementImportService {
    access: Arc<AccessService>,
    accounts: Arc<dyn BankAccountRepository>,
    statements: Arc<dyn StatementRepository>,
    storage: Arc<dyn FileStorage>,
    pdf: Arc<dyn PdfTextExtractor>,
    parsers: ParserRegistry,
}

impl StatementImportService {
    pub fn new(
        access: Arc<AccessService>,
        accounts: Arc<dyn BankAccountRepository>,
        statements: Arc<dyn StatementRepository>,
        storage: Arc<dyn FileStorage>,
        pdf: Arc<dyn PdfTextExtractor>,
        parsers: ParserRegistry,
    ) -> Self {
        Self {
            access,
            accounts,
            statements,
            storage,
            pdf,
            parsers,
        }
    }

    pub async fn list(
        &self,
        actor: &User,
        account_id: i64,
        bank_account_id: i64,
    ) -> DomainResult<Vec<StatementImport>> {
        self.access.require_read(actor, account_id).await?;
        self.require_bank_account(account_id, bank_account_id)
            .await?;
        self.statements
            .list_imports(account_id, bank_account_id)
            .await
    }

    pub async fn get(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
    ) -> DomainResult<StatementImport> {
        self.access.require_read(actor, account_id).await?;
        self.statements
            .find_import(account_id, id)
            .await?
            .ok_or(Failure::new(ErrorCode::StatementNotFound))
    }

    pub async fn import(
        &self,
        actor: &User,
        account_id: i64,
        bank_account_id: i64,
        file: UploadedFile,
        format: Option<StatementFormat>,
        dry_run: bool,
    ) -> DomainResult<ImportOutcome> {
        self.access.require_write(actor, account_id).await?;
        self.require_bank_account(account_id, bank_account_id)
            .await?;
        let file_sha256 = sha256_hex(&file.bytes);
        if self
            .statements
            .completed_import_exists(account_id, bank_account_id, &file_sha256)
            .await?
        {
            return Err(ErrorCode::StatementAlreadyImported.into());
        }
        let mut detected = format;
        let parsed = self.read(&file, format, &mut detected).await;
        let statement = match parsed {
            Ok(statement) => statement,
            Err(failure) => {
                if !dry_run && failure.category() == ErrorCategory::Validation {
                    let attempt = NewImport {
                        bank_account_id,
                        format: detected,
                        file_name: file.file_name.clone(),
                        file_sha256,
                        storage_key: None,
                        status: ImportStatus::Failed,
                        period_from: None,
                        period_to: None,
                        opening_balance_cents: None,
                        closing_balance_cents: None,
                        rows_total: 0,
                        error_code: Some(failure.code.as_str().to_string()),
                        error_line: failure
                            .param(ErrorParam::Line)
                            .and_then(|line| line.parse().ok()),
                        uploaded_by: actor.id,
                    };
                    self.statements.record_failed(account_id, &attempt).await?;
                }
                return Err(failure);
            }
        };
        let fingerprints = statement.fingerprints();
        if dry_run {
            let existing = self
                .statements
                .existing_fingerprints(account_id, bank_account_id, &fingerprints)
                .await?;
            return Ok(ImportOutcome::Preview(preview(
                &statement,
                &fingerprints,
                &existing,
            )));
        }
        let storage_key = self.storage.save(&file.bytes).await?;
        let attempt = NewImport {
            bank_account_id,
            format: Some(statement.format),
            file_name: file.file_name,
            file_sha256,
            storage_key: Some(storage_key.clone()),
            status: ImportStatus::Completed,
            period_from: statement.period_from,
            period_to: statement.period_to,
            opening_balance_cents: statement.opening_balance_cents,
            closing_balance_cents: statement.closing_balance_cents,
            rows_total: i32::try_from(statement.rows.len()).map_err(Failure::internal)?,
            error_code: None,
            error_line: None,
            uploaded_by: actor.id,
        };
        let movements: Vec<NewMovement> = statement
            .rows
            .into_iter()
            .zip(fingerprints)
            .map(|(row, fingerprint)| NewMovement { row, fingerprint })
            .collect();
        match self
            .statements
            .record_completed(account_id, &attempt, &movements)
            .await
        {
            Ok(import) => Ok(ImportOutcome::Imported(import)),
            Err(failure) => {
                self.discard_file(&storage_key).await;
                Err(failure)
            }
        }
    }

    /// Reference of the account's newest stored movement, for bank-sync
    /// jobs (a worker stops reading once it reaches it). No actor: the sync
    /// run owns the authorization.
    pub async fn latest_reference(
        &self,
        owner_id: i64,
        bank_account_id: i64,
    ) -> DomainResult<Option<String>> {
        self.statements
            .latest_movement_reference(owner_id, bank_account_id)
            .await
    }

    /// Imports rows a worker already parsed (bank-sync). There is no actor:
    /// the sync run owns the authorization. Same immutability, fingerprints
    /// and counters as a manual import, `uploaded_by` is the owner. An
    /// empty file records nothing; a file already imported counts as a
    /// success with 0 inserted. A rows validation failure is recorded as a
    /// failed import and returned (it carries the offending line).
    pub async fn import_parsed(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        file_name: &str,
        raw_text: &str,
        format: StatementFormat,
        rows: Vec<ParsedRow>,
    ) -> DomainResult<ParsedImportOutcome> {
        self.require_bank_account(owner_id, bank_account_id).await?;
        let rows_total = i32::try_from(rows.len()).map_err(Failure::internal)?;
        if rows.is_empty() {
            return Ok(ParsedImportOutcome::default());
        }
        let bytes = raw_text.as_bytes();
        let file_sha256 = sha256_hex(bytes);
        if self
            .statements
            .completed_import_exists(owner_id, bank_account_id, &file_sha256)
            .await?
        {
            let import_id = self
                .statements
                .list_imports(owner_id, bank_account_id)
                .await?
                .into_iter()
                .find(|import| {
                    import.file_sha256 == file_sha256 && import.status == ImportStatus::Completed
                })
                .map(|import| import.id);
            return Ok(ParsedImportOutcome {
                import_id,
                rows_total,
                rows_inserted: 0,
                rows_duplicated: rows_total,
            });
        }
        let statement = ParsedStatement {
            format,
            period_from: rows.iter().map(|row| row.booked_on).min(),
            period_to: rows.iter().map(|row| row.booked_on).max(),
            opening_balance_cents: None,
            closing_balance_cents: None,
            declared: None,
            rows,
        };
        if let Err(failure) = statement.validate() {
            let attempt = NewImport {
                bank_account_id,
                format: Some(format),
                file_name: file_name.to_string(),
                file_sha256,
                storage_key: None,
                status: ImportStatus::Failed,
                period_from: None,
                period_to: None,
                opening_balance_cents: None,
                closing_balance_cents: None,
                rows_total: 0,
                error_code: Some(failure.code.as_str().to_string()),
                error_line: failure
                    .param(ErrorParam::Line)
                    .and_then(|line| line.parse().ok()),
                uploaded_by: owner_id,
            };
            self.statements.record_failed(owner_id, &attempt).await?;
            return Err(failure);
        }
        let fingerprints = statement.fingerprints();
        let storage_key = self.storage.save(bytes).await?;
        let attempt = NewImport {
            bank_account_id,
            format: Some(format),
            file_name: file_name.to_string(),
            file_sha256,
            storage_key: Some(storage_key.clone()),
            status: ImportStatus::Completed,
            period_from: statement.period_from,
            period_to: statement.period_to,
            opening_balance_cents: None,
            closing_balance_cents: None,
            rows_total,
            error_code: None,
            error_line: None,
            uploaded_by: owner_id,
        };
        let movements: Vec<NewMovement> = statement
            .rows
            .into_iter()
            .zip(fingerprints)
            .map(|(row, fingerprint)| NewMovement { row, fingerprint })
            .collect();
        match self
            .statements
            .record_completed(owner_id, &attempt, &movements)
            .await
        {
            Ok(import) => Ok(ParsedImportOutcome {
                import_id: Some(import.id),
                rows_total,
                rows_inserted: import.rows_inserted,
                rows_duplicated: import.rows_duplicated,
            }),
            Err(failure) if failure.code == ErrorCode::StatementAlreadyImported => {
                // A concurrent import of the same bytes won the race.
                self.discard_file(&storage_key).await;
                Ok(ParsedImportOutcome {
                    import_id: None,
                    rows_total,
                    rows_inserted: 0,
                    rows_duplicated: rows_total,
                })
            }
            Err(failure) => {
                self.discard_file(&storage_key).await;
                Err(failure)
            }
        }
    }

    /// Decodes, detects, parses and validates. `detected` receives the
    /// format as soon as it is known, so a failed attempt can record it.
    async fn read(
        &self,
        file: &UploadedFile,
        requested: Option<StatementFormat>,
        detected: &mut Option<StatementFormat>,
    ) -> DomainResult<ParsedStatement> {
        let input = self.prepare_input(file).await?;
        let parser = self.parsers.select(&input, requested)?;
        *detected = Some(parser.format());
        let statement = parser.parse(&input)?;
        statement.validate()?;
        Ok(statement)
    }

    async fn prepare_input(&self, file: &UploadedFile) -> DomainResult<StatementInput> {
        let is_pdf = file.bytes.starts_with(PDF_MAGIC);
        let text = if is_pdf {
            self.pdf.extract(&file.bytes).await?
        } else {
            decode_text(&file.bytes)
        };
        Ok(StatementInput {
            file_name: file.file_name.clone(),
            text,
            is_pdf,
        })
    }

    async fn require_bank_account(&self, account_id: i64, id: i64) -> DomainResult<()> {
        if self.accounts.find(account_id, id).await?.is_some() {
            Ok(())
        } else {
            Err(ErrorCode::BankAccountNotFound.into())
        }
    }

    async fn discard_file(&self, stored_name: &str) {
        if let Err(failure) = self.storage.delete(stored_name).await {
            tracing::warn!(code = %failure.code, detail = ?failure.detail, "statement file left behind");
        }
    }
}

fn preview(
    statement: &ParsedStatement,
    fingerprints: &[String],
    existing: &std::collections::HashSet<String>,
) -> ImportPreview {
    let rows: Vec<PreviewRow> = statement
        .rows
        .iter()
        .zip(fingerprints)
        .map(|(row, fingerprint)| PreviewRow {
            row: row.clone(),
            is_duplicate: existing.contains(fingerprint),
        })
        .collect();
    let rows_duplicated = rows.iter().filter(|row| row.is_duplicate).count();
    ImportPreview {
        format: statement.format,
        period_from: statement.period_from,
        period_to: statement.period_to,
        opening_balance_cents: statement.opening_balance_cents,
        closing_balance_cents: statement.closing_balance_cents,
        rows_total: rows.len(),
        rows_new: rows.len() - rows_duplicated,
        rows_duplicated,
        total_credits_cents: statement.total_credits_cents(),
        total_debits_cents: statement.total_debits_cents(),
        rows,
    }
}
