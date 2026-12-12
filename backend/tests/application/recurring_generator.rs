//! The recurring invoice generator against in-memory adapters and a fake clock.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use facturas_backend::application::exchange_rates::ExchangeRateService;
use facturas_backend::application::ports::{
    Clock, ExchangeRateRepository, InvoiceRepository, RecurringInvoiceRepository,
};
use facturas_backend::application::recurring_generator::{
    GENERATION_LEASE_SECONDS, RecurringGenerator,
};
use facturas_backend::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use facturas_backend::domain::exchange_rate::{CurrencyPair, RateQuote, RateSource};
use facturas_backend::domain::invoice::{
    EmailMode, InvoiceDirection, InvoiceDraft, InvoiceItemInput, InvoiceStatus,
};
use facturas_backend::domain::recurring::{
    AmountsIn, NewRun, RecurringDraft, RecurringInput, RecurringInvoice, RecurringRun, RunStatus,
};

use crate::fakes::{Memory, NoRates};
use crate::{World, client_input, shared_world};

fn utc(y: i32, m: u32, d: u32, h: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap()
}

struct FakeClock(Mutex<DateTime<Utc>>);

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}

/// The newest stored quote per (from, to) pair; an unknown pair has none.
struct FixedRates(Mutex<HashMap<(String, String), RateQuote>>);

impl FixedRates {
    /// The one pair the fixtures use: units of invoice currency per 1 unit of
    /// rate currency (VES per 1 USD).
    fn key() -> (String, String) {
        ("USD".into(), "VES".into())
    }
}

#[async_trait]
impl ExchangeRateRepository for FixedRates {
    async fn insert(&self, _: RateSource, _: &RateQuote) -> DomainResult<()> {
        Ok(())
    }
    async fn latest(&self, pair: &CurrencyPair) -> DomainResult<Option<RateQuote>> {
        let key = (pair.from().to_string(), pair.to().to_string());
        Ok(self.0.lock().unwrap().get(&key).cloned())
    }
    async fn is_empty(&self) -> DomainResult<bool> {
        Ok(self.0.lock().unwrap().is_empty())
    }
    async fn history(
        &self,
        _: &CurrencyPair,
        _: DateTime<Utc>,
        _: DateTime<Utc>,
    ) -> DomainResult<Vec<RateQuote>> {
        Ok(Vec::new())
    }
}

#[derive(Default)]
struct Store {
    templates: Vec<RecurringInvoice>,
    runs: Vec<RecurringRun>,
    drafts: Vec<InvoiceDraft>,
    leases: HashMap<i64, DateTime<Utc>>,
    /// How many invoice creations still fail with a duplicated number.
    number_conflicts: usize,
}

/// Templates and runs in memory; invoices go to the shared `Memory`.
struct FakeRecurring {
    memory: Memory,
    store: Mutex<Store>,
}

impl FakeRecurring {
    fn template(&self, id: i64) -> RecurringInvoice {
        let store = self.store.lock().unwrap();
        store.templates.iter().find(|t| t.id == id).unwrap().clone()
    }

    fn runs(&self) -> Vec<RecurringRun> {
        self.store.lock().unwrap().runs.clone()
    }

    fn drafts(&self) -> Vec<InvoiceDraft> {
        self.store.lock().unwrap().drafts.clone()
    }
}

#[async_trait]
impl RecurringInvoiceRepository for FakeRecurring {
    async fn list(&self, _: i64, _: Option<i64>) -> DomainResult<Vec<RecurringInvoice>> {
        unimplemented!()
    }
    async fn find(&self, owner: i64, id: i64) -> DomainResult<Option<RecurringInvoice>> {
        let store = self.store.lock().unwrap();
        Ok(store
            .templates
            .iter()
            .find(|t| t.account_id == owner && t.id == id)
            .cloned())
    }
    async fn create(
        &self,
        _: i64,
        _: &RecurringDraft,
        _: Option<DateTime<Utc>>,
    ) -> DomainResult<RecurringInvoice> {
        unimplemented!()
    }
    async fn update(
        &self,
        _: i64,
        _: i64,
        _: &RecurringDraft,
        _: Option<DateTime<Utc>>,
    ) -> DomainResult<Option<RecurringInvoice>> {
        unimplemented!()
    }
    async fn delete(&self, _: i64, _: i64) -> DomainResult<bool> {
        unimplemented!()
    }
    async fn set_active(
        &self,
        _: i64,
        _: i64,
        _: bool,
        _: Option<DateTime<Utc>>,
    ) -> DomainResult<Option<RecurringInvoice>> {
        unimplemented!()
    }
    async fn set_auto_send(
        &self,
        _: i64,
        _: i64,
        _: bool,
    ) -> DomainResult<Option<RecurringInvoice>> {
        unimplemented!()
    }
    async fn list_runs(&self, _: i64, _: i64, _: i64) -> DomainResult<Vec<RecurringRun>> {
        unimplemented!()
    }
    async fn claim_due(
        &self,
        now: DateTime<Utc>,
        lease_until: DateTime<Utc>,
    ) -> DomainResult<Option<RecurringInvoice>> {
        let mut store = self.store.lock().unwrap();
        let found = store
            .templates
            .iter()
            .find(|t| {
                t.active
                    && t.next_run_at.is_some_and(|next| next <= now)
                    && store.leases.get(&t.id).is_none_or(|lease| *lease < now)
            })
            .cloned();
        if let Some(template) = &found {
            store.leases.insert(template.id, lease_until);
        }
        Ok(found)
    }
    async fn record_run(&self, run: &NewRun) -> DomainResult<Option<RecurringRun>> {
        Ok(self.insert_run(run, None))
    }
    async fn find_run(&self, id: i64, period_key: &str) -> DomainResult<Option<RecurringRun>> {
        let store = self.store.lock().unwrap();
        Ok(store
            .runs
            .iter()
            .find(|r| r.recurring_id == id && r.period_key == period_key)
            .cloned())
    }
    async fn record_run_with_invoice(
        &self,
        owner_id: i64,
        draft: &InvoiceDraft,
        run: &NewRun,
    ) -> DomainResult<Option<RecurringRun>> {
        {
            let mut store = self.store.lock().unwrap();
            if store.number_conflicts > 0 {
                store.number_conflicts -= 1;
                return Err(Failure::new(ErrorCode::InvoiceNumberDuplicated)
                    .with(ErrorParam::Number, "000001"));
            }
        }
        // Like the SQL: a failed run without an invoice is taken over.
        let revivable = {
            let store = self.store.lock().unwrap();
            store.runs.iter().position(|r| {
                r.recurring_id == run.recurring_id
                    && r.period_key == run.period_key
                    && r.status == RunStatus::Failed
                    && r.invoice_id.is_none()
            })
        };
        if revivable.is_none() && self.has_period(run) {
            return Ok(None);
        }
        let invoice_id = self.memory.create(owner_id, draft).await?;
        let mut store = self.store.lock().unwrap();
        store.drafts.push(draft.clone());
        if let Some(index) = revivable {
            let stored = &mut store.runs[index];
            stored.status = run.status;
            stored.scheduled_for = run.scheduled_for;
            stored.error = run.error.clone();
            stored.email_status = run.email_status.clone();
            stored.rate = run.rate;
            stored.invoice_id = Some(invoice_id);
            return Ok(Some(stored.clone()));
        }
        drop(store);
        Ok(self.insert_run(run, Some(invoice_id)))
    }
    async fn set_run_email_status(
        &self,
        run_id: i64,
        email_status: &str,
        error: Option<&str>,
    ) -> DomainResult<()> {
        let mut store = self.store.lock().unwrap();
        let run = store.runs.iter_mut().find(|r| r.id == run_id).unwrap();
        run.email_status = Some(email_status.to_string());
        run.error = error.map(str::to_string);
        Ok(())
    }
    async fn advance(
        &self,
        id: i64,
        next_run_at: Option<DateTime<Utc>>,
        last_run_at: Option<DateTime<Utc>>,
    ) -> DomainResult<()> {
        let mut store = self.store.lock().unwrap();
        let template = store.templates.iter_mut().find(|t| t.id == id).unwrap();
        template.next_run_at = next_run_at;
        template.last_run_at = last_run_at.or(template.last_run_at);
        store.leases.remove(&id);
        Ok(())
    }
    async fn postpone(
        &self,
        id: i64,
        held_until: DateTime<Utc>,
        until: DateTime<Utc>,
    ) -> DomainResult<bool> {
        let mut store = self.store.lock().unwrap();
        if store.leases.get(&id) != Some(&held_until) {
            return Ok(false);
        }
        store.leases.insert(id, until);
        Ok(true)
    }
    async fn update_failed_run_error(
        &self,
        recurring_id: i64,
        period_key: &str,
        error: &str,
    ) -> DomainResult<bool> {
        let mut store = self.store.lock().unwrap();
        let run = store.runs.iter_mut().find(|r| {
            r.recurring_id == recurring_id
                && r.period_key == period_key
                && r.status == RunStatus::Failed
                && r.invoice_id.is_none()
        });
        Ok(run.is_some_and(|run| {
            run.error = Some(error.to_string());
            true
        }))
    }
}

impl FakeRecurring {
    fn has_period(&self, run: &NewRun) -> bool {
        let store = self.store.lock().unwrap();
        store
            .runs
            .iter()
            .any(|r| r.recurring_id == run.recurring_id && r.period_key == run.period_key)
    }

    fn insert_run(&self, run: &NewRun, invoice_id: Option<i64>) -> Option<RecurringRun> {
        if self.has_period(run) {
            return None;
        }
        let mut store = self.store.lock().unwrap();
        let stored = RecurringRun {
            id: i64::try_from(store.runs.len()).unwrap() + 1,
            recurring_id: run.recurring_id,
            period_key: run.period_key.clone(),
            scheduled_for: run.scheduled_for,
            status: run.status,
            invoice_id: invoice_id.or(run.invoice_id),
            error: run.error.clone(),
            email_status: run.email_status.clone(),
            rate: run.rate,
            created_at: run.scheduled_for,
        };
        store.runs.push(stored.clone());
        Some(stored)
    }
}

struct Fixture {
    w: World,
    recurring: Arc<FakeRecurring>,
    generator: RecurringGenerator,
    rates: Arc<FixedRates>,
    client_id: i64,
    template_id: i64,
    now: DateTime<Utc>,
}

/// A client (with billing email), and a weekly Monday 08:00 UTC template
/// whose next run is Monday 7 December 2026.
async fn fixture(now: DateTime<Utc>) -> Fixture {
    let w = shared_world().await;
    let mut client = client_input("Acme", "J-1");
    client.billing_email = "billing@acme.test".into();
    let client = w
        .services
        .clients
        .create(&w.owner, w.owner.id, &client)
        .await
        .unwrap();
    let input = RecurringInput {
        client_id: client.id,
        name: "Retainer".into(),
        currency_code: "VES".into(),
        currency_symbol: "Bs".into(),
        rate_currency_code: "USD".into(),
        rate_currency_symbol: "$".into(),
        items: vec![facturas_backend::domain::invoice::InvoiceItemInput {
            description: "Service".into(),
            quantity: 2.0,
            unit_price: 50.0,
            base_unit_price: None,
        }],
        frequency: "weekly".into(),
        weekday: Some("monday".into()),
        time: "08:00".into(),
        timezone: "UTC".into(),
        start_date: "2026-12-01".into(),
        active: true,
        ..RecurringInput::default()
    };
    let draft = input.prepare(true).unwrap();
    let template = RecurringInvoice {
        sender_id: None,
        mail_template_id: None,
        id: 1,
        account_id: w.owner.id,
        client_id: client.id,
        name: draft.name,
        template: draft.template,
        amounts_in: draft.amounts_in,
        fiscal: draft.fiscal,
        schedule: draft.schedule,
        active: true,
        auto_send: false,
        attach_pdf: draft.attach_pdf,
        cc: draft.cc,
        bcc: draft.bcc,
        next_run_at: Some(utc(2026, 12, 7, 8)),
        last_run_at: None,
        created_at: utc(2026, 12, 1, 0),
        updated_at: utc(2026, 12, 1, 0),
    };
    let recurring = Arc::new(FakeRecurring {
        memory: w.memory.clone(),
        store: Mutex::new(Store {
            templates: vec![template],
            ..Store::default()
        }),
    });
    let clock = Arc::new(FakeClock(Mutex::new(now)));
    let rates = Arc::new(FixedRates(Mutex::new(HashMap::from([(
        FixedRates::key(),
        RateQuote {
            from: "USD".into(),
            to: "VES".into(),
            rate: 41.5,
            source: "BCV".into(),
            source_url: "https://bcv.test".into(),
            fetched_at: now - Duration::hours(1),
        },
    )]))));
    let generator = RecurringGenerator::new(
        w.services.access.clone(),
        recurring.clone(),
        w.services.invoices.clone(),
        w.services.invoice_mail.clone(),
        Arc::new(ExchangeRateService::new(
            Arc::new(NoRates),
            Arc::new(NoRates),
            Arc::new(NoRates),
            rates.clone(),
            clock.clone(),
        )),
        clock,
    );
    Fixture {
        client_id: client.id,
        template_id: 1,
        w,
        recurring,
        generator,
        rates,
        now,
    }
}

impl Fixture {
    async fn invoices(&self) -> Vec<facturas_backend::application::ports::InvoiceView> {
        self.w
            .memory
            .list(
                self.w.owner.id,
                &facturas_backend::domain::invoice::InvoiceFilter::default(),
            )
            .await
            .unwrap()
    }

    /// Puts a fresh quote back (the provider came back).
    fn restore_rate(&self, at: DateTime<Utc>) {
        self.rates.0.lock().unwrap().insert(
            FixedRates::key(),
            RateQuote {
                from: "USD".into(),
                to: "VES".into(),
                rate: 41.5,
                source: "BCV".into(),
                source_url: "https://bcv.test".into(),
                fetched_at: at,
            },
        );
    }

    /// Makes the stored quote that old relative to `now`.
    fn age_rate(&self, age: Duration) {
        let mut rates = self.rates.0.lock().unwrap();
        let quote = rates.get_mut(&FixedRates::key()).unwrap();
        quote.fetched_at = self.now - age;
    }

    /// Turns the template into "1200 USD per item, issued in VES": base
    /// amounts, final currency VES, base currency USD.
    fn make_base(&self, unit_price: f64, quantity: f64, rate: f64) {
        let mut store = self.recurring.store.lock().unwrap();
        let template = &mut store.templates[0];
        template.amounts_in = AmountsIn::Base;
        template.template.currency_code = "VES".into();
        template.template.currency_symbol = "Bs".into();
        template.template.rate_currency_code = "USD".into();
        template.template.rate_currency_symbol = "$".into();
        template.template.items = vec![InvoiceItemInput {
            description: "Servicio mensual".into(),
            quantity,
            unit_price,
            base_unit_price: None,
        }];
        drop(store);
        self.rates
            .0
            .lock()
            .unwrap()
            .get_mut(&FixedRates::key())
            .unwrap()
            .rate = rate;
    }

    fn set_attach_pdf(&self, on: bool) {
        let mut store = self.recurring.store.lock().unwrap();
        store.templates[0].attach_pdf = on;
    }

    fn set_auto_send(&self, on: bool) {
        let mut store = self.recurring.store.lock().unwrap();
        store.templates[0].auto_send = on;
    }
}

#[tokio::test]
async fn a_due_template_generates_one_pending_numbered_invoice_with_the_rate() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    // A manual invoice already exists (it takes 000001): the generated one
    // continues the same fiscal sequence.
    f.w.services
        .invoices
        .create(
            &f.w.owner,
            f.w.owner.id,
            crate::invoice_input("000007", f.client_id),
        )
        .await
        .unwrap();

    assert!(f.generator.run_once(f.now).await.unwrap());
    let invoices = f.invoices().await;
    let generated = invoices
        .iter()
        .find(|v| v.invoice.invoice_number == "000002")
        .expect("the next number");
    assert_eq!(invoices.len(), 2);
    let invoice = &generated.invoice;
    assert_eq!(invoice.status, InvoiceStatus::Pending);
    assert_eq!(invoice.direction, InvoiceDirection::Issued);
    assert_eq!(invoice.exchange_rate, 41.5);
    assert_eq!(invoice.exchange_rate_source.as_deref(), Some("bcv"));
    assert_eq!(invoice.date, NaiveDate::from_ymd_opt(2026, 12, 7).unwrap());
    assert_eq!(invoice.client_id, f.client_id);
    assert_eq!(
        f.recurring.drafts()[0].recurring_invoice_id,
        Some(f.template_id)
    );

    let runs = f.recurring.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, RunStatus::Created);
    assert_eq!(runs[0].period_key, "2026-12-07");
    assert_eq!(runs[0].invoice_id, Some(invoice.id));
    let template = f.recurring.template(f.template_id);
    assert_eq!(template.next_run_at, Some(utc(2026, 12, 14, 8)));
    assert_eq!(template.last_run_at, Some(f.now));

    // Nothing else is due: a second tick generates nothing.
    assert!(!f.generator.run_once(f.now).await.unwrap());
    assert_eq!(f.invoices().await.len(), 2);
}

#[tokio::test]
async fn a_ves_template_referenced_to_usdt_records_the_binance_p2p_source() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    {
        let mut store = f.recurring.store.lock().unwrap();
        let template = &mut store.templates[0];
        template.template.rate_currency_code = "USDT".into();
        template.template.rate_currency_symbol = "₮".into();
    }
    f.rates.0.lock().unwrap().insert(
        ("USDT".into(), "VES".into()),
        RateQuote {
            from: "USDT".into(),
            to: "VES".into(),
            rate: 1084.5,
            source: "Binance P2P".into(),
            source_url: "https://p2p.test".into(),
            fetched_at: f.now - Duration::minutes(5),
        },
    );
    assert!(f.generator.run_once(f.now).await.unwrap());
    let invoices = f.invoices().await;
    let invoice = &invoices.last().unwrap().invoice;
    assert_eq!(invoice.exchange_rate, 1084.5);
    assert_eq!(invoice.exchange_rate_source.as_deref(), Some("binance_p2p"));
}

#[tokio::test]
async fn a_single_currency_template_records_no_rate_source() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    {
        let mut store = f.recurring.store.lock().unwrap();
        let template = &mut store.templates[0];
        template.template.rate_currency_code = "VES".into();
        template.template.rate_currency_symbol = "Bs".into();
    }
    assert!(f.generator.run_once(f.now).await.unwrap());
    let invoices = f.invoices().await;
    assert_eq!(invoices.last().unwrap().invoice.exchange_rate_source, None);
}

#[tokio::test]
async fn three_missed_periods_generate_one_invoice_and_the_next_run_is_in_the_future() {
    let now = utc(2026, 12, 22, 9);
    let f = fixture(now).await;
    f.age_rate(Duration::hours(2));
    assert!(f.generator.run_once(now).await.unwrap());
    assert!(!f.generator.run_once(now).await.unwrap());
    let invoices = f.invoices().await;
    assert_eq!(invoices.len(), 1);
    // The latest missed Monday (21st), not the first (7th).
    assert_eq!(
        invoices[0].invoice.date,
        NaiveDate::from_ymd_opt(2026, 12, 21).unwrap()
    );
    assert_eq!(f.recurring.runs()[0].period_key, "2026-12-21");
    let next = f.recurring.template(f.template_id).next_run_at.unwrap();
    assert!(next > now);
    assert_eq!(next, utc(2026, 12, 28, 8));
}

#[tokio::test]
async fn a_rate_outage_keeps_the_period_and_a_later_cycle_generates_it() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.rates.0.lock().unwrap().clear();
    assert!(f.generator.run_once(f.now).await.unwrap());
    // The outage is visible on the run, but the schedule did not move.
    assert!(f.invoices().await.is_empty());
    let runs = f.recurring.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, RunStatus::Failed);
    assert_eq!(runs[0].error.as_deref(), Some("recurring.rate_unavailable"));
    assert_eq!(runs[0].invoice_id, None);
    assert_eq!(
        f.recurring.template(f.template_id).next_run_at,
        Some(utc(2026, 12, 7, 8))
    );
    // The provider comes back; once the lease lapses the SAME period is made.
    let later = f.now + Duration::seconds(GENERATION_LEASE_SECONDS + 1);
    f.restore_rate(later - Duration::hours(1));
    assert!(f.generator.run_once(later).await.unwrap());
    let runs = f.recurring.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, RunStatus::Created);
    assert_eq!(runs[0].error, None);
    assert_eq!(runs[0].period_key, "2026-12-07");
    assert!(runs[0].invoice_id.is_some());
    assert_eq!(runs[0].rate, Some(41.5));
    assert_eq!(f.invoices().await.len(), 1);
    assert_eq!(
        f.recurring.template(f.template_id).next_run_at,
        Some(utc(2026, 12, 14, 8))
    );
}

#[tokio::test]
async fn a_stale_rate_is_not_used() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.age_rate(Duration::days(3));
    f.generator.run_once(f.now).await.unwrap();
    assert!(f.invoices().await.is_empty());
    assert_eq!(f.recurring.runs()[0].status, RunStatus::Failed);
}

#[tokio::test]
async fn auto_send_emails_the_invoice_once_and_records_it() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.set_auto_send(true);
    f.generator.run_once(f.now).await.unwrap();
    let mails: Vec<_> =
        f.w.memory
            .mails()
            .into_iter()
            .filter(|m| m.to == "billing@acme.test")
            .collect();
    assert_eq!(mails.len(), 1);
    assert!(mails[0].attachments.len() == 1);
    let run = &f.recurring.runs()[0];
    assert_eq!(run.email_status.as_deref(), Some("sent"));
    assert_eq!(run.error, None);
    let id = run.invoice_id.unwrap();
    let email = f.w.memory.invoice_email(f.w.owner.id, id);
    assert!(email.emailed_at.is_some());
    assert_eq!(email.mode, Some(EmailMode::Automatic));
}

#[tokio::test]
async fn without_auto_send_no_email_is_sent() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.generator.run_once(f.now).await.unwrap();
    assert!(f.w.memory.mails().is_empty());
    assert_eq!(f.recurring.runs()[0].email_status, None);
}

#[tokio::test]
async fn a_failed_email_keeps_the_invoice_and_is_recorded_on_the_run() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.set_auto_send(true);
    f.w.memory.fail_next_mails(vec![
        Failure::new(ErrorCode::EmailSendFailed).with(ErrorParam::Reason, "mailbox full"),
    ]);
    f.generator.run_once(f.now).await.unwrap();
    assert_eq!(f.invoices().await.len(), 1);
    let run = &f.recurring.runs()[0];
    assert_eq!(run.status, RunStatus::Created);
    assert_eq!(run.email_status.as_deref(), Some("failed"));
    assert!(run.error.is_some());
    assert!(run.invoice_id.is_some());
}

#[tokio::test]
async fn an_automatic_send_with_an_unknown_outcome_leaves_the_invoice_unconfirmed_and_is_not_resent()
 {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.set_auto_send(true);
    f.w.memory.fail_next_mails(vec![
        Failure::new(ErrorCode::EmailSendFailed)
            .with(ErrorParam::Reason, "network error: connection reset")
            .with_unknown_outcome(),
    ]);
    f.generator.run_once(f.now).await.unwrap();
    let run = &f.recurring.runs()[0];
    assert_eq!(run.status, RunStatus::Created);
    assert_eq!(run.email_status.as_deref(), Some("failed"));
    assert_eq!(
        run.error.as_deref(),
        Some("network error: connection reset")
    );
    let invoice_id = run.invoice_id.unwrap();
    let state =
        f.w.services
            .invoices
            .get(&f.w.owner, f.w.owner.id, invoice_id)
            .await
            .unwrap()
            .email;
    assert!(state.attempt_started_at.is_some(), "{state:?}");
    assert!(state.is_unconfirmed(Utc::now()), "{state:?}");
    // A later cycle over the same period (the schedule is made due again)
    // does not send it: the run now says why.
    {
        let mut store = f.recurring.store.lock().unwrap();
        store.templates[0].next_run_at = Some(utc(2026, 12, 7, 8));
        store.leases.clear();
    }
    f.generator.run_once(f.now).await.unwrap();
    f.generator
        .run_once(f.now + Duration::days(1))
        .await
        .unwrap();
    assert!(f.w.memory.mails().is_empty());
    let run = &f.recurring.runs()[0];
    assert_eq!(run.email_status.as_deref(), Some("failed"));
    assert_eq!(run.error.as_deref(), Some("invoice.email_unconfirmed"));
    assert_eq!(f.recurring.runs().len(), 1);
}

#[tokio::test]
async fn a_billing_email_removed_since_saving_fails_the_email_not_the_invoice() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.set_auto_send(true);
    let mut client = client_input("Acme", "J-1");
    client.billing_email = String::new();
    f.w.services
        .clients
        .update(&f.w.owner, f.w.owner.id, f.client_id, &client)
        .await
        .unwrap();
    f.generator.run_once(f.now).await.unwrap();
    assert_eq!(f.invoices().await.len(), 1);
    let run = &f.recurring.runs()[0];
    assert_eq!(run.email_status.as_deref(), Some("failed"));
    assert_eq!(run.error.as_deref(), Some("invoice.billing_email_missing"));
    assert!(f.w.memory.mails().is_empty());
}

#[tokio::test]
async fn a_template_past_its_end_date_generates_nothing_and_stops() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    {
        let mut store = f.recurring.store.lock().unwrap();
        store.templates[0].schedule.end_date = NaiveDate::from_ymd_opt(2026, 12, 1);
    }
    assert!(f.generator.run_once(f.now).await.unwrap());
    assert!(f.invoices().await.is_empty());
    assert!(f.recurring.runs().is_empty());
    assert_eq!(f.recurring.template(f.template_id).next_run_at, None);
}

#[tokio::test]
async fn a_paused_template_is_not_claimed() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.recurring.store.lock().unwrap().templates[0].active = false;
    assert!(!f.generator.run_once(f.now).await.unwrap());
    assert!(f.invoices().await.is_empty());
}

#[tokio::test]
async fn generating_now_adds_a_manual_run_without_moving_the_schedule() {
    let f = fixture(utc(2026, 12, 3, 9)).await;
    let before = f.recurring.template(f.template_id).next_run_at;
    // Paused templates may still be generated by hand.
    f.recurring.store.lock().unwrap().templates[0].active = false;
    let generated = f
        .generator
        .generate_now(&f.w.owner, f.w.owner.id, f.template_id)
        .await
        .unwrap();
    assert!(
        generated
            .run
            .period_key
            .starts_with("manual-20261203T090000")
    );
    assert_eq!(generated.run.status, RunStatus::Created);
    let invoice = generated.invoice.expect("the invoice");
    assert_eq!(invoice.invoice.status, InvoiceStatus::Pending);
    assert_eq!(invoice.invoice.exchange_rate, 41.5);
    assert_eq!(f.recurring.template(f.template_id).next_run_at, before);
}

#[tokio::test]
async fn generating_now_needs_a_rate_and_an_owner() {
    let f = fixture(utc(2026, 12, 3, 9)).await;
    f.rates.0.lock().unwrap().clear();
    let failure = f
        .generator
        .generate_now(&f.w.owner, f.w.owner.id, f.template_id)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::RecurringRateUnavailable);
    assert!(f.invoices().await.is_empty());
    assert!(f.recurring.runs().is_empty());
    let denied = f
        .generator
        .generate_now(&f.w.reader, f.w.owner.id, f.template_id)
        .await
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::AccessReadOnly);
    let missing = f
        .generator
        .generate_now(&f.w.owner, f.w.owner.id, 99)
        .await
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::RecurringNotFound);
}

#[tokio::test]
async fn manual_creations_continue_the_fiscal_sequence_the_generator_uses() {
    let w = shared_world().await;
    let client = w
        .services
        .clients
        .create(&w.owner, w.owner.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    for expected in ["000001", "000002"] {
        let created = w
            .services
            .invoices
            .create(&w.owner, w.owner.id, crate::invoice_input("", client.id))
            .await
            .unwrap();
        assert_eq!(created.invoice.invoice_number, expected);
    }
    assert_eq!(
        w.services
            .invoices
            .next_number(&w.owner, w.owner.id, InvoiceDirection::Issued, true)
            .await
            .unwrap(),
        "000003"
    );
    let created = w
        .services
        .invoices
        .create(&w.owner, w.owner.id, crate::invoice_input("", client.id))
        .await
        .unwrap();
    assert_eq!(created.invoice.invoice_number, "000003");
    assert_eq!(created.recurring_invoice_id, None);
}

#[tokio::test]
async fn a_crash_after_the_commit_still_sends_the_automatic_email_once() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    // The run and invoice were committed, the process died before the send.
    f.generator.run_once(f.now).await.unwrap();
    assert!(f.w.memory.mails().is_empty());
    {
        let mut store = f.recurring.store.lock().unwrap();
        store.templates[0].auto_send = true;
        store.templates[0].next_run_at = Some(utc(2026, 12, 7, 8));
        store.leases.clear();
    }
    f.generator.run_once(f.now).await.unwrap();
    let count = |f: &Fixture| {
        f.w.memory
            .mails()
            .into_iter()
            .filter(|m| m.to == "billing@acme.test")
            .count()
    };
    assert_eq!(count(&f), 1);
    assert_eq!(f.invoices().await.len(), 1);
    assert_eq!(f.recurring.runs()[0].email_status.as_deref(), Some("sent"));
    // A second pass over the same period sends nothing more.
    {
        let mut store = f.recurring.store.lock().unwrap();
        store.templates[0].next_run_at = Some(utc(2026, 12, 7, 8));
        store.leases.clear();
    }
    f.generator.run_once(f.now).await.unwrap();
    assert_eq!(count(&f), 1);
    assert_eq!(f.invoices().await.len(), 1);
}

#[tokio::test]
async fn an_unconfirmed_invoice_is_never_sent_automatically_and_the_run_shows_it_once() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.generator.run_once(f.now).await.unwrap();
    let invoice_id = f.recurring.runs()[0].invoice_id.unwrap();
    // A first attempt may have been delivered: claimed and marked, never
    // recorded, and its claim has lapsed.
    assert!(
        f.w.memory
            .claim_email(
                f.w.owner.id,
                invoice_id,
                Utc::now(),
                Utc::now() + Duration::minutes(5),
                false
            )
            .await
            .unwrap()
    );
    f.w.memory.lapse_email_claim(f.w.owner.id, invoice_id);
    {
        let mut store = f.recurring.store.lock().unwrap();
        store.templates[0].auto_send = true;
        store.templates[0].next_run_at = Some(utc(2026, 12, 7, 8));
        store.leases.clear();
    }
    f.generator.run_once(f.now).await.unwrap();
    assert!(f.w.memory.mails().is_empty());
    let run = &f.recurring.runs()[0];
    assert_eq!(run.email_status.as_deref(), Some("failed"));
    assert_eq!(run.error.as_deref(), Some("invoice.email_unconfirmed"));
    // The schedule moved on: later cycles do not look at the period again.
    let next = f.recurring.template(f.template_id).next_run_at;
    assert!(next.is_some_and(|next| next > f.now), "{next:?}");
    f.generator.run_once(f.now).await.unwrap();
    f.generator
        .run_once(f.now + Duration::days(1))
        .await
        .unwrap();
    assert!(f.w.memory.mails().is_empty());
    assert_eq!(f.recurring.runs().len(), 1);
}

#[tokio::test]
async fn a_second_worker_finding_the_send_under_way_records_nothing_and_keeps_the_period() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.generator.run_once(f.now).await.unwrap();
    let invoice_id = f.recurring.runs()[0].invoice_id.unwrap();
    // The first worker's lease lapsed while its email is still going out.
    let later = f.now + Duration::seconds(GENERATION_LEASE_SECONDS + 1);
    {
        let mut store = f.recurring.store.lock().unwrap();
        store.templates[0].auto_send = true;
        store.templates[0].next_run_at = Some(utc(2026, 12, 7, 8));
        store.leases.clear();
    }
    assert!(
        f.w.memory
            .claim_email(
                f.w.owner.id,
                invoice_id,
                Utc::now(),
                Utc::now() + Duration::minutes(5),
                false
            )
            .await
            .unwrap()
    );
    assert!(f.generator.run_once(later).await.unwrap());
    assert!(f.w.memory.mails().is_empty());
    let run = &f.recurring.runs()[0];
    assert_eq!(run.email_status, None);
    assert_eq!(run.error, None);
    assert_eq!(
        f.recurring.template(f.template_id).next_run_at,
        Some(utc(2026, 12, 7, 8))
    );
}

#[tokio::test]
async fn a_rate_outage_on_a_created_unsent_period_still_sends_and_advances() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.generator.run_once(f.now).await.unwrap();
    assert!(f.w.memory.mails().is_empty());
    // The period exists but was never emailed (a crash); now the rate is gone.
    f.rates.0.lock().unwrap().clear();
    {
        let mut store = f.recurring.store.lock().unwrap();
        store.templates[0].auto_send = true;
        store.templates[0].next_run_at = Some(utc(2026, 12, 7, 8));
        store.leases.clear();
    }
    assert!(f.generator.run_once(f.now).await.unwrap());
    assert_eq!(f.w.memory.mails().len(), 1);
    let runs = f.recurring.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, RunStatus::Created);
    assert_eq!(runs[0].email_status.as_deref(), Some("sent"));
    assert_eq!(f.invoices().await.len(), 1);
    assert_eq!(
        f.recurring.template(f.template_id).next_run_at,
        Some(utc(2026, 12, 14, 8))
    );
}

#[tokio::test]
async fn a_later_failure_of_the_pending_period_replaces_the_shown_error() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.rates.0.lock().unwrap().clear();
    f.generator.run_once(f.now).await.unwrap();
    assert_eq!(
        f.recurring.runs()[0].error.as_deref(),
        Some("recurring.rate_unavailable")
    );
    // The rate returns but the number now clashes.
    f.restore_rate(f.now);
    f.recurring.store.lock().unwrap().number_conflicts = 1000;
    let later = f.now + Duration::seconds(GENERATION_LEASE_SECONDS + 1);
    f.generator.run_once(later).await.unwrap();
    let runs = f.recurring.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, RunStatus::Failed);
    assert_eq!(runs[0].error.as_deref(), Some("invoice.number_duplicated"));
}

#[tokio::test]
async fn a_late_postpone_does_not_delay_a_template_that_moved_on() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    let claimed_with = f.now + Duration::seconds(GENERATION_LEASE_SECONDS);
    f.recurring
        .claim_due(f.now, claimed_with)
        .await
        .unwrap()
        .unwrap();
    // The lease lapsed, another worker claimed and advanced the template.
    f.recurring
        .advance(f.template_id, Some(utc(2026, 12, 14, 8)), Some(f.now))
        .await
        .unwrap();
    assert!(
        !f.recurring
            .postpone(f.template_id, claimed_with, f.now + Duration::hours(1))
            .await
            .unwrap()
    );
    assert!(f.recurring.store.lock().unwrap().leases.is_empty());
}

#[tokio::test]
async fn two_manual_generations_in_the_same_instant_are_two_runs() {
    let f = fixture(utc(2026, 12, 3, 9)).await;
    let first = f
        .generator
        .generate_now(&f.w.owner, f.w.owner.id, f.template_id)
        .await
        .unwrap();
    let second = f
        .generator
        .generate_now(&f.w.owner, f.w.owner.id, f.template_id)
        .await
        .unwrap();
    assert_ne!(first.run.period_key, second.run.period_key);
    assert!(first.run.period_key.starts_with("manual-"));
    assert!(second.run.period_key.starts_with("manual-"));
    assert_eq!(f.recurring.runs().len(), 2);
    assert_eq!(f.invoices().await.len(), 2);
}

#[tokio::test]
async fn a_permanently_failing_template_shows_a_failed_run_and_backs_off() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    let before = f.recurring.template(f.template_id).next_run_at;
    f.recurring.store.lock().unwrap().number_conflicts = 1000;
    assert!(f.generator.run_once(f.now).await.unwrap());
    // The user sees the failure; nothing was generated and the schedule held.
    let runs = f.recurring.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, RunStatus::Failed);
    assert_eq!(runs[0].error.as_deref(), Some("invoice.number_duplicated"));
    assert_eq!(runs[0].invoice_id, None);
    assert!(f.invoices().await.is_empty());
    assert_eq!(f.recurring.template(f.template_id).next_run_at, before);
    // Not retried when the plain lease would have lapsed, nor soon after.
    let attempts_left = f.recurring.store.lock().unwrap().number_conflicts;
    for minutes in [6, 30, 59] {
        let at = f.now + Duration::minutes(minutes);
        assert!(!f.generator.run_once(at).await.unwrap(), "{minutes} min");
    }
    assert_eq!(
        f.recurring.store.lock().unwrap().number_conflicts,
        attempts_left
    );
    // It is retried later (still failing: still one failed run).
    let retry = f.now + Duration::minutes(61);
    assert!(f.generator.run_once(retry).await.unwrap());
    assert_eq!(
        f.recurring.store.lock().unwrap().number_conflicts,
        attempts_left - 1
    );
    assert_eq!(f.recurring.runs().len(), 1);
    assert_eq!(f.recurring.runs()[0].status, RunStatus::Failed);
}

#[tokio::test]
async fn a_failed_template_generates_its_period_once_the_cause_is_fixed() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.recurring.store.lock().unwrap().number_conflicts = 1000;
    f.generator.run_once(f.now).await.unwrap();
    assert_eq!(f.recurring.runs()[0].status, RunStatus::Failed);
    f.recurring.store.lock().unwrap().number_conflicts = 0;
    let retry = f.now + Duration::minutes(61);
    assert!(f.generator.run_once(retry).await.unwrap());
    let runs = f.recurring.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, RunStatus::Created);
    assert_eq!(runs[0].error, None);
    assert!(runs[0].invoice_id.is_some());
    assert_eq!(f.invoices().await.len(), 1);
    assert_eq!(
        f.recurring.template(f.template_id).next_run_at,
        Some(utc(2026, 12, 14, 8))
    );
}

#[tokio::test]
async fn generating_now_reports_a_persistent_number_conflict_as_a_retryable_error() {
    let f = fixture(utc(2026, 12, 3, 9)).await;
    f.recurring.store.lock().unwrap().number_conflicts = 10;
    let error = f
        .generator
        .generate_now(&f.w.owner, f.w.owner.id, f.template_id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvoiceNumberDuplicated);
    assert!(f.recurring.runs().is_empty());
}

#[tokio::test]
async fn base_amounts_are_converted_to_the_final_currency_with_the_rate() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.make_base(1200.0, 1.0, 40.0);
    assert!(f.generator.run_once(f.now).await.unwrap());
    let invoices = f.invoices().await;
    assert_eq!(invoices.len(), 1);
    let invoice = &invoices[0].invoice;
    assert_eq!(invoice.currency_code, "VES");
    assert_eq!(invoice.rate_currency_code, "USD");
    assert_eq!(invoice.exchange_rate, 40.0);
    assert_eq!(invoice.items.len(), 1);
    assert_eq!(invoice.items[0].description, "Servicio mensual");
    assert_eq!(invoice.items[0].unit_price, 48000.0);
    assert_eq!(invoice.amounts_in, AmountsIn::Base);
    assert_eq!(invoice.items[0].base_unit_price, Some(1200.0));
    assert_eq!(invoice.totals().subtotal, 48000.0);
    // 48000 VES at 40 VES per USD is the 1200 USD the template stands for.
    assert_eq!(invoice.totals().subtotal / invoice.exchange_rate, 1200.0);
    let runs = f.recurring.runs();
    assert_eq!(runs[0].status, RunStatus::Created);
    assert_eq!(runs[0].rate, Some(40.0));
}

#[tokio::test]
async fn base_amounts_are_rounded_to_cents_per_unit_before_the_quantity() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.make_base(33.333, 3.0, 36.5);
    f.generator.run_once(f.now).await.unwrap();
    let invoices = f.invoices().await;
    let invoice = &invoices[0].invoice;
    // 33.333 * 36.5 = 1216.6545 -> 1216.65 per unit; the line is 3 x that.
    assert_eq!(invoice.items[0].unit_price, 1216.65);
    assert_eq!(invoice.totals().subtotal, round2(3.0 * 1216.65));
    assert_eq!(invoice.exchange_rate, 36.5);
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

#[tokio::test]
async fn base_amounts_without_a_fresh_rate_fail_the_run_and_create_no_invoice() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.make_base(1200.0, 1.0, 40.0);
    f.age_rate(Duration::days(3));
    f.generator.run_once(f.now).await.unwrap();
    assert!(f.invoices().await.is_empty());
    let runs = f.recurring.runs();
    assert_eq!(runs[0].status, RunStatus::Failed);
    assert_eq!(runs[0].error.as_deref(), Some("recurring.rate_unavailable"));
    assert_eq!(runs[0].rate, None);

    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.make_base(1200.0, 1.0, 40.0);
    f.rates.0.lock().unwrap().clear();
    f.generator.run_once(f.now).await.unwrap();
    assert!(f.invoices().await.is_empty());
    assert_eq!(f.recurring.runs()[0].status, RunStatus::Failed);
}

#[tokio::test]
async fn generating_now_converts_base_amounts_too() {
    let f = fixture(utc(2026, 12, 3, 9)).await;
    f.make_base(1200.0, 1.0, 40.0);
    let generated = f
        .generator
        .generate_now(&f.w.owner, f.w.owner.id, f.template_id)
        .await
        .unwrap();
    let invoice = generated.invoice.expect("the invoice").invoice;
    assert_eq!(invoice.items[0].unit_price, 48000.0);
    assert_eq!(invoice.exchange_rate, 40.0);
    assert_eq!(generated.run.rate, Some(40.0));
}

#[tokio::test]
async fn invoice_amounts_are_not_converted_and_the_run_records_the_rate() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.generator.run_once(f.now).await.unwrap();
    let invoices = f.invoices().await;
    let invoice = &invoices[0].invoice;
    assert_eq!(invoice.currency_code, "VES");
    assert_eq!(invoice.rate_currency_code, "USD");
    assert_eq!(invoice.items[0].unit_price, 50.0);
    assert_eq!(invoice.items[0].quantity, 2.0);
    assert_eq!(invoice.exchange_rate, 41.5);
    assert_eq!(invoice.totals().subtotal, 100.0);
    assert_eq!(f.recurring.runs()[0].rate, Some(41.5));
}

#[tokio::test]
async fn a_single_currency_template_records_no_rate() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    {
        let mut store = f.recurring.store.lock().unwrap();
        store.templates[0].template.rate_currency_code = "VES".into();
    }
    f.generator.run_once(f.now).await.unwrap();
    assert_eq!(f.invoices().await[0].invoice.exchange_rate, 1.0);
    assert_eq!(f.recurring.runs()[0].rate, None);
}

enum CatalogChange {
    Rate,
    Deactivate,
    Delete,
}

/// A template with a 16% tax and a 75% withholding on taxes, both linked to
/// catalog rows, generates the same lines whatever happens to those rows
/// afterwards.
async fn generated_after(change: CatalogChange) -> facturas_backend::domain::invoice::Invoice {
    use facturas_backend::domain::invoice::{InvoiceTaxInput, InvoiceWithholdingInput};
    use facturas_backend::domain::tax::TaxInput;
    use facturas_backend::domain::withholding::{WithholdingBase, WithholdingInput};

    let f = fixture(utc(2026, 12, 7, 9)).await;
    let (owner, id) = (&f.w.owner, f.w.owner.id);
    let tax_input = |rate: f64, active: bool| TaxInput {
        name: "IVA".into(),
        rate,
        is_default: false,
        active,
    };
    let withholding_input = |active: bool| WithholdingInput {
        name: "Ret. IVA".into(),
        rate: 75.0,
        base: WithholdingBase::Taxes,
        base_tax_id: None,
        subtrahend: None,
        subtrahend_currency_code: None,
        subtrahend_currency_symbol: None,
        subtrahend_kind: None,
        subtrahend_factor: None,
        is_default: false,
        active,
    };
    let tax =
        f.w.services
            .taxes
            .create(owner, id, &tax_input(16.0, true))
            .await
            .unwrap();
    let withholding =
        f.w.services
            .withholdings
            .create(owner, id, &withholding_input(true))
            .await
            .unwrap();
    {
        let mut store = f.recurring.store.lock().unwrap();
        let template = &mut store.templates[0].template;
        template.taxes = vec![InvoiceTaxInput {
            tax_id: Some(tax.id),
            key: None,
            name: "IVA".into(),
            rate: 16.0,
        }];
        template.withholdings = vec![InvoiceWithholdingInput {
            withholding_id: Some(withholding.id),
            name: "Ret. IVA".into(),
            rate: 75.0,
            base: WithholdingBase::Taxes,
            base_tax_key: None,
            subtrahend: None,
            subtrahend_currency_code: None,
            subtrahend_currency_symbol: None,
            subtrahend_kind: None,
            subtrahend_factor: None,
            tax_unit_value: None,
        }];
    }
    let services = &f.w.services;
    match change {
        CatalogChange::Rate => {
            services
                .taxes
                .update(owner, id, tax.id, &tax_input(15.0, true))
                .await
                .unwrap();
            services
                .withholdings
                .update(
                    owner,
                    id,
                    withholding.id,
                    &WithholdingInput {
                        rate: 100.0,
                        ..withholding_input(true)
                    },
                )
                .await
                .unwrap();
        }
        CatalogChange::Deactivate => {
            services
                .taxes
                .update(owner, id, tax.id, &tax_input(16.0, false))
                .await
                .unwrap();
            services
                .withholdings
                .update(owner, id, withholding.id, &withholding_input(false))
                .await
                .unwrap();
        }
        CatalogChange::Delete => {
            services.taxes.delete(owner, id, tax.id).await.unwrap();
            services
                .withholdings
                .delete(owner, id, withholding.id)
                .await
                .unwrap();
        }
    }
    assert!(f.generator.run_once(f.now).await.unwrap());
    assert_eq!(f.recurring.runs()[0].status, RunStatus::Created);
    f.invoices().await.remove(0).invoice
}

#[tokio::test]
async fn generation_keeps_template_tax_and_withholding_when_the_catalog_rate_changes() {
    assert_snapshot(&generated_after(CatalogChange::Rate).await);
}

#[tokio::test]
async fn generation_keeps_template_tax_and_withholding_when_the_catalog_rows_are_deactivated() {
    assert_snapshot(&generated_after(CatalogChange::Deactivate).await);
}

#[tokio::test]
async fn generation_keeps_template_tax_and_withholding_when_the_catalog_rows_are_deleted() {
    assert_snapshot(&generated_after(CatalogChange::Delete).await);
}

fn assert_snapshot(invoice: &facturas_backend::domain::invoice::Invoice) {
    assert_eq!(invoice.taxes.len(), 1);
    assert_eq!(invoice.taxes[0].name, "IVA");
    assert_eq!(invoice.taxes[0].rate, 16.0);
    assert_eq!(invoice.withholdings.len(), 1);
    assert_eq!(invoice.withholdings[0].name, "Ret. IVA");
    assert_eq!(invoice.withholdings[0].rate, 75.0);
    let totals = invoice.totals();
    assert_eq!(totals.subtotal, 100.0);
    assert_eq!(totals.taxes_total, 16.0);
    assert_eq!(totals.withholdings_total, 12.0);
    assert_eq!(totals.amount_due, 104.0);
}

/// A template with a tax unit withholding keeps only the kind and the factor;
/// every run resolves the U.T. in force on its own date.
#[tokio::test]
async fn generation_resolves_the_tax_unit_on_the_generation_date() {
    use facturas_backend::domain::invoice::{InvoiceItemInput, InvoiceWithholdingInput};
    use facturas_backend::domain::tax_unit::TaxUnitInput;
    use facturas_backend::domain::withholding::{SubtrahendKind, WithholdingBase};

    let f = fixture(utc(2026, 12, 7, 9)).await;
    // 43 holds until a new value starts on the very day of the run.
    let admin =
        f.w.memory
            .clone()
            .add_user("tax-admin", facturas_backend::domain::user::Role::Admin);
    f.w.services
        .tax_units
        .create(
            &admin,
            &TaxUnitInput {
                valid_from: chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(),
                value: 50.0,
                gazette_ref: None,
            },
        )
        .await
        .unwrap();
    {
        let mut store = f.recurring.store.lock().unwrap();
        let template = &mut store.templates[0].template;
        template.items = vec![InvoiceItemInput {
            description: "Service".into(),
            quantity: 2.0,
            unit_price: 5000.0,
            base_unit_price: None,
        }];
        template.withholdings = vec![InvoiceWithholdingInput {
            name: "Ret. ISLR".into(),
            rate: 3.0,
            base: WithholdingBase::Subtotal,
            subtrahend_kind: Some(SubtrahendKind::TaxUnitFactor),
            subtrahend_factor: Some(83.3334),
            ..InvoiceWithholdingInput::default()
        }];
    }
    assert!(f.generator.run_once(f.now).await.unwrap());
    assert_eq!(f.recurring.runs()[0].status, RunStatus::Created);
    let invoice = f.invoices().await.remove(0).invoice;
    let withholding = &invoice.withholdings[0];
    assert_eq!(withholding.subtrahend_kind, SubtrahendKind::TaxUnitFactor);
    assert_eq!(withholding.tax_unit_value, Some(50.0));
    assert_eq!(withholding.subtrahend, Some(125.0));
    assert_eq!(invoice.totals().withholdings_total, 175.0);
}

#[tokio::test]
async fn generation_without_a_tax_unit_for_the_date_fails_the_run() {
    use facturas_backend::domain::invoice::InvoiceWithholdingInput;
    use facturas_backend::domain::withholding::{SubtrahendKind, WithholdingBase};

    // Before the first registered U.T. (2023-01-01).
    let f = fixture(utc(2022, 12, 5, 9)).await;
    {
        let mut store = f.recurring.store.lock().unwrap();
        store.templates[0].next_run_at = Some(utc(2022, 12, 5, 8));
        store.templates[0].template.withholdings = vec![InvoiceWithholdingInput {
            name: "Ret. ISLR".into(),
            rate: 3.0,
            base: WithholdingBase::Subtotal,
            subtrahend_kind: Some(SubtrahendKind::TaxUnitFactor),
            subtrahend_factor: Some(83.3334),
            ..InvoiceWithholdingInput::default()
        }];
    }
    f.generator.run_once(f.now).await.unwrap();
    assert!(f.invoices().await.is_empty());
    let runs = f.recurring.runs();
    assert_eq!(runs[0].status, RunStatus::Failed);
    assert_eq!(runs[0].error.as_deref(), Some("tax_unit.unavailable"));
}

#[tokio::test]
async fn a_template_without_the_pdf_makes_notes_that_inherit_it() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.set_attach_pdf(false);
    f.generator.run_once(f.now).await.unwrap();
    assert!(!f.invoices().await[0].invoice.attach_pdf);
    // The default stays true.
    let g = fixture(utc(2026, 12, 7, 9)).await;
    g.generator.run_once(g.now).await.unwrap();
    assert!(g.invoices().await[0].invoice.attach_pdf);
}

#[tokio::test]
async fn a_note_generated_from_a_template_gets_the_current_rounding_version() {
    use facturas_backend::domain::invoice::InvoiceTaxInput;
    use facturas_backend::domain::money::AmountsVersion;

    let f = fixture(utc(2026, 12, 7, 9)).await;
    {
        // 2.90 at 5 %: a half cent, which only version 2 rounds up.
        let mut store = f.recurring.store.lock().unwrap();
        let template = &mut store.templates[0].template;
        template.items = vec![InvoiceItemInput {
            description: "Service".into(),
            quantity: 1.0,
            unit_price: 2.90,
            ..InvoiceItemInput::default()
        }];
        template.taxes = vec![InvoiceTaxInput {
            name: "IVA".into(),
            rate: 5.0,
            ..InvoiceTaxInput::default()
        }];
    }
    f.generator.run_once(f.now).await.unwrap();
    let invoices = f.invoices().await;
    assert_eq!(invoices.len(), 1, "{:?}", f.recurring.runs());
    let invoice = &invoices[0].invoice;
    assert_eq!(invoice.amounts_version, AmountsVersion::V2);
    assert_eq!(invoice.totals().taxes_total, 0.15);
    assert_eq!(invoice.totals().total, 3.05);
}

#[tokio::test]
async fn auto_send_with_nothing_to_send_is_skipped_and_the_run_still_succeeds() {
    let f = fixture(utc(2026, 12, 7, 9)).await;
    f.set_auto_send(true);
    f.set_attach_pdf(false);
    f.generator.run_once(f.now).await.unwrap();
    assert_eq!(f.invoices().await.len(), 1);
    assert!(f.w.memory.mails().is_empty());
    let run = &f.recurring.runs()[0];
    assert_eq!(run.status, RunStatus::Created);
    assert!(run.invoice_id.is_some());
    assert_eq!(run.email_status.as_deref(), Some("skipped"));
    assert_eq!(run.error.as_deref(), Some("nothing_to_send"));
    assert!(f.recurring.template(1).active);
    let id = run.invoice_id.unwrap();
    assert!(
        f.w.memory
            .invoice_email(f.w.owner.id, id)
            .emailed_at
            .is_none()
    );
}
