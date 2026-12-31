use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, Row, Transaction};

use crate::application::ports::{PocketAttachmentRepository, PocketRepository};
use crate::domain::attachment::NewAttachment;
use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::pocket::{
    BackingBankMovement, BankCandidate, Pocket, PocketAttachment, PocketDraft, PocketMovement,
    PocketMovementDraft, StoredPocketAttachment, check_amount, check_balance, check_free,
};
use crate::domain::statement::ReconciliationStatus;

use super::errors::failure;

pub struct PgPocketRepository {
    pool: PgPool,
}

impl PgPocketRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

macro_rules! pocket_query {
    ($tail:literal) => {
        concat!(
            "SELECT p.id, p.name, p.description, p.currency_code, p.created_at, \
             count(m.id) AS movement_count, \
             COALESCE(SUM(m.balance_change_cents) FILTER (WHERE m.balance_change_cents > 0), 0)::bigint AS deposited_cents, \
             COALESCE(-SUM(m.balance_change_cents) FILTER (WHERE m.balance_change_cents < 0), 0)::bigint AS withdrawn_cents, \
             COALESCE(SUM(m.fee_cents), 0)::bigint AS fees_cents \
             FROM pockets p \
             LEFT JOIN pocket_movements m ON m.pocket_id = p.id AND m.owner_id = p.owner_id ",
            $tail
        )
    };
}

macro_rules! movement_query {
    ($tail:literal) => {
        concat!(
            "SELECT m.id, m.pocket_id, m.booked_on, m.description, m.amount_cents, m.fee_cents, \
             m.balance_change_cents, m.created_by, m.created_at, m.bank_movement_id, b.booked_on AS bank_booked_on, \
             b.reference AS bank_reference, b.description AS bank_description, \
             b.amount_cents AS bank_amount_cents, a.alias AS account_alias, \
             a.currency_code AS account_currency, \
             (SELECT count(*) FROM pocket_movement_attachments f \
              WHERE f.pocket_movement_id = m.id) AS attachment_count \
             FROM pocket_movements m \
             LEFT JOIN bank_movements b ON b.id = m.bank_movement_id AND b.owner_id = m.owner_id \
             LEFT JOIN bank_accounts a ON a.id = b.bank_account_id AND a.owner_id = b.owner_id ",
            $tail
        )
    };
}

fn map_pocket(row: &PgRow) -> DomainResult<Pocket> {
    Ok(Pocket {
        id: row.try_get("id").map_err(failure)?,
        name: row.try_get("name").map_err(failure)?,
        description: row.try_get("description").map_err(failure)?,
        currency_code: row.try_get("currency_code").map_err(failure)?,
        movement_count: row.try_get("movement_count").map_err(failure)?,
        deposited_cents: row.try_get("deposited_cents").map_err(failure)?,
        withdrawn_cents: row.try_get("withdrawn_cents").map_err(failure)?,
        fees_cents: row.try_get("fees_cents").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
    })
}

fn map_movement(row: &PgRow) -> DomainResult<PocketMovement> {
    let bank_movement_id: Option<i64> = row.try_get("bank_movement_id").map_err(failure)?;
    let bank_movement = match bank_movement_id {
        None => None,
        Some(id) => Some(BackingBankMovement {
            id,
            booked_on: row.try_get("bank_booked_on").map_err(failure)?,
            reference: row.try_get("bank_reference").map_err(failure)?,
            description: row.try_get("bank_description").map_err(failure)?,
            amount_cents: row.try_get("bank_amount_cents").map_err(failure)?,
            account_alias: row.try_get("account_alias").map_err(failure)?,
            account_currency: row.try_get("account_currency").map_err(failure)?,
        }),
    };
    Ok(PocketMovement {
        id: row.try_get("id").map_err(failure)?,
        pocket_id: row.try_get("pocket_id").map_err(failure)?,
        booked_on: row.try_get("booked_on").map_err(failure)?,
        description: row.try_get("description").map_err(failure)?,
        amount_cents: row.try_get("amount_cents").map_err(failure)?,
        fee_cents: row.try_get("fee_cents").map_err(failure)?,
        balance_change_cents: row.try_get("balance_change_cents").map_err(failure)?,
        bank_movement,
        attachment_count: row.try_get("attachment_count").map_err(failure)?,
        created_by: row.try_get("created_by").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
    })
}

/// Locks the pocket and returns its currency. Every writer takes this lock
/// first and the bank movements after it, so balances are checked against
/// settled rows.
async fn lock_pocket(
    transaction: &mut Transaction<'_, Postgres>,
    owner_id: i64,
    pocket_id: i64,
) -> DomainResult<String> {
    sqlx::query_scalar(
        "SELECT currency_code FROM pockets WHERE owner_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(owner_id)
    .bind(pocket_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(failure)?
    .ok_or(Failure::new(ErrorCode::PocketNotFound))
}

#[derive(sqlx::FromRow)]
struct StoredMovement {
    amount_cents: i64,
    fee_cents: i64,
    balance_change_cents: i64,
    bank_movement_id: Option<i64>,
}

/// Figures and bank movement of a stored movement; read under the pocket lock.
async fn stored_movement(
    transaction: &mut Transaction<'_, Postgres>,
    owner_id: i64,
    pocket_id: i64,
    id: i64,
) -> DomainResult<StoredMovement> {
    sqlx::query_as(
        "SELECT amount_cents, fee_cents, balance_change_cents, bank_movement_id \
         FROM pocket_movements \
         WHERE owner_id = $1 AND pocket_id = $2 AND id = $3 FOR UPDATE",
    )
    .bind(owner_id)
    .bind(pocket_id)
    .bind(id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(failure)?
    .ok_or(Failure::new(ErrorCode::PocketMovementNotFound))
}

async fn balance(
    transaction: &mut Transaction<'_, Postgres>,
    owner_id: i64,
    pocket_id: i64,
) -> DomainResult<i64> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(balance_change_cents), 0)::bigint FROM pocket_movements \
         WHERE owner_id = $1 AND pocket_id = $2",
    )
    .bind(owner_id)
    .bind(pocket_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(failure)
}

/// Locks the bank movement and applies the link rules. `keeps_link` skips
/// the "is it free" rule: the movement is already the one behind this row.
async fn check_bank_movement(
    transaction: &mut Transaction<'_, Postgres>,
    owner_id: i64,
    bank_movement_id: i64,
    pocket_currency: &str,
    draft: &PocketMovementDraft,
    keeps_link: bool,
) -> DomainResult<()> {
    let row = sqlx::query(
        "SELECT m.reconciliation_status, m.amount_cents, a.currency_code \
         FROM bank_movements m \
         JOIN bank_accounts a ON a.id = m.bank_account_id AND a.owner_id = m.owner_id \
         WHERE m.owner_id = $1 AND m.id = $2 FOR UPDATE OF m",
    )
    .bind(owner_id)
    .bind(bank_movement_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(failure)?
    .ok_or(Failure::new(ErrorCode::BankMovementNotFound))?;
    let status: String = row.try_get("reconciliation_status").map_err(failure)?;
    let candidate = BankCandidate {
        reconciliation_status: ReconciliationStatus::from_code(&status)
            .ok_or_else(|| Failure::internal(format!("unknown reconciliation status {status}")))?,
        amount_cents: row.try_get("amount_cents").map_err(failure)?,
        account_currency: row.try_get("currency_code").map_err(failure)?,
    };
    if !keeps_link {
        check_free(&candidate)?;
    }
    if !draft.confirm_amount_mismatch {
        check_amount(
            &candidate,
            pocket_currency,
            draft.amount_cents,
            draft.fee_cents,
        )?;
    }
    Ok(())
}

async fn set_status(
    transaction: &mut Transaction<'_, Postgres>,
    owner_id: i64,
    bank_movement_id: i64,
    status: ReconciliationStatus,
) -> DomainResult<()> {
    sqlx::query(
        "UPDATE bank_movements SET reconciliation_status = $3 WHERE owner_id = $1 AND id = $2",
    )
    .bind(owner_id)
    .bind(bank_movement_id)
    .bind(status.as_str())
    .execute(&mut **transaction)
    .await
    .map_err(failure)?;
    Ok(())
}

async fn read_movement(
    transaction: &mut Transaction<'_, Postgres>,
    id: i64,
) -> DomainResult<PocketMovement> {
    let row = sqlx::query(movement_query!("WHERE m.id = $1"))
        .bind(id)
        .fetch_one(&mut **transaction)
        .await
        .map_err(failure)?;
    map_movement(&row)
}

#[async_trait]
impl PocketRepository for PgPocketRepository {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<Pocket>> {
        let rows = sqlx::query(pocket_query!(
            "WHERE p.owner_id = $1 GROUP BY p.id ORDER BY lower(p.name), p.id"
        ))
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_pocket).collect()
    }

    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<Pocket>> {
        let row = sqlx::query(pocket_query!(
            "WHERE p.owner_id = $1 AND p.id = $2 GROUP BY p.id"
        ))
        .bind(owner_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_pocket).transpose()
    }

    async fn create(&self, owner_id: i64, draft: &PocketDraft) -> DomainResult<Pocket> {
        let row = sqlx::query(
            "INSERT INTO pockets (owner_id, name, description, currency_code) \
             VALUES ($1, $2, $3, $4) \
             RETURNING id, name, description, currency_code, created_at, \
             0::bigint AS movement_count, 0::bigint AS deposited_cents, \
             0::bigint AS withdrawn_cents, 0::bigint AS fees_cents",
        )
        .bind(owner_id)
        .bind(&draft.name)
        .bind(&draft.description)
        .bind(&draft.currency_code)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_pocket(&row)
    }

    async fn update(&self, owner_id: i64, id: i64, draft: &PocketDraft) -> DomainResult<Pocket> {
        let mut transaction = self.pool.begin().await.map_err(failure)?;
        let currency = lock_pocket(&mut transaction, owner_id, id).await?;
        if currency != draft.currency_code {
            let used: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pocket_movements WHERE owner_id = $1 AND pocket_id = $2)",
            )
            .bind(owner_id)
            .bind(id)
            .fetch_one(&mut *transaction)
            .await
            .map_err(failure)?;
            if used {
                return Err(ErrorCode::PocketCurrencyLocked.into());
            }
        }
        sqlx::query(
            "UPDATE pockets SET name = $3, description = $4, currency_code = $5 \
             WHERE owner_id = $1 AND id = $2",
        )
        .bind(owner_id)
        .bind(id)
        .bind(&draft.name)
        .bind(&draft.description)
        .bind(&draft.currency_code)
        .execute(&mut *transaction)
        .await
        .map_err(failure)?;
        let row = sqlx::query(pocket_query!(
            "WHERE p.owner_id = $1 AND p.id = $2 GROUP BY p.id"
        ))
        .bind(owner_id)
        .bind(id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(failure)?;
        transaction.commit().await.map_err(failure)?;
        map_pocket(&row)
    }

    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        let deleted = sqlx::query("DELETE FROM pockets WHERE owner_id = $1 AND id = $2")
            .bind(owner_id)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(failure)?;
        Ok(deleted.rows_affected() > 0)
    }

    async fn list_movements(
        &self,
        owner_id: i64,
        pocket_id: i64,
        limit: i64,
        offset: i64,
    ) -> DomainResult<Vec<PocketMovement>> {
        let rows = sqlx::query(movement_query!(
            "WHERE m.owner_id = $1 AND m.pocket_id = $2 \
             ORDER BY m.booked_on DESC, m.id DESC LIMIT $3 OFFSET $4"
        ))
        .bind(owner_id)
        .bind(pocket_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_movement).collect()
    }

    async fn create_movement(
        &self,
        owner_id: i64,
        created_by: i64,
        pocket_id: i64,
        draft: &PocketMovementDraft,
    ) -> DomainResult<PocketMovement> {
        let mut transaction = self.pool.begin().await.map_err(failure)?;
        let currency = lock_pocket(&mut transaction, owner_id, pocket_id).await?;
        let available = balance(&mut transaction, owner_id, pocket_id).await?;
        check_balance(available, draft.balance_change_cents())?;
        if let Some(bank_id) = draft.bank_movement_id {
            check_bank_movement(&mut transaction, owner_id, bank_id, &currency, draft, false)
                .await?;
            set_status(
                &mut transaction,
                owner_id,
                bank_id,
                ReconciliationStatus::Matched,
            )
            .await?;
        }
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO pocket_movements \
             (owner_id, pocket_id, booked_on, description, amount_cents, bank_movement_id, \
             created_by, fee_cents) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
        )
        .bind(owner_id)
        .bind(pocket_id)
        .bind(draft.booked_on)
        .bind(&draft.description)
        .bind(draft.amount_cents)
        .bind(draft.bank_movement_id)
        .bind(created_by)
        .bind(draft.fee_cents)
        .fetch_one(&mut *transaction)
        .await
        .map_err(failure)?;
        let movement = read_movement(&mut transaction, id).await?;
        transaction.commit().await.map_err(failure)?;
        Ok(movement)
    }

    async fn update_movement(
        &self,
        owner_id: i64,
        pocket_id: i64,
        id: i64,
        draft: &PocketMovementDraft,
    ) -> DomainResult<PocketMovement> {
        let mut transaction = self.pool.begin().await.map_err(failure)?;
        let currency = lock_pocket(&mut transaction, owner_id, pocket_id).await?;
        let stored = stored_movement(&mut transaction, owner_id, pocket_id, id).await?;
        let bank_id = stored.bank_movement_id;
        let available =
            balance(&mut transaction, owner_id, pocket_id).await? - stored.balance_change_cents;
        check_balance(available, draft.balance_change_cents())?;
        let relinked = draft.bank_movement_id != bank_id;
        if relinked {
            // Both rows in id order, so two edits that swap their bank
            // movements wait for each other instead of deadlocking.
            let ids: Vec<i64> = [bank_id, draft.bank_movement_id]
                .into_iter()
                .flatten()
                .collect();
            sqlx::query(
                "SELECT id FROM bank_movements WHERE owner_id = $1 AND id = ANY($2) \
                 ORDER BY id FOR UPDATE",
            )
            .bind(owner_id)
            .bind(&ids)
            .fetch_all(&mut *transaction)
            .await
            .map_err(failure)?;
        }
        // An untouched link, amount and fee were already accepted: editing the
        // date or the text does not ask for the confirmation again.
        if let Some(next) = draft.bank_movement_id
            && (relinked
                || draft.amount_cents != stored.amount_cents
                || draft.fee_cents != stored.fee_cents)
        {
            check_bank_movement(
                &mut transaction,
                owner_id,
                next,
                &currency,
                draft,
                !relinked,
            )
            .await?;
        }
        sqlx::query(
            "UPDATE pocket_movements SET booked_on = $3, description = $4, amount_cents = $5, \
             bank_movement_id = $6, fee_cents = $7 WHERE owner_id = $1 AND id = $2",
        )
        .bind(owner_id)
        .bind(id)
        .bind(draft.booked_on)
        .bind(&draft.description)
        .bind(draft.amount_cents)
        .bind(draft.bank_movement_id)
        .bind(draft.fee_cents)
        .execute(&mut *transaction)
        .await
        .map_err(failure)?;
        if relinked {
            if let Some(previous) = bank_id {
                set_status(
                    &mut transaction,
                    owner_id,
                    previous,
                    ReconciliationStatus::Unmatched,
                )
                .await?;
            }
            if let Some(next) = draft.bank_movement_id {
                set_status(
                    &mut transaction,
                    owner_id,
                    next,
                    ReconciliationStatus::Matched,
                )
                .await?;
            }
        }
        let movement = read_movement(&mut transaction, id).await?;
        transaction.commit().await.map_err(failure)?;
        Ok(movement)
    }

    async fn delete_movement(
        &self,
        owner_id: i64,
        pocket_id: i64,
        id: i64,
    ) -> DomainResult<Vec<String>> {
        let mut transaction = self.pool.begin().await.map_err(failure)?;
        lock_pocket(&mut transaction, owner_id, pocket_id).await?;
        let stored = stored_movement(&mut transaction, owner_id, pocket_id, id).await?;
        let bank_id = stored.bank_movement_id;
        let available = balance(&mut transaction, owner_id, pocket_id).await?;
        check_balance(available, -stored.balance_change_cents)?;
        let files: Vec<String> = sqlx::query_scalar(
            "DELETE FROM pocket_movement_attachments \
             WHERE owner_id = $1 AND pocket_movement_id = $2 RETURNING stored_name",
        )
        .bind(owner_id)
        .bind(id)
        .fetch_all(&mut *transaction)
        .await
        .map_err(failure)?;
        sqlx::query("DELETE FROM pocket_movements WHERE owner_id = $1 AND id = $2")
            .bind(owner_id)
            .bind(id)
            .execute(&mut *transaction)
            .await
            .map_err(failure)?;
        if let Some(bank_id) = bank_id {
            set_status(
                &mut transaction,
                owner_id,
                bank_id,
                ReconciliationStatus::Unmatched,
            )
            .await?;
        }
        transaction.commit().await.map_err(failure)?;
        Ok(files)
    }
}

fn map_attachment(row: &PgRow) -> DomainResult<PocketAttachment> {
    Ok(PocketAttachment {
        id: row.try_get("id").map_err(failure)?,
        movement_id: row.try_get("pocket_movement_id").map_err(failure)?,
        file_name: row.try_get("file_name").map_err(failure)?,
        content_type: row.try_get("content_type").map_err(failure)?,
        size_bytes: row.try_get("size_bytes").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
    })
}

#[async_trait]
impl PocketAttachmentRepository for PgPocketRepository {
    async fn movement_exists(
        &self,
        owner_id: i64,
        (pocket_id, movement_id): (i64, i64),
    ) -> DomainResult<bool> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pocket_movements \
             WHERE owner_id = $1 AND pocket_id = $2 AND id = $3)",
        )
        .bind(owner_id)
        .bind(pocket_id)
        .bind(movement_id)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)
    }

    async fn list(
        &self,
        owner_id: i64,
        (pocket_id, movement_id): (i64, i64),
    ) -> DomainResult<Vec<PocketAttachment>> {
        let rows = sqlx::query(
            "SELECT f.id, f.pocket_movement_id, f.file_name, f.content_type, f.size_bytes, f.created_at \
             FROM pocket_movement_attachments f \
             JOIN pocket_movements m ON m.id = f.pocket_movement_id AND m.owner_id = f.owner_id \
             WHERE m.owner_id = $1 AND m.pocket_id = $2 AND m.id = $3 ORDER BY f.id",
        )
        .bind(owner_id)
        .bind(pocket_id)
        .bind(movement_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_attachment).collect()
    }

    async fn find(
        &self,
        owner_id: i64,
        (pocket_id, movement_id): (i64, i64),
        id: i64,
    ) -> DomainResult<Option<StoredPocketAttachment>> {
        let row = sqlx::query(
            "SELECT f.id, f.pocket_movement_id, f.file_name, f.content_type, f.size_bytes, \
             f.created_at, f.stored_name \
             FROM pocket_movement_attachments f \
             JOIN pocket_movements m ON m.id = f.pocket_movement_id AND m.owner_id = f.owner_id \
             WHERE m.owner_id = $1 AND m.pocket_id = $2 AND m.id = $3 AND f.id = $4",
        )
        .bind(owner_id)
        .bind(pocket_id)
        .bind(movement_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref()
            .map(|row| {
                Ok(StoredPocketAttachment {
                    attachment: map_attachment(row)?,
                    stored_name: row.try_get("stored_name").map_err(failure)?,
                })
            })
            .transpose()
    }

    async fn create(
        &self,
        owner_id: i64,
        (pocket_id, movement_id): (i64, i64),
        attachment: &NewAttachment,
    ) -> DomainResult<PocketAttachment> {
        // FOR KEY SHARE: a movement deleted meanwhile takes this row with it
        // or is not found here; the file never ends up without an owner.
        let row = sqlx::query(
            "WITH movement AS (SELECT id, owner_id FROM pocket_movements \
                               WHERE owner_id = $1 AND pocket_id = $2 AND id = $3 FOR KEY SHARE) \
             INSERT INTO pocket_movement_attachments \
             (owner_id, pocket_movement_id, file_name, content_type, size_bytes, stored_name) \
             SELECT owner_id, id, $4, $5, $6, $7 FROM movement \
             RETURNING id, pocket_movement_id, file_name, content_type, size_bytes, created_at",
        )
        .bind(owner_id)
        .bind(pocket_id)
        .bind(movement_id)
        .bind(&attachment.file_name)
        .bind(&attachment.content_type)
        .bind(attachment.size_bytes)
        .bind(&attachment.stored_name)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?
        .ok_or(Failure::new(ErrorCode::PocketMovementNotFound))?;
        map_attachment(&row)
    }

    async fn delete(
        &self,
        owner_id: i64,
        (pocket_id, movement_id): (i64, i64),
        id: i64,
    ) -> DomainResult<Option<String>> {
        sqlx::query_scalar(
            "DELETE FROM pocket_movement_attachments f USING pocket_movements m \
             WHERE m.id = f.pocket_movement_id AND m.owner_id = f.owner_id \
             AND m.owner_id = $1 AND m.pocket_id = $2 AND m.id = $3 AND f.id = $4 \
             RETURNING f.stored_name",
        )
        .bind(owner_id)
        .bind(pocket_id)
        .bind(movement_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)
    }
}
