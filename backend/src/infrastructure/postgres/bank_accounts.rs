use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::BankAccountRepository;
use crate::domain::bank::{BankAccount, BankAccountDraft};
use crate::domain::error::DomainResult;

use super::errors::failure;

pub struct PgBankAccountRepository {
    pool: PgPool,
}

impl PgBankAccountRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Account columns plus the number of movements, counted per row.
macro_rules! account_columns {
    () => {
        "a.id, a.bank_code, a.alias, a.account_mask, a.currency_code, a.created_at, \
         (SELECT count(*) FROM bank_movements m WHERE m.bank_account_id = a.id) AS movement_count"
    };
}

fn map_account(row: &PgRow) -> DomainResult<BankAccount> {
    Ok(BankAccount {
        id: row.try_get("id").map_err(failure)?,
        bank_code: row.try_get("bank_code").map_err(failure)?,
        alias: row.try_get("alias").map_err(failure)?,
        account_mask: row.try_get("account_mask").map_err(failure)?,
        currency_code: row.try_get("currency_code").map_err(failure)?,
        movement_count: row.try_get("movement_count").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
    })
}

#[async_trait]
impl BankAccountRepository for PgBankAccountRepository {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<BankAccount>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            account_columns!(),
            " FROM bank_accounts a WHERE a.owner_id = $1 ORDER BY lower(a.alias), a.id"
        ))
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_account).collect()
    }

    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<BankAccount>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            account_columns!(),
            " FROM bank_accounts a WHERE a.owner_id = $1 AND a.id = $2"
        ))
        .bind(owner_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_account).transpose()
    }

    async fn find_many(&self, owner_id: i64, ids: &[i64]) -> DomainResult<Vec<BankAccount>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(concat!(
            "SELECT ",
            account_columns!(),
            " FROM bank_accounts a WHERE a.owner_id = $1 AND a.id = ANY($2)"
        ))
        .bind(owner_id)
        .bind(ids)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_account).collect()
    }

    async fn create(&self, owner_id: i64, draft: &BankAccountDraft) -> DomainResult<BankAccount> {
        let row = sqlx::query(
            "INSERT INTO bank_accounts (owner_id, bank_code, alias, account_mask, currency_code) \
             VALUES ($1, $2, $3, $4, $5) \
             RETURNING id, bank_code, alias, account_mask, currency_code, created_at, \
             0::bigint AS movement_count",
        )
        .bind(owner_id)
        .bind(&draft.bank_code)
        .bind(&draft.alias)
        .bind(&draft.account_mask)
        .bind(&draft.currency_code)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_account(&row)
    }

    async fn update(
        &self,
        owner_id: i64,
        id: i64,
        draft: &BankAccountDraft,
    ) -> DomainResult<Option<BankAccount>> {
        let row = sqlx::query(
            "UPDATE bank_accounts a SET bank_code = $3, alias = $4, account_mask = $5, currency_code = $6 \
             WHERE a.owner_id = $1 AND a.id = $2 \
             RETURNING a.id, a.bank_code, a.alias, a.account_mask, a.currency_code, a.created_at, \
             (SELECT count(*) FROM bank_movements m WHERE m.bank_account_id = a.id) AS movement_count",
        )
        .bind(owner_id)
        .bind(id)
        .bind(&draft.bank_code)
        .bind(&draft.alias)
        .bind(&draft.account_mask)
        .bind(&draft.currency_code)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_account).transpose()
    }

    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        let deleted = sqlx::query_scalar::<_, i64>(
            "DELETE FROM bank_accounts WHERE owner_id = $1 AND id = $2 RETURNING id",
        )
        .bind(owner_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        Ok(deleted.is_some())
    }
}
