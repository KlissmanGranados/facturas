use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::ClientRepository;
use crate::domain::client::{Client, ClientDraft};
use crate::domain::error::DomainResult;

use super::errors::{failure, with_conflict_detail};

pub struct PgClientRepository {
    pool: PgPool,
}

impl PgClientRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_client(row: &PgRow) -> DomainResult<Client> {
    Ok(Client {
        id: row.try_get("id").map_err(failure)?,
        name: row.try_get("name").map_err(failure)?,
        document_type: row.try_get("document_type").map_err(failure)?,
        document_number: row.try_get("document_number").map_err(failure)?,
        email: row.try_get("email").map_err(failure)?,
        billing_email: row.try_get("billing_email").map_err(failure)?,
        phone: row.try_get("phone").map_err(failure)?,
        address: row.try_get("address").map_err(failure)?,
        city: row.try_get("city").map_err(failure)?,
        invoice_count: row.try_get("invoice_count").map_err(failure)?,
    })
}

#[async_trait]
impl ClientRepository for PgClientRepository {
    async fn list(&self, owner_id: i64) -> DomainResult<Vec<Client>> {
        let rows = sqlx::query(
            "SELECT c.id, c.name, c.document_type, c.document_number, c.email, c.billing_email, c.phone, c.address, c.city, \
             (SELECT count(*) FROM invoices i WHERE i.owner_id = c.owner_id AND i.client_id = c.id) AS invoice_count \
             FROM clients c WHERE c.owner_id = $1 ORDER BY lower(c.name), c.id",
        )
        .bind(owner_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_client).collect()
    }

    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<Client>> {
        let row = sqlx::query(
            "SELECT c.id, c.name, c.document_type, c.document_number, c.email, c.billing_email, c.phone, c.address, c.city, \
             (SELECT count(*) FROM invoices i WHERE i.owner_id = c.owner_id AND i.client_id = c.id) AS invoice_count \
             FROM clients c WHERE c.owner_id = $1 AND c.id = $2",
        )
        .bind(owner_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_client).transpose()
    }

    async fn find_many(&self, owner_id: i64, ids: &[i64]) -> DomainResult<Vec<Client>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            "SELECT c.id, c.name, c.document_type, c.document_number, c.email, c.billing_email, c.phone, c.address, c.city, \
             (SELECT count(*) FROM invoices i WHERE i.owner_id = c.owner_id AND i.client_id = c.id) AS invoice_count \
             FROM clients c WHERE c.owner_id = $1 AND c.id = ANY($2)",
        )
        .bind(owner_id)
        .bind(ids)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_client).collect()
    }

    async fn document_exists(
        &self,
        owner_id: i64,
        document_type: &str,
        document_number: &str,
        exclude_id: Option<i64>,
    ) -> DomainResult<bool> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM clients WHERE owner_id = $1 AND document_type = $2 \
             AND document_number = $3 AND ($4::BIGINT IS NULL OR id <> $4))",
        )
        .bind(owner_id)
        .bind(document_type)
        .bind(document_number)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)
    }

    async fn create(&self, owner_id: i64, draft: &ClientDraft) -> DomainResult<Client> {
        let row = sqlx::query(
            "INSERT INTO clients (owner_id, name, document_type, document_number, email, billing_email, phone, address, city) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             RETURNING id, name, document_type, document_number, email, billing_email, phone, address, city, 0::BIGINT AS invoice_count",
        )
        .bind(owner_id)
        .bind(&draft.name)
        .bind(&draft.document_type)
        .bind(&draft.document_number)
        .bind(&draft.email)
        .bind(&draft.billing_email)
        .bind(&draft.phone)
        .bind(&draft.address)
        .bind(&draft.city)
        .fetch_one(&self.pool)
        .await
        .map_err(|error| with_conflict_detail(error, |_| draft.duplicated_failure()))?;
        map_client(&row)
    }

    async fn update(
        &self,
        owner_id: i64,
        id: i64,
        draft: &ClientDraft,
    ) -> DomainResult<Option<Client>> {
        let row = sqlx::query(
            "UPDATE clients c SET name = $3, document_type = $4, document_number = $5, email = $6, billing_email = $7, \
             phone = $8, address = $9, city = $10 WHERE c.owner_id = $1 AND c.id = $2 \
             RETURNING c.id, c.name, c.document_type, c.document_number, c.email, c.billing_email, c.phone, c.address, c.city, \
             (SELECT count(*) FROM invoices i WHERE i.owner_id = c.owner_id AND i.client_id = c.id) AS invoice_count",
        )
        .bind(owner_id)
        .bind(id)
        .bind(&draft.name)
        .bind(&draft.document_type)
        .bind(&draft.document_number)
        .bind(&draft.email)
        .bind(&draft.billing_email)
        .bind(&draft.phone)
        .bind(&draft.address)
        .bind(&draft.city)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| with_conflict_detail(error, |_| draft.duplicated_failure()))?;
        row.as_ref().map(map_client).transpose()
    }

    async fn invoice_count(&self, owner_id: i64, id: i64) -> DomainResult<i64> {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM invoices WHERE owner_id = $1 AND client_id = $2",
        )
        .bind(owner_id)
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)
    }

    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        let result = sqlx::query("DELETE FROM clients WHERE owner_id = $1 AND id = $2")
            .bind(owner_id)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(failure)?;
        Ok(result.rows_affected() > 0)
    }
}
