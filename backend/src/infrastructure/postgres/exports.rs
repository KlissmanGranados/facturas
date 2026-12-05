use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::ExportRepository;
use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::export::{Export, ExportKind, ExportState, MAX_EXPORT_ATTEMPTS, NewExport};
use crate::domain::invoice::InvoiceDirection;
use crate::domain::statement::MovementFilter;

use super::errors::failure;

/// Concurrent identical requests can both miss the in-flight row on the
/// first try (`ON CONFLICT DO NOTHING` plus a snapshot that predates the
/// winner); one more round always sees it.
const ENQUEUE_ROUNDS: usize = 3;

macro_rules! columns {
    () => {
        "id, owner_id, requested_by, kind, direction, state, invoice_ids, movement_ids, movement_filter, \
         record_count, file_name, stamp, size_bytes, error_code, attempts, created_at, finished_at"
    };
}

pub struct PgExportRepository {
    pool: PgPool,
}

impl PgExportRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_export(row: &PgRow) -> DomainResult<Export> {
    let state: String = row.try_get("state").map_err(failure)?;
    let kind: String = row.try_get("kind").map_err(failure)?;
    let movement_filter: Option<String> = row.try_get("movement_filter").map_err(failure)?;
    Ok(Export {
        id: row.try_get("id").map_err(failure)?,
        owner_id: row.try_get("owner_id").map_err(failure)?,
        requested_by: row.try_get("requested_by").map_err(failure)?,
        kind: ExportKind::parse(&kind)
            .ok_or_else(|| Failure::internal(format!("unknown export kind {kind}")))?,
        direction: {
            let direction: String = row.try_get("direction").map_err(failure)?;
            InvoiceDirection::parse(&direction)
                .ok_or_else(|| Failure::internal(format!("unknown export direction {direction}")))?
        },
        state: ExportState::parse(&state)
            .ok_or_else(|| Failure::internal(format!("unknown export state {state}")))?,
        invoice_ids: row.try_get("invoice_ids").map_err(failure)?,
        movement_ids: row.try_get("movement_ids").map_err(failure)?,
        movement_filter: movement_filter
            .map(|encoded| {
                serde_json::from_str::<MovementFilter>(&encoded)
                    .map_err(|error| Failure::internal(error.to_string()))
            })
            .transpose()?,
        record_count: row.try_get("record_count").map_err(failure)?,
        file_name: row.try_get("file_name").map_err(failure)?,
        stamp: row.try_get("stamp").map_err(failure)?,
        size_bytes: row.try_get("size_bytes").map_err(failure)?,
        error_code: row.try_get("error_code").map_err(failure)?,
        attempts: row.try_get("attempts").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
        finished_at: row.try_get("finished_at").map_err(failure)?,
    })
}

#[async_trait]
impl ExportRepository for PgExportRepository {
    async fn enqueue(&self, request: &NewExport) -> DomainResult<Export> {
        let movement_filter = request
            .movement_filter
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| Failure::internal(error.to_string()))?;
        for _ in 0..ENQUEUE_ROUNDS {
            let row = sqlx::query(concat!(
                "WITH inserted AS (",
                "INSERT INTO invoice_exports (owner_id, requested_by, kind, invoice_ids, movement_ids, movement_filter, record_count, dedupe_key, file_name, stamp, direction) ",
                "VALUES ($1, $2, $3, $4, $5, $6, CASE WHEN $3 = 'movement_csv' THEN cardinality($5) ELSE cardinality($4) END, md5($7), $8, $9, $10) ",
                "ON CONFLICT (owner_id, requested_by, dedupe_key) WHERE state IN ('queued', 'running') ",
                "DO NOTHING RETURNING ",
                columns!(),
                ") SELECT ",
                columns!(),
                " FROM inserted UNION ALL SELECT ",
                columns!(),
                " FROM invoice_exports WHERE owner_id = $1 AND requested_by = $2 ",
                "AND dedupe_key = md5($7) AND state IN ('queued', 'running') ",
                "AND NOT EXISTS (SELECT 1 FROM inserted) LIMIT 1"
            ))
            .bind(request.owner_id)
            .bind(request.requested_by)
            .bind(request.kind.as_str())
            .bind(&request.invoice_ids)
            .bind(&request.movement_ids)
            .bind(&movement_filter)
            .bind(&request.dedupe_key)
            .bind(&request.file_name)
            .bind(request.stamp)
            .bind(request.direction.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(failure)?;
            if let Some(row) = row {
                return map_export(&row);
            }
        }
        Err(Failure::internal("export enqueue kept racing"))
    }

    async fn list(&self, owner_id: i64, requested_by: i64) -> DomainResult<Vec<Export>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM invoice_exports WHERE owner_id = $1 AND requested_by = $2 ",
            "ORDER BY created_at DESC, id DESC"
        ))
        .bind(owner_id)
        .bind(requested_by)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_export).collect()
    }

    async fn find(
        &self,
        owner_id: i64,
        requested_by: i64,
        id: i64,
    ) -> DomainResult<Option<Export>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM invoice_exports WHERE owner_id = $1 AND requested_by = $2 AND id = $3"
        ))
        .bind(owner_id)
        .bind(requested_by)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_export).transpose()
    }

    async fn delete(&self, owner_id: i64, requested_by: i64, id: i64) -> DomainResult<bool> {
        let deleted = sqlx::query(
            "DELETE FROM invoice_exports WHERE owner_id = $1 AND requested_by = $2 AND id = $3",
        )
        .bind(owner_id)
        .bind(requested_by)
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(deleted.rows_affected() > 0)
    }

    async fn claim(&self, lease_seconds: i64) -> DomainResult<Option<Export>> {
        sqlx::query(
            "UPDATE invoice_exports SET state = 'failed', error_code = $1, finished_at = now(), \
             locked_until = NULL WHERE state = 'running' AND locked_until < now() AND attempts >= $2",
        )
        .bind(ErrorCode::ExportAttemptsExhausted.as_str())
        .bind(MAX_EXPORT_ATTEMPTS)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        let lease = f64::from(i32::try_from(lease_seconds).map_err(Failure::internal)?);
        let row = sqlx::query(concat!(
            "UPDATE invoice_exports SET state = 'running', attempts = attempts + 1, ",
            "locked_until = now() + make_interval(secs => $1) ",
            "WHERE id = (SELECT id FROM invoice_exports ",
            "WHERE state = 'queued' OR (state = 'running' AND locked_until < now()) ",
            "ORDER BY id FOR UPDATE SKIP LOCKED LIMIT 1) RETURNING ",
            columns!()
        ))
        .bind(lease)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_export).transpose()
    }

    async fn complete(
        &self,
        id: i64,
        attempt: i32,
        size_bytes: i64,
        record_count: i64,
    ) -> DomainResult<bool> {
        let updated = sqlx::query(
            "UPDATE invoice_exports SET state = 'finished', size_bytes = $3, record_count = $4, error_code = NULL, \
             finished_at = now(), locked_until = NULL \
             WHERE id = $1 AND state = 'running' AND attempts = $2",
        )
        .bind(id)
        .bind(attempt)
        .bind(size_bytes)
        .bind(record_count)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn fail(
        &self,
        id: i64,
        attempt: i32,
        code: ErrorCode,
        retry: bool,
    ) -> DomainResult<bool> {
        let updated = sqlx::query(
            "UPDATE invoice_exports SET \
             state = CASE WHEN $4 AND attempts < $5 THEN 'queued' ELSE 'failed' END, \
             finished_at = CASE WHEN $4 AND attempts < $5 THEN NULL ELSE now() END, \
             error_code = $3, locked_until = NULL \
             WHERE id = $1 AND state = 'running' AND attempts = $2",
        )
        .bind(id)
        .bind(attempt)
        .bind(code.as_str())
        .bind(retry)
        .bind(MAX_EXPORT_ATTEMPTS)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn expire(&self, finished_before: DateTime<Utc>) -> DomainResult<Vec<i64>> {
        sqlx::query_scalar::<_, i64>(
            "UPDATE invoice_exports SET state = 'expired' \
             WHERE state = 'finished' AND finished_at < $1 RETURNING id",
        )
        .bind(finished_before)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)
    }
}
