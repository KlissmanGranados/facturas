use std::sync::Arc;

use async_trait::async_trait;

use facturas_backend::application::ports::{
    AccountSmtpRepository, EmailMessage, Mailer, MailerFactory,
};
use facturas_backend::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use facturas_backend::domain::invoice::{EmailMode, InvoiceDirection};
use facturas_backend::domain::settings::SettingsInput;
use facturas_backend::domain::smtp::{AccountSmtp, StoredAccountSmtp};
use facturas_backend::infrastructure::security::cipher::SecretCipher;

use crate::fakes::Memory;
use crate::{World, client_input, code, invoice_input, shared_world};

const PASSWORD: &str = "s3cret-app-password";

/// A client with a billing email and one issued invoice; returns its id.
async fn issued_invoice(w: &World, billing_email: &str) -> i64 {
    let mut input = client_input("Acme", "J-1");
    input.billing_email = billing_email.into();
    let client = w
        .services
        .clients
        .create(&w.owner, w.owner.id, &input)
        .await
        .unwrap();
    w.services
        .invoices
        .create(&w.owner, w.owner.id, invoice_input("000001", client.id))
        .await
        .unwrap()
        .invoice
        .id
}

#[tokio::test]
async fn a_client_without_billing_email_cannot_be_emailed() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "").await;
    let failure = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::InvoiceBillingEmailMissing);
    assert_eq!(failure.param(ErrorParam::Name), Some("Acme"));
    assert!(w.memory.mails().is_empty());
}

#[tokio::test]
async fn received_and_voided_invoices_cannot_be_emailed() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    let supplier = w.services.clients.list(&w.owner, w.owner.id).await.unwrap()[0].id;
    let mut received = invoice_input("F-9", supplier);
    received.direction = InvoiceDirection::Received;
    let received = w
        .services
        .invoices
        .create(&w.owner, w.owner.id, received)
        .await
        .unwrap()
        .invoice
        .id;
    assert_eq!(
        code(
            w.services
                .invoice_mail
                .send(&w.owner, w.owner.id, received)
                .await
        ),
        ErrorCode::InvoiceEmailNotIssued
    );
    w.services
        .invoices
        .set_status(&w.owner, w.owner.id, id, "ANULADA")
        .await
        .unwrap();
    assert_eq!(
        code(w.services.invoice_mail.send(&w.owner, w.owner.id, id).await),
        ErrorCode::InvoiceEmailVoided
    );
    assert!(w.memory.mails().is_empty());
}

#[tokio::test]
async fn only_a_writer_can_send() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    assert_eq!(
        code(
            w.services
                .invoice_mail
                .send(&w.reader, w.owner.id, id)
                .await
        ),
        ErrorCode::AccessReadOnly
    );
    assert_eq!(
        code(
            w.services
                .invoice_mail
                .send(&w.stranger, w.owner.id, id)
                .await
        ),
        ErrorCode::AccessDenied
    );
}

#[tokio::test]
async fn the_manual_send_attaches_the_pdf_records_it_and_only_works_once() {
    let w = shared_world().await;
    w.services
        .settings
        .save(
            &w.owner,
            w.owner.id,
            &SettingsInput {
                currency_code: "USD".into(),
                currency_symbol: "$".into(),
                theme: "dark".into(),
                locale: "es".into(),
                issuer_name: "Mi Empresa".into(),
                ..SettingsInput::default()
            },
        )
        .await
        .unwrap();
    let id = issued_invoice(&w, "billing@acme.test").await;
    let view = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id)
        .await
        .unwrap();
    assert!(view.email.emailed_at.is_some());
    assert_eq!(view.email.emailed_to.as_deref(), Some("billing@acme.test"));
    assert_eq!(view.email.mode, Some(EmailMode::Manual));
    assert_eq!(view.email.error, None);
    let mails = w.memory.mails();
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, "billing@acme.test");
    assert_eq!(mails[0].subject, "Factura 000001 — Mi Empresa");
    let file = mails[0].attachment.as_ref().expect("attachment");
    assert_eq!(file.content_type, "application/pdf");
    assert!(file.file_name.ends_with(".pdf"));
    assert!(file.bytes.starts_with(b"%PDF"));

    let again = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id)
        .await
        .unwrap_err();
    assert_eq!(again.code, ErrorCode::InvoiceAlreadyEmailed);
    assert!(again.param(ErrorParam::Date).is_some());
    assert_eq!(w.memory.mails().len(), 1);
}

#[tokio::test]
async fn an_english_account_gets_an_english_subject() {
    let w = shared_world().await;
    w.services
        .settings
        .save(
            &w.owner,
            w.owner.id,
            &SettingsInput {
                currency_code: "USD".into(),
                currency_symbol: "$".into(),
                theme: "dark".into(),
                locale: "en".into(),
                issuer_name: "My Co".into(),
                ..SettingsInput::default()
            },
        )
        .await
        .unwrap();
    let id = issued_invoice(&w, "billing@acme.test").await;
    w.services
        .invoice_mail
        .send(&w.owner, w.owner.id, id)
        .await
        .unwrap();
    assert_eq!(w.memory.mails()[0].subject, "Invoice 000001 — My Co");
}

#[tokio::test]
async fn a_failed_attempt_is_stored_and_can_be_retried() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    w.memory.fail_next_mails(vec![
        Failure::new(ErrorCode::EmailSendFailed).with(ErrorParam::Reason, "mailbox full"),
    ]);
    let failure = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::EmailSendFailed);
    let stored = w.memory.invoice_email(w.owner.id, id);
    assert_eq!(stored.emailed_at, None);
    assert_eq!(stored.error.as_deref(), Some("mailbox full"));

    let view = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id)
        .await
        .unwrap();
    assert!(view.email.emailed_at.is_some());
    assert_eq!(view.email.error, None);
}

#[tokio::test]
async fn without_any_mailer_sending_is_unavailable_and_nothing_is_recorded() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    w.memory.turn_mailer_off();
    let failure = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::SmtpNotConfigured);
    assert_eq!(w.memory.invoice_email(w.owner.id, id).error, None);
}

#[tokio::test]
async fn the_automatic_send_records_its_mode_and_never_repeats() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    let view = w
        .services
        .invoice_mail
        .send_automatic(w.owner.id, id)
        .await
        .unwrap();
    assert_eq!(view.email.mode, Some(EmailMode::Automatic));
    let again = w
        .services
        .invoice_mail
        .send_automatic(w.owner.id, id)
        .await
        .unwrap();
    assert_eq!(again.email.emailed_at, view.email.emailed_at);
    assert_eq!(w.memory.mails().len(), 1);
    assert_eq!(
        code(w.services.invoice_mail.send(&w.owner, w.owner.id, id).await),
        ErrorCode::InvoiceAlreadyEmailed
    );
}

struct OwnSmtp {
    sealed: Vec<u8>,
}

#[async_trait]
impl AccountSmtpRepository for OwnSmtp {
    async fn find(&self, _account_id: i64) -> DomainResult<Option<StoredAccountSmtp>> {
        Ok(Some(StoredAccountSmtp {
            smtp: AccountSmtp {
                host: "smtp.example.test".into(),
                from_email: "me@example.test".into(),
                enabled: true,
                password_set: true,
                ..AccountSmtp::default()
            },
            sealed_password: Some(self.sealed.clone()),
        }))
    }

    async fn save(
        &self,
        _account_id: i64,
        stored: &StoredAccountSmtp,
    ) -> DomainResult<StoredAccountSmtp> {
        Ok(stored.clone())
    }

    async fn delete(&self, _account_id: i64) -> DomainResult<()> {
        Ok(())
    }
}

/// Builds a mailer that rejects every message echoing the password, as a
/// server might in its error text.
struct LeakyFactory;

struct LeakyMailer {
    password: String,
}

#[async_trait]
impl Mailer for LeakyMailer {
    fn available(&self) -> bool {
        true
    }

    async fn send(&self, _message: EmailMessage) -> DomainResult<()> {
        Err(Failure::new(ErrorCode::EmailSendFailed).with(
            ErrorParam::Reason,
            format!("535 auth failed for password {}", self.password),
        ))
    }
}

impl MailerFactory for LeakyFactory {
    fn build(&self, _smtp: &AccountSmtp, password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
        Ok(Arc::new(LeakyMailer {
            password: password.unwrap_or_default().to_string(),
        }))
    }
}

#[tokio::test]
async fn the_smtp_password_never_reaches_the_stored_error_or_the_returned_failure() {
    let memory = Memory::default();
    let cipher = SecretCipher::new(Some([9; 32]));
    let smtp = Arc::new(OwnSmtp {
        sealed: cipher.seal(PASSWORD.as_bytes()).unwrap(),
    });
    let services = memory.services_with(smtp, Arc::new(cipher), Arc::new(LeakyFactory));
    let owner = memory.add_user("owner", facturas_backend::domain::user::Role::User);
    let mut input = client_input("Acme", "J-1");
    input.billing_email = "billing@acme.test".into();
    let client = services
        .clients
        .create(&owner, owner.id, &input)
        .await
        .unwrap();
    let id = services
        .invoices
        .create(&owner, owner.id, invoice_input("000001", client.id))
        .await
        .unwrap()
        .invoice
        .id;
    let failure = services
        .invoice_mail
        .send(&owner, owner.id, id)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::EmailSendFailed);
    let returned = failure.param(ErrorParam::Reason).unwrap();
    assert!(!returned.contains(PASSWORD), "{returned}");
    let stored = memory.invoice_email(owner.id, id).error.unwrap();
    assert!(!stored.contains(PASSWORD), "{stored}");
    assert!(stored.contains("535"));
}

/// A mailer that takes a while (it yields while "talking" to the server), so
/// two sends of one invoice overlap.
struct SlowFactory {
    sent: Arc<std::sync::atomic::AtomicUsize>,
}

struct SlowMailer {
    sent: Arc<std::sync::atomic::AtomicUsize>,
}

#[async_trait]
impl Mailer for SlowMailer {
    fn available(&self) -> bool {
        true
    }

    async fn send(&self, _message: EmailMessage) -> DomainResult<()> {
        for _ in 0..5 {
            tokio::task::yield_now().await;
        }
        self.sent.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
}

impl MailerFactory for SlowFactory {
    fn build(&self, _smtp: &AccountSmtp, _password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
        Ok(Arc::new(SlowMailer {
            sent: self.sent.clone(),
        }))
    }
}

async fn slow_world() -> (
    facturas_backend::application::Services,
    facturas_backend::domain::user::User,
    i64,
    Arc<std::sync::atomic::AtomicUsize>,
) {
    let memory = Memory::default();
    let cipher = SecretCipher::new(Some([9; 32]));
    let sent = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let services = memory.services_with(
        Arc::new(OwnSmtp {
            sealed: cipher.seal(PASSWORD.as_bytes()).unwrap(),
        }),
        Arc::new(cipher),
        Arc::new(SlowFactory { sent: sent.clone() }),
    );
    let owner = memory.add_user("owner", facturas_backend::domain::user::Role::User);
    let mut input = client_input("Acme", "J-1");
    input.billing_email = "billing@acme.test".into();
    let client = services
        .clients
        .create(&owner, owner.id, &input)
        .await
        .unwrap();
    let id = services
        .invoices
        .create(&owner, owner.id, invoice_input("000001", client.id))
        .await
        .unwrap()
        .invoice
        .id;
    (services, owner, id, sent)
}

#[tokio::test]
async fn two_concurrent_sends_of_one_invoice_send_it_only_once() {
    let (services, owner, id, sent) = slow_world().await;
    let (first, second) = tokio::join!(
        services.invoice_mail.send(&owner, owner.id, id),
        services.invoice_mail.send(&owner, owner.id, id),
    );
    let mut results = [first, second];
    results.sort_by_key(|result| result.is_err());
    assert!(results[0].is_ok(), "{:?}", results[0]);
    assert_eq!(
        results[1].as_ref().unwrap_err().code,
        ErrorCode::InvoiceEmailInProgress
    );
    assert_eq!(sent.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_manual_and_an_automatic_send_do_not_overlap_either() {
    let (services, owner, id, sent) = slow_world().await;
    let (manual, automatic) = tokio::join!(
        services.invoice_mail.send(&owner, owner.id, id),
        services.invoice_mail.send_automatic(owner.id, id),
    );
    assert_eq!(
        [manual.is_ok(), automatic.is_ok()]
            .iter()
            .filter(|ok| **ok)
            .count(),
        1
    );
    assert_eq!(sent.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_send_that_fails_before_recording_releases_its_claim() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    w.memory.turn_mailer_off();
    for _ in 0..2 {
        // Unavailable mail records nothing; the claim must not linger and
        // turn the retry into "in progress".
        assert_eq!(
            code(w.services.invoice_mail.send(&w.owner, w.owner.id, id).await),
            ErrorCode::SmtpNotConfigured
        );
    }
}
