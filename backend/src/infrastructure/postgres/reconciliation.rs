use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, Row, Transaction};

use crate::application::ports::{LinkCheck, ReconciliationRepository};
use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::invoice::{InvoiceDirection, InvoiceStatus};
use crate::domain::reconciliation::{InvoiceBankLink, LinkContext};

use super::errors::failure;
use super::invoices::apply_status;
use super::statements::map_movement;

/// A link with its movement and the currency of the movement's bank account;
/// the movement's `linked_invoice_id` is the link's own invoice.
macro_rules! link_query {
    ($tail:literal) => {
        concat!(
            "SELECT l.id AS link_id, l.linked_by, l.linked_at, a.currency_code AS account_currency, \
             m.id, m.bank_account_id, m.import_id, m.booked_on, m.reference, m.description, \
             m.amount_cents, m.balance_cents, m.bank_tx_code, m.line_no, m.reconciliation_status, \
             l.invoice_id AS linked_invoice_id, NULL::bigint AS linked_pocket_id \
             FROM invoice_bank_links l \
             JOIN bank_movements m ON m.id = l.bank_movement_id AND m.owner_id = l.owner_id \
             JOIN bank_accounts a ON a.id = m.bank_account_id AND a.owner_id = m.owner_id ",
            $tail
        )
    };
}

pub struct PgReconciliationRepository {
    pool: PgPool,
}

impl PgReconciliationRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_link(row: &PgRow) -> DomainResult<InvoiceBankLink> {
    let movement = map_movement(row)?;
    let linked_at: DateTime<Utc> = row.try_get("linked_at").map_err(failure)?;
    Ok(InvoiceBankLink {
        id: row.try_get("link_id").map_err(failure)?,
        invoice_id: movement.linked_invoice_id.unwrap_or_default(),
        linked_by: row.try_get("linked_by").map_err(failure)?,
        linked_at,
        account_currency: row.try_get("account_currency").map_err(failure)?,
        movement,
    })
}

async fn load_context(
    transaction: &mut Transaction<'_, Postgres>,
    owner_id: i64,
    invoice_id: i64,
    movement_id: i64,
) -> DomainResult<LinkContext> {
    // Invoice first, then movement: the same order as every other writer.
    let invoice = sqlx::query(
        "SELECT status, direction FROM invoices WHERE owner_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(owner_id)
    .bind(invoice_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(failure)?
    .ok_or(Failure::new(ErrorCode::InvoiceNotFound))?;
    let status: String = invoice.try_get("status").map_err(failure)?;
    let direction: String = invoice.try_get("direction").map_err(failure)?;
    let movement = sqlx::query(
        "SELECT m.id, m.bank_account_id, m.import_id, m.booked_on, m.reference, m.description, \
         m.amount_cents, m.balance_cents, m.bank_tx_code, m.line_no, m.reconciliation_status, \
         NULL::bigint AS linked_invoice_id, NULL::bigint AS linked_pocket_id, a.currency_code AS account_currency \
         FROM bank_movements m \
         JOIN bank_accounts a ON a.id = m.bank_account_id AND a.owner_id = m.owner_id \
         WHERE m.owner_id = $1 AND m.id = $2 FOR UPDATE OF m",
    )
    .bind(owner_id)
    .bind(movement_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(failure)?
    .ok_or(Failure::new(ErrorCode::BankMovementNotFound))?;
    let applied_cents = sqlx::query_scalar::<_, i64>(
        "SELECT COALESCE(SUM(abs(m.amount_cents)), 0)::bigint FROM invoice_bank_links l \
         JOIN bank_movements m ON m.id = l.bank_movement_id AND m.owner_id = l.owner_id \
         WHERE l.owner_id = $1 AND l.invoice_id = $2",
    )
    .bind(owner_id)
    .bind(invoice_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(failure)?;
    Ok(LinkContext {
        invoice_status: InvoiceStatus::parse(&status)?,
        invoice_direction: InvoiceDirection::parse(&direction)
            .ok_or_else(|| Failure::internal(format!("unknown invoice direction {direction}")))?,
        movement: map_movement(&movement)?,
        account_currency: movement.try_get("account_currency").map_err(failure)?,
        applied_cents,
    })
}

#[async_trait]
impl ReconciliationRepository for PgReconciliationRepository {
    async fn list_links(
        &self,
        owner_id: i64,
        invoice_id: i64,
    ) -> DomainResult<Vec<InvoiceBankLink>> {
        let rows = sqlx::query(link_query!(
            "WHERE l.owner_id = $1 AND l.invoice_id = $2 ORDER BY l.id"
        ))
        .bind(owner_id)
        .bind(invoice_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_link).collect()
    }

    async fn link(
        &self,
        owner_id: i64,
        linked_by: i64,
        invoice_id: i64,
        movement_id: i64,
        mark_paid: bool,
        check: &LinkCheck,
    ) -> DomainResult<InvoiceBankLink> {
        let mut transaction = self.pool.begin().await.map_err(failure)?;
        let context = load_context(&mut transaction, owner_id, invoice_id, movement_id).await?;
        check(&context)?;
        let link_id = sqlx::query_scalar::<_, i64>(
            "INSERT INTO invoice_bank_links (owner_id, invoice_id, bank_movement_id, linked_by) \
             VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(owner_id)
        .bind(invoice_id)
        .bind(movement_id)
        .bind(linked_by)
        .fetch_one(&mut *transaction)
        .await
        .map_err(failure)?;
        sqlx::query(
            "UPDATE bank_movements SET reconciliation_status = 'MATCHED' \
             WHERE owner_id = $1 AND id = $2",
        )
        .bind(owner_id)
        .bind(movement_id)
        .execute(&mut *transaction)
        .await
        .map_err(failure)?;
        if mark_paid {
            apply_status(
                &mut transaction,
                owner_id,
                invoice_id,
                InvoiceStatus::Paid,
                Some(InvoiceStatus::Pending),
            )
            .await?;
        }
        let row = sqlx::query(link_query!("WHERE l.id = $1"))
            .bind(link_id)
            .fetch_one(&mut *transaction)
            .await
            .map_err(failure)?;
        transaction.commit().await.map_err(failure)?;
        map_link(&row)
    }

    async fn unlink(&self, owner_id: i64, invoice_id: i64, movement_id: i64) -> DomainResult<()> {
        let mut transaction = self.pool.begin().await.map_err(failure)?;
        let removed = sqlx::query(
            "DELETE FROM invoice_bank_links \
             WHERE owner_id = $1 AND invoice_id = $2 AND bank_movement_id = $3",
        )
        .bind(owner_id)
        .bind(invoice_id)
        .bind(movement_id)
        .execute(&mut *transaction)
        .await
        .map_err(failure)?;
        if removed.rows_affected() == 0 {
            return Err(ErrorCode::ReconciliationLinkNotFound.into());
        }
        sqlx::query(
            "UPDATE bank_movements SET reconciliation_status = 'UNMATCHED' \
             WHERE owner_id = $1 AND id = $2",
        )
        .bind(owner_id)
        .bind(movement_id)
        .execute(&mut *transaction)
        .await
        .map_err(failure)?;
        transaction.commit().await.map_err(failure)?;
        Ok(())
    }
}
