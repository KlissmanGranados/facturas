use async_trait::async_trait;
use chrono::{DateTime, NaiveTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::RecurringInvoiceRepository;
use crate::domain::backup::format_time;
use crate::domain::error::{DomainResult, Failure};
use crate::domain::invoice::InvoiceDraft;
use crate::domain::recurring::{
    AmountsIn, InvoiceTemplate, NewRun, RecurrenceFrequency, RecurringDraft, RecurringInvoice,
    RecurringRun, RecurringSchedule, RunStatus,
};

use super::errors::failure;
use super::invoices::insert_invoice;

const TIME_FORMAT: &str = "%H:%M";

/// Columns of `recurring_invoices` in the order `map_row` reads them. The
/// template is a JSONB document read back as text (sqlx's JSON feature is not
/// enabled), so it is cast on the way in and out.
macro_rules! columns {
    () => {
        "id, owner_id, client_id, name, template::text AS template, amounts_in, fiscal, frequency, weekday, \
         day_of_month, run_time, timezone, start_date, end_date, active, auto_send, attach_pdf, cc, \
         bcc, sender_id, mail_template_id, next_run_at, last_run_at, created_at, updated_at"
    };
}

macro_rules! run_columns {
    () => {
        "id, recurring_id, period_key, scheduled_for, status, invoice_id, error, email_status, \
         rate, created_at"
    };
}

pub struct PgRecurringInvoiceRepository {
    pool: PgPool,
}

impl PgRecurringInvoiceRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_row(row: &PgRow) -> DomainResult<RecurringInvoice> {
    let template: String = row.try_get("template").map_err(failure)?;
    let amounts_in: String = row.try_get("amounts_in").map_err(failure)?;
    let frequency: String = row.try_get("frequency").map_err(failure)?;
    let weekday: Option<String> = row.try_get("weekday").map_err(failure)?;
    let day_of_month: Option<i32> = row.try_get("day_of_month").map_err(failure)?;
    let run_time: String = row.try_get("run_time").map_err(failure)?;
    let timezone: String = row.try_get("timezone").map_err(failure)?;
    Ok(RecurringInvoice {
        id: row.try_get("id").map_err(failure)?,
        account_id: row.try_get("owner_id").map_err(failure)?,
        client_id: row.try_get("client_id").map_err(failure)?,
        name: row.try_get("name").map_err(failure)?,
        template: serde_json::from_str::<InvoiceTemplate>(&template)
            .map_err(|_| Failure::internal("unreadable recurring invoice template in storage"))?,
        amounts_in: AmountsIn::parse(&amounts_in)
            .ok_or_else(|| Failure::internal("unknown amounts currency in storage"))?,
        fiscal: row.try_get("fiscal").map_err(failure)?,
        schedule: RecurringSchedule {
            frequency: RecurrenceFrequency::parse(&frequency, weekday.as_deref(), day_of_month)
                .map_err(|_| Failure::internal("unknown recurrence in storage"))?,
            time: NaiveTime::parse_from_str(&run_time, TIME_FORMAT)
                .map_err(|_| Failure::internal("unreadable run time in storage"))?,
            timezone: timezone
                .parse()
                .map_err(|_| Failure::internal("unknown timezone in storage"))?,
            start_date: row.try_get("start_date").map_err(failure)?,
            end_date: row.try_get("end_date").map_err(failure)?,
        },
        active: row.try_get("active").map_err(failure)?,
        auto_send: row.try_get("auto_send").map_err(failure)?,
        attach_pdf: row.try_get("attach_pdf").map_err(failure)?,
        cc: row.try_get("cc").map_err(failure)?,
        bcc: row.try_get("bcc").map_err(failure)?,
        sender_id: row.try_get("sender_id").map_err(failure)?,
        mail_template_id: row.try_get("mail_template_id").map_err(failure)?,
        next_run_at: row.try_get("next_run_at").map_err(failure)?,
        last_run_at: row.try_get("last_run_at").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
        updated_at: row.try_get("updated_at").map_err(failure)?,
    })
}

fn map_run(row: &PgRow) -> DomainResult<RecurringRun> {
    let status: String = row.try_get("status").map_err(failure)?;
    Ok(RecurringRun {
        id: row.try_get("id").map_err(failure)?,
        recurring_id: row.try_get("recurring_id").map_err(failure)?,
        period_key: row.try_get("period_key").map_err(failure)?,
        scheduled_for: row.try_get("scheduled_for").map_err(failure)?,
        status: RunStatus::parse(&status)
            .ok_or_else(|| Failure::internal("unknown run status in storage"))?,
        invoice_id: row.try_get("invoice_id").map_err(failure)?,
        error: row.try_get("error").map_err(failure)?,
        email_status: row.try_get("email_status").map_err(failure)?,
        rate: row.try_get("rate").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
    })
}

fn template_json(draft: &RecurringDraft) -> DomainResult<String> {
    serde_json::to_string(&draft.template).map_err(Failure::internal)
}

#[async_trait]
impl RecurringInvoiceRepository for PgRecurringInvoiceRepository {
    async fn list(
        &self,
        owner_id: i64,
        client_id: Option<i64>,
    ) -> DomainResult<Vec<RecurringInvoice>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM recurring_invoices WHERE owner_id = $1 \
             AND ($2::BIGINT IS NULL OR client_id = $2) ORDER BY id"
        ))
        .bind(owner_id)
        .bind(client_id)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_row).collect()
    }

    async fn find(&self, owner_id: i64, id: i64) -> DomainResult<Option<RecurringInvoice>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM recurring_invoices WHERE owner_id = $1 AND id = $2"
        ))
        .bind(owner_id)
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_row).transpose()
    }

    async fn create(
        &self,
        owner_id: i64,
        draft: &RecurringDraft,
        next_run_at: Option<DateTime<Utc>>,
    ) -> DomainResult<RecurringInvoice> {
        let schedule = &draft.schedule;
        let row = sqlx::query(concat!(
            "INSERT INTO recurring_invoices (owner_id, client_id, name, template, frequency, \
             weekday, day_of_month, run_time, timezone, start_date, end_date, active, auto_send, \
             next_run_at, cc, bcc, sender_id, amounts_in, mail_template_id, fiscal, attach_pdf) \
             VALUES ($1, $2, $3, $4::jsonb, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, \
             $17, $18, $19, $20, $21) \
             RETURNING ",
            columns!()
        ))
        .bind(owner_id)
        .bind(draft.client_id)
        .bind(&draft.name)
        .bind(template_json(draft)?)
        .bind(schedule.frequency.name())
        .bind(schedule.frequency.weekday_name())
        .bind(schedule.frequency.day_of_month().map(|day| day as i32))
        .bind(format_time(schedule.time))
        .bind(schedule.timezone.name())
        .bind(schedule.start_date)
        .bind(schedule.end_date)
        .bind(draft.active)
        .bind(draft.auto_send)
        .bind(next_run_at)
        .bind(&draft.cc)
        .bind(&draft.bcc)
        .bind(draft.sender_id)
        .bind(draft.amounts_in.as_str())
        .bind(draft.mail_template_id)
        .bind(draft.fiscal)
        .bind(draft.attach_pdf)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_row(&row)
    }

    async fn update(
        &self,
        owner_id: i64,
        id: i64,
        draft: &RecurringDraft,
        next_run_at: Option<DateTime<Utc>>,
    ) -> DomainResult<Option<RecurringInvoice>> {
        let schedule = &draft.schedule;
        let row = sqlx::query(concat!(
            "UPDATE recurring_invoices SET client_id = $3, name = $4, template = $5::jsonb, \
             frequency = $6, weekday = $7, day_of_month = $8, run_time = $9, timezone = $10, \
             start_date = $11, end_date = $12, active = $13, auto_send = $14, next_run_at = $15, \
             cc = $16, bcc = $17, sender_id = $18, amounts_in = $19, mail_template_id = $20, fiscal = $21, attach_pdf = $22, \
             updated_at = now() \
             WHERE owner_id = $1 AND id = $2 RETURNING ",
            columns!()
        ))
        .bind(owner_id)
        .bind(id)
        .bind(draft.client_id)
        .bind(&draft.name)
        .bind(template_json(draft)?)
        .bind(schedule.frequency.name())
        .bind(schedule.frequency.weekday_name())
        .bind(schedule.frequency.day_of_month().map(|day| day as i32))
        .bind(format_time(schedule.time))
        .bind(schedule.timezone.name())
        .bind(schedule.start_date)
        .bind(schedule.end_date)
        .bind(draft.active)
        .bind(draft.auto_send)
        .bind(next_run_at)
        .bind(&draft.cc)
        .bind(&draft.bcc)
        .bind(draft.sender_id)
        .bind(draft.amounts_in.as_str())
        .bind(draft.mail_template_id)
        .bind(draft.fiscal)
        .bind(draft.attach_pdf)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_row).transpose()
    }

    async fn delete(&self, owner_id: i64, id: i64) -> DomainResult<bool> {
        let deleted = sqlx::query("DELETE FROM recurring_invoices WHERE owner_id = $1 AND id = $2")
            .bind(owner_id)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(failure)?;
        Ok(deleted.rows_affected() > 0)
    }

    async fn set_active(
        &self,
        owner_id: i64,
        id: i64,
        active: bool,
        next_run_at: Option<DateTime<Utc>>,
    ) -> DomainResult<Option<RecurringInvoice>> {
        let row = sqlx::query(concat!(
            "UPDATE recurring_invoices SET active = $3, next_run_at = $4, updated_at = now() \
             WHERE owner_id = $1 AND id = $2 RETURNING ",
            columns!()
        ))
        .bind(owner_id)
        .bind(id)
        .bind(active)
        .bind(next_run_at)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_row).transpose()
    }

    async fn set_auto_send(
        &self,
        owner_id: i64,
        id: i64,
        auto_send: bool,
    ) -> DomainResult<Option<RecurringInvoice>> {
        let row = sqlx::query(concat!(
            "UPDATE recurring_invoices SET auto_send = $3, updated_at = now() \
             WHERE owner_id = $1 AND id = $2 RETURNING ",
            columns!()
        ))
        .bind(owner_id)
        .bind(id)
        .bind(auto_send)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_row).transpose()
    }

    async fn list_runs(
        &self,
        owner_id: i64,
        id: i64,
        limit: i64,
    ) -> DomainResult<Vec<RecurringRun>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            run_columns!(),
            " FROM recurring_invoice_runs r WHERE r.recurring_id = $2 \
             AND EXISTS (SELECT 1 FROM recurring_invoices t WHERE t.id = r.recurring_id \
             AND t.owner_id = $1) \
             ORDER BY r.scheduled_for DESC, r.id DESC LIMIT $3"
        ))
        .bind(owner_id)
        .bind(id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_run).collect()
    }

    async fn claim_due(
        &self,
        now: DateTime<Utc>,
        lease_until: DateTime<Utc>,
    ) -> DomainResult<Option<RecurringInvoice>> {
        // One statement: the row is chosen and leased atomically, and rows
        // another instance is claiming right now are skipped.
        let row = sqlx::query(concat!(
            "UPDATE recurring_invoices SET lease_until = $2 WHERE id = ( \
             SELECT id FROM recurring_invoices WHERE active AND next_run_at <= $1 \
             AND (lease_until IS NULL OR lease_until < $1) \
             ORDER BY next_run_at, id LIMIT 1 FOR UPDATE SKIP LOCKED) \
             RETURNING ",
            columns!()
        ))
        .bind(now)
        .bind(lease_until)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_row).transpose()
    }

    async fn record_run(&self, run: &NewRun) -> DomainResult<Option<RecurringRun>> {
        let row = sqlx::query(concat!(
            "INSERT INTO recurring_invoice_runs (recurring_id, period_key, scheduled_for, status, \
             invoice_id, error, email_status, rate) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (recurring_id, period_key) DO NOTHING RETURNING ",
            run_columns!()
        ))
        .bind(run.recurring_id)
        .bind(&run.period_key)
        .bind(run.scheduled_for)
        .bind(run.status.as_str())
        .bind(run.invoice_id)
        .bind(run.error.as_deref())
        .bind(run.email_status.as_deref())
        .bind(run.rate)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_run).transpose()
    }

    async fn find_run(
        &self,
        recurring_id: i64,
        period_key: &str,
    ) -> DomainResult<Option<RecurringRun>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            run_columns!(),
            " FROM recurring_invoice_runs r WHERE r.recurring_id = $1 AND r.period_key = $2"
        ))
        .bind(recurring_id)
        .bind(period_key)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_run).transpose()
    }

    async fn record_run_with_invoice(
        &self,
        owner_id: i64,
        draft: &InvoiceDraft,
        run: &NewRun,
    ) -> DomainResult<Option<RecurringRun>> {
        let mut transaction = self.pool.begin().await.map_err(failure)?;
        // The run goes first: a concurrent attempt for the same period waits
        // on the unique key until this transaction ends, then inserts nothing.
        // A failed run that never got an invoice is taken over, so a period
        // that failed can still be generated once its cause is gone.
        let inserted = sqlx::query(concat!(
            "INSERT INTO recurring_invoice_runs (recurring_id, period_key, scheduled_for, status, \
             error, email_status, rate) VALUES ($1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (recurring_id, period_key) DO UPDATE SET status = EXCLUDED.status, \
             scheduled_for = EXCLUDED.scheduled_for, error = EXCLUDED.error, \
             email_status = EXCLUDED.email_status, rate = EXCLUDED.rate \
             WHERE recurring_invoice_runs.status = 'failed' \
             AND recurring_invoice_runs.invoice_id IS NULL RETURNING ",
            run_columns!()
        ))
        .bind(run.recurring_id)
        .bind(&run.period_key)
        .bind(run.scheduled_for)
        .bind(run.status.as_str())
        .bind(run.error.as_deref())
        .bind(run.email_status.as_deref())
        .bind(run.rate)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(failure)?;
        let Some(inserted) = inserted else {
            return Ok(None);
        };
        let run_id: i64 = inserted.try_get("id").map_err(failure)?;
        let invoice_id = insert_invoice(&mut transaction, owner_id, draft).await?;
        let linked = sqlx::query(concat!(
            "UPDATE recurring_invoice_runs SET invoice_id = $2 WHERE id = $1 RETURNING ",
            run_columns!()
        ))
        .bind(run_id)
        .bind(invoice_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(failure)?;
        transaction.commit().await.map_err(failure)?;
        map_run(&linked).map(Some)
    }

    async fn set_run_email_status(
        &self,
        run_id: i64,
        email_status: &str,
        error: Option<&str>,
    ) -> DomainResult<()> {
        sqlx::query(
            "UPDATE recurring_invoice_runs SET email_status = $2, error = $3 WHERE id = $1",
        )
        .bind(run_id)
        .bind(email_status)
        .bind(error)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(())
    }

    async fn advance(
        &self,
        id: i64,
        next_run_at: Option<DateTime<Utc>>,
        last_run_at: Option<DateTime<Utc>>,
    ) -> DomainResult<()> {
        sqlx::query(
            "UPDATE recurring_invoices SET next_run_at = $2, \
             last_run_at = COALESCE($3, last_run_at), lease_until = NULL WHERE id = $1",
        )
        .bind(id)
        .bind(next_run_at)
        .bind(last_run_at)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(())
    }

    async fn postpone(
        &self,
        id: i64,
        held_until: DateTime<Utc>,
        until: DateTime<Utc>,
    ) -> DomainResult<bool> {
        // Guarded by the caller's lease value: a template that lapsed and was
        // claimed (or advanced) by someone else is left alone.
        let moved = sqlx::query(
            "UPDATE recurring_invoices SET lease_until = $3 WHERE id = $1 AND lease_until = $2",
        )
        .bind(id)
        .bind(held_until)
        .bind(until)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(moved.rows_affected() > 0)
    }

    async fn update_failed_run_error(
        &self,
        recurring_id: i64,
        period_key: &str,
        error: &str,
    ) -> DomainResult<bool> {
        let updated = sqlx::query(
            "UPDATE recurring_invoice_runs SET error = $3 WHERE recurring_id = $1 \
             AND period_key = $2 AND status = 'failed' AND invoice_id IS NULL",
        )
        .bind(recurring_id)
        .bind(period_key)
        .bind(error)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(updated.rows_affected() > 0)
    }
}
