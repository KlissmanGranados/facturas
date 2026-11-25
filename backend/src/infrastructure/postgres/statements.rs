use std::collections::HashSet;

use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::{DeletedImport, StatementRepository};
use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::statement::{
    AmountMatch, BankMovement, ImportStatus, MovementDirection, MovementFilter, NewImport,
    NewMovement, ReconciliationStatus, StatementFormat, StatementImport,
};

use super::errors::failure;

macro_rules! import_columns {
    () => {
        "id, bank_account_id, format, file_name, file_sha256, status, period_from, period_to, \
         opening_balance_cents, closing_balance_cents, rows_total, rows_inserted, rows_duplicated, \
         error_code, error_line, uploaded_by, uploaded_at"
    };
}

macro_rules! movement_columns {
    () => {
        "id, bank_account_id, import_id, booked_on, reference, description, amount_cents, \
         balance_cents, bank_tx_code, line_no, reconciliation_status, \
         (SELECT l.invoice_id FROM invoice_bank_links l WHERE l.bank_movement_id = bank_movements.id) \
         AS linked_invoice_id"
    };
}

const LIKE_ESCAPE: char = '\\';

pub struct PgStatementRepository {
    pool: PgPool,
}

impl PgStatementRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_import(row: &PgRow) -> DomainResult<StatementImport> {
    let format: Option<String> = row.try_get("format").map_err(failure)?;
    let status: String = row.try_get("status").map_err(failure)?;
    Ok(StatementImport {
        id: row.try_get("id").map_err(failure)?,
        bank_account_id: row.try_get("bank_account_id").map_err(failure)?,
        format: format.as_deref().and_then(StatementFormat::from_code),
        file_name: row.try_get("file_name").map_err(failure)?,
        file_sha256: row.try_get("file_sha256").map_err(failure)?,
        status: ImportStatus::from_code(&status)
            .ok_or_else(|| Failure::internal(format!("unknown import status {status}")))?,
        period_from: row.try_get("period_from").map_err(failure)?,
        period_to: row.try_get("period_to").map_err(failure)?,
        opening_balance_cents: row.try_get("opening_balance_cents").map_err(failure)?,
        closing_balance_cents: row.try_get("closing_balance_cents").map_err(failure)?,
        rows_total: row.try_get("rows_total").map_err(failure)?,
        rows_inserted: row.try_get("rows_inserted").map_err(failure)?,
        rows_duplicated: row.try_get("rows_duplicated").map_err(failure)?,
        error_code: row.try_get("error_code").map_err(failure)?,
        error_line: row.try_get("error_line").map_err(failure)?,
        uploaded_by: row.try_get("uploaded_by").map_err(failure)?,
        uploaded_at: row.try_get("uploaded_at").map_err(failure)?,
    })
}

pub(super) fn map_movement(row: &PgRow) -> DomainResult<BankMovement> {
    let status: String = row.try_get("reconciliation_status").map_err(failure)?;
    Ok(BankMovement {
        id: row.try_get("id").map_err(failure)?,
        bank_account_id: row.try_get("bank_account_id").map_err(failure)?,
        import_id: row.try_get("import_id").map_err(failure)?,
        booked_on: row.try_get("booked_on").map_err(failure)?,
        reference: row.try_get("reference").map_err(failure)?,
        description: row.try_get("description").map_err(failure)?,
        amount_cents: row.try_get("amount_cents").map_err(failure)?,
        balance_cents: row.try_get("balance_cents").map_err(failure)?,
        bank_tx_code: row.try_get("bank_tx_code").map_err(failure)?,
        line_no: row.try_get("line_no").map_err(failure)?,
        reconciliation_status: ReconciliationStatus::from_code(&status)
            .ok_or_else(|| Failure::internal(format!("unknown movement status {status}")))?,
        linked_invoice_id: row.try_get("linked_invoice_id").map_err(failure)?,
    })
}

fn like_escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '%' | '_' | LIKE_ESCAPE) {
            escaped.push(LIKE_ESCAPE);
        }
        escaped.push(c);
    }
    escaped
}

fn count_of(value: usize) -> DomainResult<i32> {
    i32::try_from(value).map_err(Failure::internal)
}

#[async_trait]
impl StatementRepository for PgStatementRepository {
    async fn completed_import_exists(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        file_sha256: &str,
    ) -> DomainResult<bool> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM statement_imports \
             WHERE owner_id = $1 AND bank_account_id = $2 AND file_sha256 = $3 AND status = 'COMPLETED')",
        )
        .bind(owner_id)
        .bind(bank_account_id)
        .bind(file_sha256)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)
    }

    async fn existing_fingerprints(
        &self,
        owner_id: i64,
        bank_account_id: i64,
        fingerprints: &[String],
    ) -> DomainResult<HashSet<String>> {
        let found = sqlx::query_scalar::<_, String>(
            "SELECT fingerprint FROM bank_movements \
             WHERE owner_id = $1 AND bank_account_id = $2 AND fingerprint = ANY($3)",
        )
        .bind(owner_id)
        .bind(bank_account_id)
        .bind(fingerprints)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        Ok(found.into_iter().collect())
    }

    async fn record_failed(
        &self,
        owner_id: i64,
        import: &NewImport,
    ) -> DomainResult<StatementImport> {
        let row = sqlx::query(concat!(
            "INSERT INTO statement_imports (owner_id, bank_account_id, format, file_name, file_sha256, \
             status, error_code, error_line, uploaded_by) \
             VALUES ($1, $2, $3, $4, $5, 'FAILED', $6, $7, $8) RETURNING ",
            import_columns!()
        ))
        .bind(owner_id)
        .bind(import.bank_account_id)
        .bind(import.format.map(StatementFormat::as_str))
        .bind(&import.file_name)
        .bind(&import.file_sha256)
        .bind(&import.error_code)
        .bind(import.error_line)
        .bind(import.uploaded_by)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_import(&row)
    }

    async fn record_completed(
        &self,
        owner_id: i64,
        import: &NewImport,
        movements: &[NewMovement],
    ) -> DomainResult<StatementImport> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        let import_id = sqlx::query_scalar::<_, i64>(
            "INSERT INTO statement_imports (owner_id, bank_account_id, format, file_name, file_sha256, \
             storage_key, status, period_from, period_to, opening_balance_cents, closing_balance_cents, \
             rows_total, uploaded_by) \
             VALUES ($1, $2, $3, $4, $5, $6, 'COMPLETED', $7, $8, $9, $10, $11, $12) RETURNING id",
        )
        .bind(owner_id)
        .bind(import.bank_account_id)
        .bind(import.format.map(StatementFormat::as_str))
        .bind(&import.file_name)
        .bind(&import.file_sha256)
        .bind(&import.storage_key)
        .bind(import.period_from)
        .bind(import.period_to)
        .bind(import.opening_balance_cents)
        .bind(import.closing_balance_cents)
        .bind(import.rows_total)
        .bind(import.uploaded_by)
        .fetch_one(&mut *tx)
        .await
        .map_err(failure)?;
        let inserted = sqlx::query(
            "INSERT INTO bank_movements (owner_id, bank_account_id, import_id, booked_on, reference, \
             description, amount_cents, balance_cents, bank_tx_code, line_no, raw_line, fingerprint) \
             SELECT $1, $2, $3, booked_on, reference, description, amount_cents, balance_cents, \
                    bank_tx_code, line_no, raw_line, fingerprint \
             FROM UNNEST($4::date[], $5::text[], $6::text[], $7::bigint[], $8::bigint[], $9::text[], \
                         $10::int[], $11::text[], $12::text[]) \
                  AS m(booked_on, reference, description, amount_cents, balance_cents, bank_tx_code, \
                       line_no, raw_line, fingerprint) \
             ON CONFLICT (bank_account_id, fingerprint) DO NOTHING",
        )
        .bind(owner_id)
        .bind(import.bank_account_id)
        .bind(import_id)
        .bind(movements.iter().map(|m| m.row.booked_on).collect::<Vec<_>>())
        .bind(
            movements
                .iter()
                .map(|m| m.row.reference.clone())
                .collect::<Vec<_>>(),
        )
        .bind(
            movements
                .iter()
                .map(|m| m.row.description.clone())
                .collect::<Vec<_>>(),
        )
        .bind(movements.iter().map(|m| m.row.amount_cents).collect::<Vec<_>>())
        .bind(movements.iter().map(|m| m.row.balance_cents).collect::<Vec<_>>())
        .bind(
            movements
                .iter()
                .map(|m| m.row.bank_tx_code.clone())
                .collect::<Vec<_>>(),
        )
        .bind(
            movements
                .iter()
                .map(|m| i32::try_from(m.row.line_no).unwrap_or(i32::MAX))
                .collect::<Vec<_>>(),
        )
        .bind(
            movements
                .iter()
                .map(|m| m.row.raw_line.clone())
                .collect::<Vec<_>>(),
        )
        .bind(
            movements
                .iter()
                .map(|m| m.fingerprint.clone())
                .collect::<Vec<_>>(),
        )
        .execute(&mut *tx)
        .await
        .map_err(failure)?
        .rows_affected();
        let inserted = count_of(usize::try_from(inserted).map_err(Failure::internal)?)?;
        let duplicated = count_of(movements.len())? - inserted;
        let row = sqlx::query(concat!(
            "UPDATE statement_imports SET rows_inserted = $2, rows_duplicated = $3 \
             WHERE id = $1 RETURNING ",
            import_columns!()
        ))
        .bind(import_id)
        .bind(inserted)
        .bind(duplicated)
        .fetch_one(&mut *tx)
        .await
        .map_err(failure)?;
        tx.commit().await.map_err(failure)?;
        map_import(&row)
    }

    async fn list_imports(
        &self,
        owner_id: i64,
        bank_account_id: i64,
    ) -> DomainResult<Vec<StatementImport>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            import_columns!(),
            " FROM statement_imports WHERE owner_id = $1 AND bank_account_id = $2 \
             ORDER BY uploaded_at DESC, id DESC"
        ))
        .bind(owner_id)
        .bind(bank_account_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_import).collect()
    }

    async fn find_import(&self, owner_id: i64, id: i64) -> DomainResult<Option<StatementImport>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            import_columns!(),
            " FROM statement_imports WHERE owner_id = $1 AND id = $2"
        ))
        .bind(owner_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_import).transpose()
    }

    async fn delete_import(&self, owner_id: i64, id: i64) -> DomainResult<Option<DeletedImport>> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        let found = sqlx::query_scalar::<_, Option<String>>(
            "SELECT storage_key FROM statement_imports WHERE owner_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(owner_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failure)?;
        let Some(storage_key) = found else {
            return Ok(None);
        };
        // Locked so a reconciliation cannot slip in between the check and the delete.
        let statuses = sqlx::query_scalar::<_, String>(
            "SELECT reconciliation_status FROM bank_movements \
             WHERE owner_id = $1 AND import_id = $2 FOR UPDATE",
        )
        .bind(owner_id)
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(failure)?;
        let matched = statuses
            .iter()
            .filter(|status| status.as_str() == ReconciliationStatus::Matched.as_str())
            .count();
        if matched > 0 {
            return Err(Failure::new(ErrorCode::StatementHasMatchedMovements)
                .with(ErrorParam::Count, matched));
        }
        sqlx::query("DELETE FROM statement_imports WHERE owner_id = $1 AND id = $2")
            .bind(owner_id)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        tx.commit().await.map_err(failure)?;
        Ok(Some(DeletedImport { storage_key }))
    }

    async fn list_movements(
        &self,
        owner_id: i64,
        filter: &MovementFilter,
    ) -> DomainResult<Vec<BankMovement>> {
        let (signed, absolute) = match filter.amount {
            Some(AmountMatch::Signed(cents)) => (Some(cents), None),
            Some(AmountMatch::Absolute(cents)) => (None, Some(cents)),
            None => (None, None),
        };
        let direction = filter.direction.map(|direction| match direction {
            MovementDirection::Credit => "credit",
            MovementDirection::Debit => "debit",
        });
        let rows = sqlx::query(concat!(
            "SELECT ",
            movement_columns!(),
            " FROM bank_movements WHERE owner_id = $1 \
             AND ($2::text IS NULL OR reconciliation_status = $2) \
             AND ($3::text IS NULL OR (CASE WHEN $3 = 'credit' THEN amount_cents >= 0 ELSE amount_cents < 0 END)) \
             AND ($4::text IS NULL OR reference LIKE $4 || '%' ESCAPE '\\' \
                  OR reference LIKE '%' || $4 ESCAPE '\\' \
                  OR description ILIKE '%' || $4 || '%' ESCAPE '\\') \
             AND ($5::bigint IS NULL OR amount_cents = $5) \
             AND ($6::bigint IS NULL OR abs(amount_cents) = $6) \
             AND ($7::date IS NULL OR booked_on >= $7) \
             AND ($8::date IS NULL OR booked_on <= $8) \
             AND ($9::bigint IS NULL OR bank_account_id = $9) \
             ORDER BY booked_on DESC, import_id DESC, line_no DESC, id DESC \
             LIMIT $10 OFFSET $11"
        ))
        .bind(owner_id)
        .bind(filter.status.map(ReconciliationStatus::as_str))
        .bind(direction)
        .bind(filter.text.as_deref().map(like_escape))
        .bind(signed)
        .bind(absolute)
        .bind(filter.from)
        .bind(filter.to)
        .bind(filter.bank_account_id)
        .bind(filter.limit)
        .bind(filter.offset)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_movement).collect()
    }

    async fn find_movement(&self, owner_id: i64, id: i64) -> DomainResult<Option<BankMovement>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            movement_columns!(),
            " FROM bank_movements WHERE owner_id = $1 AND id = $2"
        ))
        .bind(owner_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_movement).transpose()
    }

    async fn set_movement_status(
        &self,
        owner_id: i64,
        id: i64,
        status: ReconciliationStatus,
    ) -> DomainResult<Option<BankMovement>> {
        let row = sqlx::query(concat!(
            "UPDATE bank_movements SET reconciliation_status = $3 \
             WHERE owner_id = $1 AND id = $2 AND reconciliation_status <> 'MATCHED' RETURNING ",
            movement_columns!()
        ))
        .bind(owner_id)
        .bind(id)
        .bind(status.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_movement).transpose()
    }
}
