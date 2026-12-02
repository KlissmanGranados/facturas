//! The recurring invoice generator: turns a due template into one Pending
//! issued invoice (and, when the template asks for it, emails it), and runs
//! a template on demand.
//!
//! Duplicate prevention has two layers. A template is leased while it is
//! generated (`claim_due`), so two workers never take the same one. And the
//! invoice and its run are written in ONE transaction whose first statement
//! is the run insert under UNIQUE (template, period): a crash leaves neither,
//! a restart or a concurrent worker that reaches the same period waits on the
//! key and then finds it taken, so the period can never yield two invoices.

use std::sync::Arc;

use chrono::{DateTime, Duration, NaiveDate, Utc};

use crate::domain::error::{DomainResult, ErrorCategory, ErrorCode, ErrorParam, Failure};
use crate::domain::invoice::needs_exchange_rate;
use crate::domain::recurring::{NewRun, RecurringInvoice, RecurringRun, RunStatus};
use crate::domain::user::User;

use super::access::AccessService;
use super::exchange_rates::ExchangeRateService;
use super::invoice_mail::InvoiceMailService;
use super::invoices::InvoiceService;
use super::ports::{Clock, InvoiceView, RecurringInvoiceRepository};

/// How long a worker holds a template while it generates it.
pub const GENERATION_LEASE_SECONDS: i64 = 300;
/// A stored rate older than this is not used for a new invoice.
const MAX_RATE_AGE: Duration = Duration::hours(24);
const MAX_ERROR_LEN: usize = 500;
const EMAIL_SENT: &str = "sent";
const EMAIL_FAILED: &str = "failed";
/// Nothing to attach (no PDF and no flagged files): no email was attempted.
const EMAIL_SKIPPED: &str = "skipped";
const SKIP_NOTHING_TO_SEND: &str = "nothing_to_send";

/// The outcome of a manual generation.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedRun {
    pub run: RecurringRun,
    pub invoice: Option<InvoiceView>,
}

pub struct RecurringGenerator {
    access: Arc<AccessService>,
    recurring: Arc<dyn RecurringInvoiceRepository>,
    invoices: Arc<InvoiceService>,
    mail: Arc<InvoiceMailService>,
    rates: Arc<ExchangeRateService>,
    clock: Arc<dyn Clock>,
}

impl RecurringGenerator {
    pub fn new(
        access: Arc<AccessService>,
        recurring: Arc<dyn RecurringInvoiceRepository>,
        invoices: Arc<InvoiceService>,
        mail: Arc<InvoiceMailService>,
        rates: Arc<ExchangeRateService>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            access,
            recurring,
            invoices,
            mail,
            rates,
            clock,
        }
    }

    /// One worker step: claims one due template and generates it. `false`
    /// when none was due. A failure inside one template is logged, never
    /// propagated, so the others are still served; a template that failed
    /// for an unexpected reason keeps its lease and is retried when it lapses.
    pub async fn run_once(&self, now: DateTime<Utc>) -> DomainResult<bool> {
        let lease_until = now + Duration::seconds(GENERATION_LEASE_SECONDS);
        let Some(template) = self.recurring.claim_due(now, lease_until).await? else {
            return Ok(false);
        };
        if let Err(failure) = self.generate_due(&template, now).await {
            tracing::warn!(
                recurring_id = template.id,
                code = %failure.code,
                "recurring invoice generation failed; it will be retried"
            );
        }
        Ok(true)
    }

    /// Generates the template's invoice right now as an extra run that does
    /// not move its schedule. Allowed while the template is paused.
    pub async fn generate_now(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
    ) -> DomainResult<GeneratedRun> {
        self.access.require_write(actor, account_id).await?;
        let template = self
            .recurring
            .find(account_id, id)
            .await?
            .ok_or(ErrorCode::RecurringNotFound)?;
        let now = self.clock.now();
        let key = manual_period_key(now)?;
        let date = local_date(&template, now);
        let mut run = self
            .issue(&template, key, now, date, now)
            .await?
            .ok_or_else(|| Failure::internal("manual run was already recorded"))?;
        if template.auto_send {
            run = self.send(&template, run).await;
        }
        let invoice = match run.invoice_id {
            Some(invoice_id) => Some(self.invoices.get_unchecked(account_id, invoice_id).await?),
            None => None,
        };
        Ok(GeneratedRun { run, invoice })
    }

    async fn generate_due(
        &self,
        template: &RecurringInvoice,
        now: DateTime<Utc>,
    ) -> DomainResult<()> {
        let schedule = &template.schedule;
        let latest = template
            .next_run_at
            .and_then(|due| schedule.latest_due(due, now));
        if let Some(scheduled_for) = latest {
            // Missed periods collapse into the latest one (the skipped ones
            // are not recorded).
            let key = schedule.period_key(scheduled_for);
            let date = local_date(template, scheduled_for);
            match self
                .issue(template, key.clone(), scheduled_for, date, now)
                .await
            {
                Ok(Some(run)) => {
                    if template.auto_send {
                        self.send(template, run).await;
                    }
                }
                Ok(None) => {
                    tracing::info!(
                        recurring_id = template.id,
                        period = key,
                        "period already generated"
                    );
                    // A crash between the commit and the send leaves a run
                    // whose invoice was never emailed: finish it. The send
                    // is idempotent (emailed_at + the atomic claim).
                    if template.auto_send
                        && let Some(run) = self.recurring.find_run(template.id, &key).await?
                        && run.invoice_id.is_some()
                        && run.email_status.as_deref() != Some(EMAIL_SENT)
                    {
                        self.send(template, run).await;
                    }
                }
                // The number clashed with a legacy one: record nothing and
                // keep the lease and the schedule, so the same period is
                // retried when the lease lapses.
                Err(failure) if failure.code == ErrorCode::InvoiceNumberDuplicated => {
                    return Err(failure);
                }
                Err(failure) if failure.code.category() == ErrorCategory::Internal => {
                    return Err(failure);
                }
                Err(failure) => {
                    self.record_failure(template, key, scheduled_for, &failure)
                        .await?;
                }
            }
        }
        // A template past its end date has no next run and stops here.
        self.recurring
            .advance(template.id, schedule.next_run_after(now), Some(now))
            .await
    }

    async fn record_failure(
        &self,
        template: &RecurringInvoice,
        period_key: String,
        scheduled_for: DateTime<Utc>,
        failure: &Failure,
    ) -> DomainResult<()> {
        tracing::warn!(
            recurring_id = template.id,
            period = period_key,
            code = %failure.code,
            "recurring invoice not generated"
        );
        self.recurring
            .record_run(&NewRun {
                recurring_id: template.id,
                period_key,
                scheduled_for,
                status: RunStatus::Failed,
                invoice_id: None,
                error: Some(failure.code.as_str().to_string()),
                email_status: None,
                rate: None,
            })
            .await?;
        Ok(())
    }

    /// Creates the invoice and records its run atomically; `None` when the
    /// period already has a run.
    async fn issue(
        &self,
        template: &RecurringInvoice,
        period_key: String,
        scheduled_for: DateTime<Utc>,
        date: NaiveDate,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<RecurringRun>> {
        let (rate, source) = self.rate_for(template, now).await?;
        // The rate is recorded whenever one was used; a single-currency
        // template needs none and records `None`.
        let used_rate = needs_exchange_rate(
            &template.template.currency_code,
            &template.template.rate_currency_code,
        )
        .then_some(rate);
        let new_run = NewRun {
            recurring_id: template.id,
            period_key,
            scheduled_for,
            status: RunStatus::Created,
            invoice_id: None,
            error: None,
            email_status: None,
            rate: used_rate,
        };
        self.try_issue(template, date, rate, source, &new_run).await
    }

    /// The number is assigned inside the insert transaction, so concurrent
    /// creations cannot collide. A `InvoiceNumberDuplicated` can then only come
    /// from a legacy number that clashes with the sequence; retrying would hit
    /// the same number again (the failed transaction rolls the counter back),
    /// so it propagates and the period is retried on the next tick.
    async fn try_issue(
        &self,
        template: &RecurringInvoice,
        date: NaiveDate,
        rate: f64,
        source: Option<&str>,
        new_run: &NewRun,
    ) -> DomainResult<Option<RecurringRun>> {
        let mut input = template.template.to_input_in(
            template.amounts_in,
            template.fiscal,
            String::new(),
            date,
            template.client_id,
            rate,
        );
        input.exchange_rate_source = source.map(str::to_string);
        input.attach_pdf = Some(template.attach_pdf);
        let draft = self
            .invoices
            .generated_draft(template.account_id, input, template.id)
            .await?;
        self.recurring
            .record_run_with_invoice(template.account_id, &draft, new_run)
            .await
    }

    /// The rate for the invoice (1 for a single-currency template, otherwise
    /// the latest stored or live quote, which must be recent) and the code of
    /// the source it came from (`None` when no rate was needed).
    async fn rate_for(
        &self,
        template: &RecurringInvoice,
        now: DateTime<Utc>,
    ) -> DomainResult<(f64, Option<&'static str>)> {
        let content = &template.template;
        if !needs_exchange_rate(&content.currency_code, &content.rate_currency_code) {
            return Ok((1.0, None));
        }
        let (pair, outcome) = self
            .rates
            .suggest(&content.rate_currency_code, &content.currency_code)
            .await?;
        match outcome {
            Ok(quote)
                if quote.rate.is_finite()
                    && quote.rate > 0.0
                    && now - quote.fetched_at <= MAX_RATE_AGE =>
            {
                Ok((quote.rate, Some(pair.source().api_code())))
            }
            _ => Err(Failure::new(ErrorCode::RecurringRateUnavailable)
                .with(ErrorParam::From, pair.from())
                .with(ErrorParam::To, pair.to())),
        }
    }

    /// Emails the generated invoice and records how it went on the run. A
    /// failure never touches the invoice.
    async fn send(&self, template: &RecurringInvoice, mut run: RecurringRun) -> RecurringRun {
        let Some(invoice_id) = run.invoice_id else {
            return run;
        };
        let (status, error) = match self
            .mail
            .send_automatic(template.account_id, invoice_id)
            .await
        {
            Ok(_) => (EMAIL_SENT, None),
            Err(failure) if failure.code == ErrorCode::InvoiceEmailNothingToSend => {
                (EMAIL_SKIPPED, Some(SKIP_NOTHING_TO_SEND.to_string()))
            }
            Err(failure) => {
                tracing::warn!(
                    recurring_id = template.id,
                    invoice_id,
                    code = %failure.code,
                    "automatic invoice email failed"
                );
                (EMAIL_FAILED, Some(describe(&failure)))
            }
        };
        match self
            .recurring
            .set_run_email_status(run.id, status, error.as_deref())
            .await
        {
            Ok(()) => {
                run.email_status = Some(status.to_string());
                run.error = error;
            }
            Err(failure) => tracing::warn!(
                recurring_id = template.id,
                code = %failure.code,
                "email outcome of a run could not be stored"
            ),
        }
        run
    }
}

/// A key unique per click: the instant plus a random suffix, so two manual
/// runs in the same millisecond never collide.
fn manual_period_key(now: DateTime<Utc>) -> DomainResult<String> {
    let mut bytes = [0_u8; 4];
    getrandom::fill(&mut bytes).map_err(Failure::internal)?;
    let suffix: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "manual-{}-{suffix}",
        now.format("%Y%m%dT%H%M%S%3fZ")
    ))
}

fn local_date(template: &RecurringInvoice, instant: DateTime<Utc>) -> NaiveDate {
    instant
        .with_timezone(&template.schedule.timezone)
        .date_naive()
}

/// Why an email failed: the (already redacted) delivery reason, or the error
/// code when there is none.
fn describe(failure: &Failure) -> String {
    failure
        .param(ErrorParam::Reason)
        .filter(|reason| !reason.is_empty())
        .map_or_else(|| failure.code.as_str().to_string(), str::to_string)
        .chars()
        .take(MAX_ERROR_LEN)
        .collect()
}
