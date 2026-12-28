use std::collections::HashMap;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, Row, Transaction};

use crate::application::ports::{InvoiceRepository, InvoiceView};
use crate::domain::amounts_in::AmountsIn;
use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::invoice::{
    EmailMode, Invoice, InvoiceDirection, InvoiceDraft, InvoiceEmail, InvoiceFilter, InvoiceItem,
    InvoicePayment, InvoiceStatus, InvoiceTax, InvoiceWithholding, format_invoice_number,
};
use crate::domain::invoice_page::InvoiceEntry;
use crate::domain::money::AmountsVersion;
use crate::domain::withholding::{SubtrahendKind, WithholdingBase};

use super::errors::{failure, with_conflict_detail};

/// `SELECT` of the invoice view columns followed by the given SQL tail
/// (static strings only, so queries stay `'static`).
macro_rules! view_query {
    ($tail:expr) => {
        concat!(
            "SELECT i.id, i.direction, i.invoice_number, i.supplier_reference, i.fiscal, i.date, i.client_id, i.notes, i.currency_code, \
             i.currency_symbol, i.exchange_rate, i.exchange_rate_source, i.rate_currency_code, i.rate_currency_symbol, \
             i.status, i.amounts_in, i.attach_pdf, i.amounts_version, c.name AS client_name, c.document_type AS client_document_type, \
             c.document_number AS client_document_number, \
             i.emailed_at, i.emailed_to, i.email_mode, i.email_error, i.email_attempt_started_at, \
             i.email_sending_until, i.recurring_invoice_id, \
             COALESCE((SELECT t.cc FROM recurring_invoices t WHERE t.id = i.recurring_invoice_id \
             AND t.owner_id = i.owner_id), '{}'::text[]) AS email_cc, \
             COALESCE((SELECT t.bcc FROM recurring_invoices t WHERE t.id = i.recurring_invoice_id \
             AND t.owner_id = i.owner_id), '{}'::text[]) AS email_bcc, \
             (SELECT t.sender_id FROM recurring_invoices t WHERE t.id = i.recurring_invoice_id \
             AND t.owner_id = i.owner_id) AS email_sender_id, \
             (SELECT s.name FROM mail_senders s WHERE s.id = i.emailed_sender_id \
             AND s.account_id = i.owner_id) AS emailed_via, i.emailed_sender_id, \
             (SELECT t.mail_template_id FROM recurring_invoices t WHERE t.id = i.recurring_invoice_id \
             AND t.owner_id = i.owner_id) AS email_template_id, \
             (SELECT m.name FROM mail_templates m WHERE m.id = i.emailed_template_id \
             AND m.account_id = i.owner_id) AS emailed_template, i.emailed_template_id, \
             (SELECT count(*) FROM invoice_attachments a WHERE a.owner_id = i.owner_id AND a.invoice_id = i.id) \
             AS attachment_count, \
             p.booked_on AS payment_date, NULLIF(btrim(p.reference), '') AS payment_reference \
             FROM invoices i JOIN clients c ON c.id = i.client_id AND c.owner_id = i.owner_id \
             LEFT JOIN LATERAL (SELECT m.booked_on, m.reference FROM invoice_bank_links l \
             JOIN bank_movements m ON m.id = l.bank_movement_id AND m.owner_id = l.owner_id \
             WHERE l.invoice_id = i.id AND l.owner_id = i.owner_id \
             ORDER BY m.booked_on DESC, m.id DESC LIMIT 1) p ON true ",
            $tail
        )
    };
}

/// The `WHERE` of the invoice list: the account, the direction and the filters
/// (`$1` account, `$2` number, `$3` client document, `$4` from, `$5` to, `$6`
/// direction). Shared by the full list and the paged list, so both match the
/// same notes.
macro_rules! list_filter {
    () => {
        "WHERE i.owner_id = $1 AND i.direction = $6 \
         AND ($2::TEXT IS NULL OR strpos(i.invoice_number, $2) > 0 \
         OR strpos(COALESCE(i.supplier_reference, ''), $2) > 0) \
         AND ($3::TEXT IS NULL OR strpos(upper(replace(replace(replace(c.document_number, '-', ''), ' ', ''), '.', '')), $3) > 0) \
         AND ($4::DATE IS NULL OR i.date >= $4) \
         AND ($5::DATE IS NULL OR i.date <= $5) "
    };
}

/// Moves an invoice to `status`, optionally only from `only_from`, inside the
/// caller's transaction; `false` when no row changed. Annulling an invoice
/// that has bank movements linked is refused, whoever asks (the row is locked
/// by the update, so a concurrent link waits and then sees it annulled).
pub(super) async fn apply_status(
    transaction: &mut Transaction<'_, Postgres>,
    owner_id: i64,
    id: i64,
    status: InvoiceStatus,
    only_from: Option<InvoiceStatus>,
) -> DomainResult<bool> {
    let updated = sqlx::query(
        "UPDATE invoices SET status = $3 WHERE owner_id = $1 AND id = $2 \
         AND ($4::text IS NULL OR status = $4)",
    )
    .bind(owner_id)
    .bind(id)
    .bind(status.as_str())
    .bind(only_from.map(InvoiceStatus::as_str))
    .execute(&mut **transaction)
    .await
    .map_err(failure)?;
    if status == InvoiceStatus::Voided && updated.rows_affected() > 0 {
        let linked = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM invoice_bank_links WHERE owner_id = $1 AND invoice_id = $2)",
        )
        .bind(owner_id)
        .bind(id)
        .fetch_one(&mut **transaction)
        .await
        .map_err(failure)?;
        if linked {
            return Err(ErrorCode::ReconciliationInvoiceHasLinks.into());
        }
    }
    Ok(updated.rows_affected() > 0)
}

pub struct PgInvoiceRepository {
    pool: PgPool,
}

impl PgInvoiceRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn load_lines(&self, owner_id: i64, views: &mut [InvoiceView]) -> DomainResult<()> {
        let ids: Vec<i64> = views.iter().map(|view| view.invoice.id).collect();
        if ids.is_empty() {
            return Ok(());
        }
        let mut lines = self.fetch_lines(owner_id, &ids).await?;
        for view in views.iter_mut() {
            lines.fill(&mut view.invoice);
        }
        Ok(())
    }

    /// The items, taxes and withholdings of the invoices `ids`: three
    /// statements, whatever the number of invoices.
    async fn fetch_lines(&self, owner_id: i64, ids: &[i64]) -> DomainResult<Lines> {
        if ids.is_empty() {
            return Ok(Lines::default());
        }
        let item_rows = sqlx::query(
            "SELECT id, invoice_id, description, quantity, unit_price, base_unit_price FROM invoice_items \
             WHERE owner_id = $1 AND invoice_id = ANY($2) ORDER BY id",
        )
        .bind(owner_id)
        .bind(ids)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        let tax_rows = sqlx::query(
            "SELECT id, invoice_id, tax_id, key, name, rate FROM invoice_taxes \
             WHERE owner_id = $1 AND invoice_id = ANY($2) ORDER BY id",
        )
        .bind(owner_id)
        .bind(ids)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        let withholding_rows = sqlx::query(
            "SELECT id, invoice_id, withholding_id, name, rate, base, base_tax_key, subtrahend, subtrahend_currency_code, subtrahend_currency_symbol, subtrahend_kind, subtrahend_factor, tax_unit_value FROM invoice_withholdings \
             WHERE owner_id = $1 AND invoice_id = ANY($2) ORDER BY id",
        )
        .bind(owner_id)
        .bind(ids)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        let mut items: HashMap<i64, Vec<InvoiceItem>> = HashMap::new();
        for row in &item_rows {
            let invoice_id: i64 = row.try_get("invoice_id").map_err(failure)?;
            items.entry(invoice_id).or_default().push(InvoiceItem {
                id: Some(row.try_get("id").map_err(failure)?),
                description: row.try_get("description").map_err(failure)?,
                quantity: row.try_get("quantity").map_err(failure)?,
                unit_price: row.try_get("unit_price").map_err(failure)?,
                base_unit_price: row.try_get("base_unit_price").map_err(failure)?,
            });
        }
        let mut taxes: HashMap<i64, Vec<InvoiceTax>> = HashMap::new();
        for row in &tax_rows {
            let invoice_id: i64 = row.try_get("invoice_id").map_err(failure)?;
            taxes.entry(invoice_id).or_default().push(InvoiceTax {
                id: Some(row.try_get("id").map_err(failure)?),
                tax_id: row.try_get("tax_id").map_err(failure)?,
                key: row.try_get("key").map_err(failure)?,
                name: row.try_get("name").map_err(failure)?,
                rate: row.try_get("rate").map_err(failure)?,
            });
        }
        let mut withholdings: HashMap<i64, Vec<InvoiceWithholding>> = HashMap::new();
        for row in &withholding_rows {
            let invoice_id: i64 = row.try_get("invoice_id").map_err(failure)?;
            withholdings
                .entry(invoice_id)
                .or_default()
                .push(InvoiceWithholding {
                    id: Some(row.try_get("id").map_err(failure)?),
                    withholding_id: row.try_get("withholding_id").map_err(failure)?,
                    name: row.try_get("name").map_err(failure)?,
                    rate: row.try_get("rate").map_err(failure)?,
                    base: WithholdingBase::parse(row.try_get("base").map_err(failure)?)
                        .ok_or_else(|| Failure::internal("unknown withholding base in storage"))?,
                    base_tax_key: row.try_get("base_tax_key").map_err(failure)?,
                    subtrahend: row.try_get("subtrahend").map_err(failure)?,
                    subtrahend_currency_code: row
                        .try_get("subtrahend_currency_code")
                        .map_err(failure)?,
                    subtrahend_currency_symbol: row
                        .try_get("subtrahend_currency_symbol")
                        .map_err(failure)?,
                    subtrahend_kind: SubtrahendKind::parse(
                        row.try_get("subtrahend_kind").map_err(failure)?,
                    )
                    .ok_or_else(|| Failure::internal("unknown subtrahend kind in storage"))?,
                    subtrahend_factor: row.try_get("subtrahend_factor").map_err(failure)?,
                    tax_unit_value: row.try_get("tax_unit_value").map_err(failure)?,
                });
        }
        Ok(Lines {
            items,
            taxes,
            withholdings,
        })
    }
}

/// The lines of a set of invoices, by invoice id.
#[derive(Default)]
struct Lines {
    items: HashMap<i64, Vec<InvoiceItem>>,
    taxes: HashMap<i64, Vec<InvoiceTax>>,
    withholdings: HashMap<i64, Vec<InvoiceWithholding>>,
}

impl Lines {
    fn fill(&mut self, invoice: &mut Invoice) {
        invoice.items = self.items.remove(&invoice.id).unwrap_or_default();
        invoice.taxes = self.taxes.remove(&invoice.id).unwrap_or_default();
        invoice.withholdings = self.withholdings.remove(&invoice.id).unwrap_or_default();
    }
}

/// A note of the filtered set: its own columns and its client's name.
fn map_entry(row: &PgRow) -> DomainResult<InvoiceEntry> {
    Ok(InvoiceEntry {
        invoice: map_invoice(row)?,
        client_name: row.try_get("client_name").map_err(failure)?,
    })
}

/// The columns of the `invoices` table; the lines are filled in afterwards.
fn map_invoice(row: &PgRow) -> DomainResult<Invoice> {
    Ok(Invoice {
        id: row.try_get("id").map_err(failure)?,
        direction: InvoiceDirection::parse(row.try_get("direction").map_err(failure)?)
            .ok_or_else(|| Failure::internal("unknown invoice direction in storage"))?,
        invoice_number: row.try_get("invoice_number").map_err(failure)?,
        supplier_reference: row.try_get("supplier_reference").map_err(failure)?,
        fiscal: row.try_get("fiscal").map_err(failure)?,
        date: row.try_get("date").map_err(failure)?,
        client_id: row.try_get("client_id").map_err(failure)?,
        notes: row.try_get("notes").map_err(failure)?,
        currency_code: row.try_get("currency_code").map_err(failure)?,
        currency_symbol: row.try_get("currency_symbol").map_err(failure)?,
        exchange_rate: row.try_get("exchange_rate").map_err(failure)?,
        exchange_rate_source: row.try_get("exchange_rate_source").map_err(failure)?,
        rate_currency_code: row.try_get("rate_currency_code").map_err(failure)?,
        rate_currency_symbol: row.try_get("rate_currency_symbol").map_err(failure)?,
        amounts_in: AmountsIn::parse(row.try_get("amounts_in").map_err(failure)?)
            .ok_or_else(|| Failure::internal("unknown invoice amounts_in in storage"))?,
        attach_pdf: row.try_get("attach_pdf").map_err(failure)?,
        amounts_version: AmountsVersion::from_number(
            row.try_get("amounts_version").map_err(failure)?,
        )
        .ok_or_else(|| Failure::internal("unknown invoice amounts_version in storage"))?,
        status: InvoiceStatus::parse(row.try_get("status").map_err(failure)?)
            .map_err(|_| Failure::internal("unknown invoice status in storage"))?,
        items: Vec::new(),
        taxes: Vec::new(),
        withholdings: Vec::new(),
    })
}

fn map_view(row: &PgRow) -> DomainResult<InvoiceView> {
    Ok(InvoiceView {
        invoice: map_invoice(row)?,
        client_name: row.try_get("client_name").map_err(failure)?,
        client_document_type: row.try_get("client_document_type").map_err(failure)?,
        client_document_number: row.try_get("client_document_number").map_err(failure)?,
        attachment_count: row.try_get("attachment_count").map_err(failure)?,
        payment: row
            .try_get::<Option<NaiveDate>, _>("payment_date")
            .map_err(failure)?
            .map(|date| {
                Ok::<_, Failure>(InvoicePayment {
                    date,
                    reference: row.try_get("payment_reference").map_err(failure)?,
                })
            })
            .transpose()?,
        recurring_invoice_id: row.try_get("recurring_invoice_id").map_err(failure)?,
        email_cc: row.try_get("email_cc").map_err(failure)?,
        email_bcc: row.try_get("email_bcc").map_err(failure)?,
        email_sender_id: row.try_get("email_sender_id").map_err(failure)?,
        emailed_via: row.try_get("emailed_via").map_err(failure)?,
        email_template_id: row.try_get("email_template_id").map_err(failure)?,
        emailed_template: row.try_get("emailed_template").map_err(failure)?,
        email: InvoiceEmail {
            emailed_at: row.try_get("emailed_at").map_err(failure)?,
            emailed_to: row.try_get("emailed_to").map_err(failure)?,
            mode: row
                .try_get::<Option<String>, _>("email_mode")
                .map_err(failure)?
                .as_deref()
                .and_then(EmailMode::parse),
            error: row.try_get("email_error").map_err(failure)?,
            sender_id: row.try_get("emailed_sender_id").map_err(failure)?,
            template_id: row.try_get("emailed_template_id").map_err(failure)?,
            attempt_started_at: row.try_get("email_attempt_started_at").map_err(failure)?,
            claim_until: row.try_get("email_sending_until").map_err(failure)?,
        },
    })
}

fn duplicated(number: &str) -> impl FnOnce(Failure) -> Failure + '_ {
    move |mapped| {
        if matches!(
            mapped.code,
            ErrorCode::InvoiceNumberDuplicated | ErrorCode::SupplierReferenceDuplicated
        ) {
            mapped.with(ErrorParam::Number, number)
        } else {
            mapped
        }
    }
}

/// The highest trailing digit run (capped at 18 digits, to fit a BIGINT)
/// among the account's invoices of one direction and kind, or 0: where a
/// sequence starts when no counter row exists yet.
macro_rules! sequence_seed {
    () => {
        "COALESCE((SELECT max(substring(invoice_number from '([0-9]{1,18})\\s*$')::BIGINT) \
         FROM invoices WHERE owner_id = $1 AND direction = $3 AND fiscal = $2), 0)"
    };
}

/// Takes the next number of the account's sequence inside `transaction`. The
/// counter row stays locked until the transaction ends, so concurrent
/// creations queue up and never share a number.
///
/// The seed scan of the notes runs only when the counter row is missing:
/// `COALESCE` stops at the stored counter, so the seed's subquery is never
/// evaluated otherwise. The value computed in `VALUES` is only used for an
/// insert; when the row exists (or a concurrent first creation inserts it
/// first, the unique key making this insert wait for that transaction and
/// then take the conflict path) `DO UPDATE` advances the locked row.
async fn assign_number(
    transaction: &mut Transaction<'_, Postgres>,
    owner_id: i64,
    direction: InvoiceDirection,
    fiscal: bool,
) -> DomainResult<String> {
    let value: i64 = sqlx::query_scalar(concat!(
        "INSERT INTO invoice_number_sequences (owner_id, fiscal, direction, last_value) \
         VALUES ($1, $2, $3, COALESCE((SELECT last_value FROM invoice_number_sequences \
         WHERE owner_id = $1 AND fiscal = $2 AND direction = $3), ",
        sequence_seed!(),
        ") + 1) ON CONFLICT (owner_id, direction, fiscal) DO UPDATE \
         SET last_value = invoice_number_sequences.last_value + 1 RETURNING last_value"
    ))
    .bind(owner_id)
    .bind(fiscal)
    .bind(direction.as_str())
    .fetch_one(&mut **transaction)
    .await
    .map_err(failure)?;
    Ok(format_invoice_number(fiscal, value))
}

/// Inserts the invoice and its lines inside `transaction`; the caller commits.
/// Every note is numbered here, from its direction's sequence (collection
/// notes: fiscal or non-fiscal; payment notes: fiscal only).
pub(super) async fn insert_invoice(
    transaction: &mut Transaction<'_, Postgres>,
    owner_id: i64,
    draft: &InvoiceDraft,
) -> DomainResult<i64> {
    let number = assign_number(transaction, owner_id, draft.direction, draft.fiscal).await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO invoices (owner_id, invoice_number, date, client_id, notes, currency_code, currency_symbol, \
         exchange_rate, rate_currency_code, rate_currency_symbol, direction, recurring_invoice_id, fiscal, \
         supplier_reference, exchange_rate_source, amounts_in, attach_pdf, amounts_version) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18) RETURNING id",
    )
    .bind(owner_id)
    .bind(&number)
    .bind(draft.date)
    .bind(draft.client_id)
    .bind(&draft.notes)
    .bind(&draft.currency_code)
    .bind(&draft.currency_symbol)
    .bind(draft.exchange_rate)
    .bind(&draft.rate_currency_code)
    .bind(&draft.rate_currency_symbol)
    .bind(draft.direction.as_str())
    .bind(draft.recurring_invoice_id)
    .bind(draft.fiscal)
    .bind(draft.supplier_reference.as_deref())
    .bind(draft.exchange_rate_source.as_deref())
    .bind(draft.amounts_in.as_str())
    .bind(draft.attach_pdf)
    .bind(draft.amounts_version.number())
    .fetch_one(&mut **transaction)
    .await
    .map_err(|error| {
        with_conflict_detail(
            error,
            duplicated(draft.supplier_reference.as_deref().unwrap_or(&number)),
        )
    })?;
    insert_lines(transaction, owner_id, id, draft).await?;
    Ok(id)
}

async fn insert_lines(
    transaction: &mut Transaction<'_, Postgres>,
    owner_id: i64,
    invoice_id: i64,
    draft: &InvoiceDraft,
) -> DomainResult<()> {
    for item in &draft.items {
        sqlx::query(
            "INSERT INTO invoice_items (owner_id, invoice_id, description, quantity, unit_price, base_unit_price) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(owner_id)
        .bind(invoice_id)
        .bind(&item.description)
        .bind(item.quantity)
        .bind(item.unit_price)
        .bind(item.base_unit_price)
        .execute(&mut **transaction)
        .await
        .map_err(failure)?;
    }
    for tax in &draft.taxes {
        sqlx::query(
            "INSERT INTO invoice_taxes (owner_id, invoice_id, tax_id, key, name, rate) VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(owner_id)
        .bind(invoice_id)
        .bind(tax.tax_id)
        .bind(&tax.key)
        .bind(&tax.name)
        .bind(tax.rate)
        .execute(&mut **transaction)
        .await
        .map_err(failure)?;
    }
    for withholding in &draft.withholdings {
        sqlx::query(
            "INSERT INTO invoice_withholdings (owner_id, invoice_id, withholding_id, name, rate, base, base_tax_key, subtrahend, subtrahend_currency_code, subtrahend_currency_symbol, subtrahend_kind, subtrahend_factor, tax_unit_value) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        )
        .bind(owner_id)
        .bind(invoice_id)
        .bind(withholding.withholding_id)
        .bind(&withholding.name)
        .bind(withholding.rate)
        .bind(withholding.base.as_str())
        .bind(&withholding.base_tax_key)
        .bind(withholding.subtrahend)
        .bind(&withholding.subtrahend_currency_code)
        .bind(&withholding.subtrahend_currency_symbol)
        .bind(withholding.subtrahend_kind.as_str())
        .bind(withholding.subtrahend_factor)
        .bind(withholding.tax_unit_value)
        .execute(&mut **transaction)
        .await
        .map_err(failure)?;
    }
    Ok(())
}

#[async_trait]
impl InvoiceRepository for PgInvoiceRepository {
    async fn record_email(
        &self,
        owner_id: i64,
        id: i64,
        email: &InvoiceEmail,
        message_may_have_left: bool,
    ) -> DomainResult<bool> {
        let updated = sqlx::query(
            "UPDATE invoices SET emailed_at = $3, emailed_to = $4, email_mode = $5, email_error = $6, \
             emailed_sender_id = $7, emailed_template_id = $8, email_sending_until = NULL, \
             email_attempt_started_at = CASE WHEN $9 THEN email_attempt_started_at END \
             WHERE owner_id = $1 AND id = $2 AND emailed_at IS NULL",
        )
        .bind(owner_id)
        .bind(id)
        .bind(email.emailed_at)
        .bind(email.emailed_to.as_deref())
        .bind(email.mode.map(EmailMode::as_str))
        .bind(email.error.as_deref())
        .bind(email.sender_id)
        .bind(email.template_id)
        .bind(message_may_have_left)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn claim_email(
        &self,
        owner_id: i64,
        id: i64,
        now: DateTime<Utc>,
        until: DateTime<Utc>,
        confirm_resend: bool,
    ) -> DomainResult<bool> {
        let claimed = sqlx::query(
            "UPDATE invoices SET email_sending_until = $4, email_attempt_started_at = $3 \
             WHERE owner_id = $1 AND id = $2 AND emailed_at IS NULL \
             AND (email_sending_until IS NULL OR email_sending_until < $3) \
             AND ($5 OR email_attempt_started_at IS NULL) \
             RETURNING id",
        )
        .bind(owner_id)
        .bind(id)
        .bind(now)
        .bind(until)
        .bind(confirm_resend)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        Ok(claimed.is_some())
    }

    async fn release_email_claim(&self, owner_id: i64, id: i64) -> DomainResult<()> {
        sqlx::query(
            "UPDATE invoices SET email_sending_until = NULL, email_attempt_started_at = NULL \
             WHERE owner_id = $1 AND id = $2",
        )
        .bind(owner_id)
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(())
    }

    async fn list(&self, owner_id: i64, filter: &InvoiceFilter) -> DomainResult<Vec<InvoiceView>> {
        let rows = sqlx::query(view_query!(concat!(
            list_filter!(),
            "ORDER BY i.date DESC, i.id DESC"
        )))
        .bind(owner_id)
        .bind(filter.number.as_deref())
        .bind(filter.client_document.as_deref())
        .bind(filter.date_from)
        .bind(filter.date_to)
        .bind(filter.direction.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        let mut views = rows
            .iter()
            .map(map_view)
            .collect::<DomainResult<Vec<_>>>()?;
        self.load_lines(owner_id, &mut views).await?;
        Ok(views)
    }

    async fn list_entries(
        &self,
        owner_id: i64,
        filter: &InvoiceFilter,
    ) -> DomainResult<Vec<InvoiceEntry>> {
        // The note's own columns and its client's name only: none of the
        // per-row subqueries of the view, which the page runs for its rows.
        let rows = sqlx::query(concat!(
            "SELECT i.id, i.direction, i.invoice_number, i.supplier_reference, i.fiscal, i.date, i.client_id, i.notes, \
             i.currency_code, i.currency_symbol, i.exchange_rate, i.exchange_rate_source, i.rate_currency_code, \
             i.rate_currency_symbol, i.status, i.amounts_in, i.attach_pdf, i.amounts_version, c.name AS client_name \
             FROM invoices i JOIN clients c ON c.id = i.client_id AND c.owner_id = i.owner_id ",
            list_filter!(),
            "ORDER BY i.date DESC, i.id DESC"
        ))
        .bind(owner_id)
        .bind(filter.number.as_deref())
        .bind(filter.client_document.as_deref())
        .bind(filter.date_from)
        .bind(filter.date_to)
        .bind(filter.direction.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        let mut entries = rows
            .iter()
            .map(map_entry)
            .collect::<DomainResult<Vec<_>>>()?;
        let ids: Vec<i64> = entries.iter().map(|entry| entry.invoice.id).collect();
        let mut lines = self.fetch_lines(owner_id, &ids).await?;
        for entry in &mut entries {
            lines.fill(&mut entry.invoice);
        }
        Ok(entries)
    }

    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<InvoiceView>> {
        let row = sqlx::query(view_query!("WHERE i.owner_id = $1 AND i.id = $2"))
            .bind(owner_id)
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(failure)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let mut views = vec![map_view(&row)?];
        self.load_lines(owner_id, &mut views).await?;
        Ok(views.pop())
    }

    async fn find_many(&self, owner_id: i64, ids: &[i64]) -> DomainResult<Vec<InvoiceView>> {
        let rows = sqlx::query(view_query!("WHERE i.owner_id = $1 AND i.id = ANY($2)"))
            .bind(owner_id)
            .bind(ids)
            .fetch_all(&self.pool)
            .await
            .map_err(failure)?;
        let mut views = rows
            .iter()
            .map(map_view)
            .collect::<DomainResult<Vec<_>>>()?;
        self.load_lines(owner_id, &mut views).await?;
        Ok(views)
    }

    async fn directions_of(
        &self,
        owner_id: i64,
        ids: &[i64],
    ) -> DomainResult<HashMap<i64, InvoiceDirection>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows =
            sqlx::query("SELECT id, direction FROM invoices WHERE owner_id = $1 AND id = ANY($2)")
                .bind(owner_id)
                .bind(ids)
                .fetch_all(&self.pool)
                .await
                .map_err(failure)?;
        rows.iter()
            .map(|row| {
                let direction: String = row.try_get("direction").map_err(failure)?;
                Ok((
                    row.try_get("id").map_err(failure)?,
                    InvoiceDirection::parse(&direction)
                        .ok_or_else(|| Failure::internal("unknown invoice direction in storage"))?,
                ))
            })
            .collect()
    }

    async fn exists(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM invoices WHERE owner_id = $1 AND id = $2)",
        )
        .bind(owner_id)
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)
    }

    async fn next_sequence_value(
        &self,
        owner_id: i64,
        direction: InvoiceDirection,
        fiscal: bool,
    ) -> DomainResult<i64> {
        sqlx::query_scalar::<_, i64>(concat!(
            "SELECT COALESCE((SELECT last_value FROM invoice_number_sequences \
             WHERE owner_id = $1 AND fiscal = $2 AND direction = $3), ",
            sequence_seed!(),
            ") + 1"
        ))
        .bind(owner_id)
        .bind(fiscal)
        .bind(direction.as_str())
        .fetch_one(&self.pool)
        .await
        .map_err(failure)
    }

    async fn last_exchange_rate(
        &self,
        owner_id: i64,
        direction: InvoiceDirection,
        currency_code: &str,
        rate_currency_code: &str,
    ) -> DomainResult<Option<f64>> {
        sqlx::query_scalar::<_, f64>(
            "SELECT exchange_rate FROM invoices WHERE owner_id = $1 AND direction = $4 \
             AND upper(currency_code) = upper($2) \
             AND upper(rate_currency_code) = upper($3) ORDER BY date DESC, id DESC LIMIT 1",
        )
        .bind(owner_id)
        .bind(currency_code)
        .bind(rate_currency_code)
        .bind(direction.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)
    }

    async fn supplier_reference_exists(
        &self,
        owner_id: i64,
        client_id: i64,
        reference: &str,
        exclude_id: Option<i64>,
    ) -> DomainResult<bool> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM invoices WHERE owner_id = $1 AND direction = 'received' \
             AND client_id = $2 AND supplier_reference = $3 \
             AND ($4::BIGINT IS NULL OR id <> $4))",
        )
        .bind(owner_id)
        .bind(client_id)
        .bind(reference)
        .bind(exclude_id)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)
    }

    async fn create(&self, owner_id: i64, draft: &InvoiceDraft) -> DomainResult<i64> {
        let mut transaction = self.pool.begin().await.map_err(failure)?;
        let id = insert_invoice(&mut transaction, owner_id, draft).await?;
        transaction.commit().await.map_err(failure)?;
        Ok(id)
    }

    async fn update(&self, owner_id: i64, id: i64, draft: &InvoiceDraft) -> DomainResult<bool> {
        let reference = draft.supplier_reference.as_deref().unwrap_or_default();
        let mut transaction = self.pool.begin().await.map_err(failure)?;
        let updated = sqlx::query(
            "UPDATE invoices SET supplier_reference = $3, date = $4, client_id = $5, notes = $6, currency_code = $7, \
             currency_symbol = $8, exchange_rate = $9, rate_currency_code = $10, rate_currency_symbol = $11, exchange_rate_source = $12, amounts_in = $13, attach_pdf = $14, amounts_version = $15 \
             WHERE owner_id = $1 AND id = $2",
        )
        .bind(owner_id)
        .bind(id)
        .bind(draft.supplier_reference.as_deref())
        .bind(draft.date)
        .bind(draft.client_id)
        .bind(&draft.notes)
        .bind(&draft.currency_code)
        .bind(&draft.currency_symbol)
        .bind(draft.exchange_rate)
        .bind(&draft.rate_currency_code)
        .bind(&draft.rate_currency_symbol)
        .bind(draft.exchange_rate_source.as_deref())
        .bind(draft.amounts_in.as_str())
        .bind(draft.attach_pdf)
        .bind(draft.amounts_version.number())
        .execute(&mut *transaction)
        .await
        .map_err(|error| with_conflict_detail(error, duplicated(reference)))?;
        if updated.rows_affected() == 0 {
            return Ok(false);
        }
        sqlx::query("DELETE FROM invoice_items WHERE owner_id = $1 AND invoice_id = $2")
            .bind(owner_id)
            .bind(id)
            .execute(&mut *transaction)
            .await
            .map_err(failure)?;
        sqlx::query("DELETE FROM invoice_taxes WHERE owner_id = $1 AND invoice_id = $2")
            .bind(owner_id)
            .bind(id)
            .execute(&mut *transaction)
            .await
            .map_err(failure)?;
        sqlx::query("DELETE FROM invoice_withholdings WHERE owner_id = $1 AND invoice_id = $2")
            .bind(owner_id)
            .bind(id)
            .execute(&mut *transaction)
            .await
            .map_err(failure)?;
        insert_lines(&mut transaction, owner_id, id, draft).await?;
        transaction.commit().await.map_err(failure)?;
        Ok(true)
    }

    async fn set_status(
        &self,
        owner_id: i64,
        id: i64,
        status: InvoiceStatus,
    ) -> DomainResult<bool> {
        let mut transaction = self.pool.begin().await.map_err(failure)?;
        let updated = apply_status(&mut transaction, owner_id, id, status, None).await?;
        transaction.commit().await.map_err(failure)?;
        Ok(updated)
    }

    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<Option<Vec<String>>> {
        let mut transaction = self.pool.begin().await.map_err(failure)?;
        let stored: Vec<String> = sqlx::query_scalar(
            "DELETE FROM invoice_attachments WHERE owner_id = $1 AND invoice_id = $2 RETURNING stored_name",
        )
        .bind(owner_id)
        .bind(id)
        .fetch_all(&mut *transaction)
        .await
        .map_err(failure)?;
        // Locked first so a concurrent link cannot take one of its movements
        // while they are being released (same lock order as a link).
        sqlx::query("SELECT id FROM invoices WHERE owner_id = $1 AND id = $2 FOR UPDATE")
            .bind(owner_id)
            .bind(id)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(failure)?;
        // Only the links this transaction removes release their movement: one
        // unlinked meanwhile may already back another invoice or a pocket.
        let released: Vec<i64> = sqlx::query_scalar(
            "DELETE FROM invoice_bank_links WHERE owner_id = $1 AND invoice_id = $2 \
             RETURNING bank_movement_id",
        )
        .bind(owner_id)
        .bind(id)
        .fetch_all(&mut *transaction)
        .await
        .map_err(failure)?;
        sqlx::query(
            "UPDATE bank_movements SET reconciliation_status = 'UNMATCHED' \
             WHERE owner_id = $1 AND id = ANY($2)",
        )
        .bind(owner_id)
        .bind(&released)
        .execute(&mut *transaction)
        .await
        .map_err(failure)?;
        let deleted = sqlx::query("DELETE FROM invoices WHERE owner_id = $1 AND id = $2")
            .bind(owner_id)
            .bind(id)
            .execute(&mut *transaction)
            .await
            .map_err(failure)?;
        if deleted.rows_affected() == 0 {
            return Ok(None);
        }
        transaction.commit().await.map_err(failure)?;
        Ok(Some(stored))
    }
}
