use std::sync::Arc;

use async_trait::async_trait;

use facturas_backend::application::invoice_mail::SendChoice;
use facturas_backend::application::ports::{EmailMessage, Mailer, MailerFactory};
use facturas_backend::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use facturas_backend::domain::invoice::{EmailMode, InvoiceDirection};
use facturas_backend::domain::settings::SettingsInput;
use facturas_backend::domain::smtp::{AccountSmtp, StoredAccountSmtp};
use facturas_backend::infrastructure::security::cipher::SecretCipher;

use crate::fakes::{MemSenders, Memory};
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
        .send(&w.owner, w.owner.id, id, None)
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
    received.supplier_reference = "F-9".into();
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
                .send(&w.owner, w.owner.id, received, None)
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
        code(
            w.services
                .invoice_mail
                .send(&w.owner, w.owner.id, id, None)
                .await
        ),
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
                .send(&w.reader, w.owner.id, id, None)
                .await
        ),
        ErrorCode::AccessReadOnly
    );
    assert_eq!(
        code(
            w.services
                .invoice_mail
                .send(&w.stranger, w.owner.id, id, None)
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
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap();
    assert!(view.email.emailed_at.is_some());
    assert_eq!(view.email.emailed_to.as_deref(), Some("billing@acme.test"));
    assert_eq!(view.email.mode, Some(EmailMode::Manual));
    assert_eq!(view.email.error, None);
    let mails = w.memory.mails();
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, "billing@acme.test");
    assert_eq!(mails[0].subject, "Nota de cobro 000001 — Mi Empresa");
    assert_eq!(
        mails[0].attachments.len(),
        1,
        "unflagged files are not sent"
    );
    let file = &mails[0].attachments[0];
    assert_eq!(file.content_type, "application/pdf");
    assert!(file.file_name.ends_with(".pdf"));
    assert!(file.bytes.starts_with(b"%PDF"));

    let again = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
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
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap();
    assert_eq!(
        w.memory.mails()[0].subject,
        "Collection note 000001 — My Co"
    );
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
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::EmailSendFailed);
    let stored = w.memory.invoice_email(w.owner.id, id);
    assert_eq!(stored.emailed_at, None);
    assert_eq!(stored.error.as_deref(), Some("mailbox full"));

    let view = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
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
        .send(&w.owner, w.owner.id, id, None)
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
        code(
            w.services
                .invoice_mail
                .send(&w.owner, w.owner.id, id, None)
                .await
        ),
        ErrorCode::InvoiceAlreadyEmailed
    );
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
    let owner = memory.add_user("owner", facturas_backend::domain::user::Role::User);
    let smtp = Arc::new(MemSenders::default());
    smtp.add(
        owner.id,
        "Principal",
        StoredAccountSmtp {
            smtp: AccountSmtp {
                host: "smtp.example.test".into(),
                from_email: "me@example.test".into(),
                enabled: true,
                password_set: true,
                ..AccountSmtp::default()
            },
            sealed_password: Some(cipher.seal(PASSWORD.as_bytes()).unwrap()),
        },
    );
    let services = memory.services_with(smtp, Arc::new(cipher), Arc::new(LeakyFactory));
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
        .send(&owner, owner.id, id, None)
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
        // Real time, not task yields: composing the message hops through the
        // blocking pool, so the second send reaches its claim a moment later.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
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
    let owner = memory.add_user("owner", facturas_backend::domain::user::Role::User);
    let senders = Arc::new(MemSenders::default());
    senders.add(
        owner.id,
        "Principal",
        StoredAccountSmtp {
            smtp: AccountSmtp {
                host: "smtp.example.test".into(),
                from_email: "me@example.test".into(),
                enabled: true,
                password_set: true,
                ..AccountSmtp::default()
            },
            sealed_password: Some(cipher.seal(PASSWORD.as_bytes()).unwrap()),
        },
    );
    let services = memory.services_with(
        senders,
        Arc::new(cipher),
        Arc::new(SlowFactory { sent: sent.clone() }),
    );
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
        services.invoice_mail.send(&owner, owner.id, id, None),
        services.invoice_mail.send(&owner, owner.id, id, None),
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
        services.invoice_mail.send(&owner, owner.id, id, None),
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
            code(
                w.services
                    .invoice_mail
                    .send(&w.owner, w.owner.id, id, None)
                    .await
            ),
            ErrorCode::SmtpNotConfigured
        );
    }
}

async fn with_files(w: &World, id: i64) -> Vec<facturas_backend::domain::attachment::Attachment> {
    w.services
        .attachments
        .upload(
            &w.owner,
            w.owner.id,
            id,
            &mut crate::FakeUpload::new(vec![
                Ok(crate::upload("a.txt", b"hello")),
                Ok(crate::upload("b.txt", b"bye")),
            ]),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn flagged_attachments_travel_after_the_pdf_in_manual_and_automatic_sends() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    let files = with_files(&w, id).await;
    assert!(files.iter().all(|f| !f.send_by_email));
    let flagged = w
        .services
        .attachments
        .set_send_by_email(&w.owner, w.owner.id, id, files[1].id, true)
        .await
        .unwrap();
    assert!(flagged.send_by_email);
    w.services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap();
    let mails = w.memory.mails();
    assert_eq!(mails[0].attachments.len(), 2);
    assert_eq!(mails[0].attachments[0].content_type, "application/pdf");
    assert_eq!(mails[0].attachments[1].file_name, "b.txt");
    assert_eq!(mails[0].attachments[1].content_type, "text/plain");
    assert_eq!(mails[0].attachments[1].bytes, b"bye");

    let second = issued_invoice_numbered(&w, "000002").await;
    let files = with_files(&w, second).await;
    for file in &files {
        w.services
            .attachments
            .set_send_by_email(&w.owner, w.owner.id, second, file.id, true)
            .await
            .unwrap();
    }
    w.services
        .invoice_mail
        .send_automatic(w.owner.id, second)
        .await
        .unwrap();
    let mails = w.memory.mails();
    assert_eq!(mails[1].attachments.len(), 3);
    assert_eq!(mails[1].attachments[1].file_name, "a.txt");
    assert_eq!(mails[1].attachments[2].file_name, "b.txt");
}

async fn issued_invoice_numbered(w: &World, number: &str) -> i64 {
    let client = w.services.clients.list(&w.owner, w.owner.id).await.unwrap()[0].id;
    w.services
        .invoices
        .create(&w.owner, w.owner.id, invoice_input(number, client))
        .await
        .unwrap()
        .invoice
        .id
}

#[tokio::test]
async fn toggling_is_owner_only_and_scoped_to_the_invoice() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    let other = issued_invoice_numbered(&w, "000002").await;
    let files = with_files(&w, id).await;
    let toggle =
        async |actor: &facturas_backend::domain::user::User, inv: i64, att: i64, on: bool| {
            w.services
                .attachments
                .set_send_by_email(actor, w.owner.id, inv, att, on)
                .await
        };
    assert_eq!(
        code(toggle(&w.reader, id, files[0].id, true).await),
        ErrorCode::AccessReadOnly
    );
    assert_eq!(
        code(toggle(&w.owner, other, files[0].id, true).await),
        ErrorCode::AttachmentNotFound
    );
    assert_eq!(
        code(toggle(&w.owner, id, 9999, true).await),
        ErrorCode::AttachmentNotFound
    );
    toggle(&w.owner, id, files[0].id, true).await.unwrap();
    let listed = w
        .services
        .attachments
        .list(&w.reader, w.owner.id, id)
        .await
        .unwrap();
    assert!(listed[0].send_by_email);
    assert!(!listed[1].send_by_email);
    toggle(&w.owner, id, files[0].id, false).await.unwrap();
    let listed = w
        .services
        .attachments
        .list(&w.reader, w.owner.id, id)
        .await
        .unwrap();
    assert!(!listed[0].send_by_email);
}

#[tokio::test]
async fn oversized_email_attachments_fail_fast_and_nothing_is_marked_or_sent() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    let big = vec![0u8; 21 * 1024 * 1024];
    let files = w
        .services
        .attachments
        .upload(
            &w.owner,
            w.owner.id,
            id,
            &mut crate::FakeUpload::new(vec![Ok(crate::upload("big.bin", &big))]),
        )
        .await
        .unwrap();
    w.services
        .attachments
        .set_send_by_email(&w.owner, w.owner.id, id, files[0].id, true)
        .await
        .unwrap();
    let failure = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::InvoiceEmailAttachmentsTooLarge);
    assert_eq!(failure.param(ErrorParam::Max), Some("20.0 MB"));
    assert!(failure.param(ErrorParam::Actual).is_some());
    assert!(w.memory.mails().is_empty());
    assert_eq!(w.memory.invoice_email(w.owner.id, id).emailed_at, None);
    // Unflagging it makes the send go through again.
    w.services
        .attachments
        .set_send_by_email(&w.owner, w.owner.id, id, files[0].id, false)
        .await
        .unwrap();
    w.services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap();
    assert_eq!(w.memory.mails()[0].attachments.len(), 1);
}

#[tokio::test]
async fn the_template_cc_and_bcc_go_with_the_manual_and_the_automatic_send() {
    let w = shared_world().await;
    let manual = issued_invoice(&w, "billing@acme.test").await;
    // The billing address among the CC is the To: not repeated.
    w.memory.set_template_recipients(
        w.owner.id,
        manual,
        &["Boss@acme.test", "BILLING@acme.test"],
        &["audit@acme.test"],
    );
    w.services
        .invoice_mail
        .send(&w.owner, w.owner.id, manual, None)
        .await
        .unwrap();
    let mail = w.memory.mails().last().cloned().unwrap();
    assert_eq!(mail.to, "billing@acme.test");
    assert_eq!(mail.cc, ["Boss@acme.test"]);
    assert_eq!(mail.bcc, ["audit@acme.test"]);

    let client = w.services.clients.list(&w.owner, w.owner.id).await.unwrap()[0].id;
    let automatic = w
        .services
        .invoices
        .create(&w.owner, w.owner.id, invoice_input("000002", client))
        .await
        .unwrap()
        .invoice
        .id;
    w.memory
        .set_template_recipients(w.owner.id, automatic, &["boss@acme.test"], &[]);
    w.services
        .invoice_mail
        .send_automatic(w.owner.id, automatic)
        .await
        .unwrap();
    let mail = w.memory.mails().last().cloned().unwrap();
    assert_eq!(mail.cc, ["boss@acme.test"]);
    assert!(mail.bcc.is_empty());
}

#[tokio::test]
async fn an_invoice_without_a_template_is_sent_without_cc_or_bcc() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    w.services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap();
    let mail = w.memory.mails().last().cloned().unwrap();
    assert!(mail.cc.is_empty() && mail.bcc.is_empty());
}

/// Records the host every mailer is built for.
#[derive(Default)]
struct HostFactory {
    hosts: std::sync::Mutex<Vec<String>>,
}

impl MailerFactory for HostFactory {
    fn build(&self, smtp: &AccountSmtp, _password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
        self.hosts.lock().unwrap().push(smtp.host.clone());
        Ok(Arc::new(OkMailer))
    }
}

struct OkMailer;

#[async_trait]
impl Mailer for OkMailer {
    fn available(&self) -> bool {
        true
    }

    async fn send(&self, _message: EmailMessage) -> DomainResult<()> {
        Ok(())
    }
}

fn sender_settings(host: &str, enabled: bool) -> StoredAccountSmtp {
    StoredAccountSmtp {
        smtp: AccountSmtp {
            host: host.into(),
            from_email: "me@example.test".into(),
            enabled,
            ..AccountSmtp::default()
        },
        sealed_password: None,
    }
}

#[tokio::test]
async fn the_sender_is_the_explicit_one_else_the_default_else_the_server_and_is_recorded() {
    let memory = Memory::default();
    let owner = memory.add_user("owner", facturas_backend::domain::user::Role::User);
    let other = memory.add_user("other", facturas_backend::domain::user::Role::User);
    let senders = Arc::new(MemSenders::default());
    let factory = Arc::new(HostFactory::default());
    let services = memory.services_with(
        senders.clone(),
        Arc::new(SecretCipher::new(Some([9; 32]))),
        factory.clone(),
    );
    let mut input = client_input("Acme", "J-1");
    input.billing_email = "billing@acme.test".into();
    let client = services
        .clients
        .create(&owner, owner.id, &input)
        .await
        .unwrap();
    let invoice = |number: &str| {
        let services = &services;
        let owner = &owner;
        let input = invoice_input(number, client.id);
        async move {
            services
                .invoices
                .create(owner, owner.id, input)
                .await
                .unwrap()
                .invoice
                .id
        }
    };
    let (first, second, third, fourth) = (
        invoice("1").await,
        invoice("2").await,
        invoice("3").await,
        invoice("4").await,
    );

    // No sender at all: the server's mailer, no sender recorded.
    services
        .invoice_mail
        .send(&owner, owner.id, first, None)
        .await
        .unwrap();
    assert_eq!(memory.invoice_email(owner.id, first).sender_id, None);
    assert!(factory.hosts.lock().unwrap().is_empty());

    let default = senders.add(owner.id, "Principal", sender_settings("a.test", true));
    let chosen = senders.add(owner.id, "Otro", sender_settings("b.test", true));
    let disabled = senders.add(owner.id, "Apagado", sender_settings("c.test", false));
    let foreign = senders.add(other.id, "Ajeno", sender_settings("d.test", true));

    // Default sender when none is chosen.
    services
        .invoice_mail
        .send(&owner, owner.id, second, None)
        .await
        .unwrap();
    assert_eq!(
        memory.invoice_email(owner.id, second).sender_id,
        Some(default)
    );
    // The explicit sender wins.
    services
        .invoice_mail
        .send(&owner, owner.id, third, Some(chosen))
        .await
        .unwrap();
    assert_eq!(
        memory.invoice_email(owner.id, third).sender_id,
        Some(chosen)
    );
    assert_eq!(*factory.hosts.lock().unwrap(), ["a.test", "b.test"]);

    // Another account's sender is a 404 and nothing is claimed or built.
    assert_eq!(
        code(
            services
                .invoice_mail
                .send(&owner, owner.id, fourth, Some(foreign))
                .await
        ),
        ErrorCode::MailSenderNotFound
    );
    // A disabled explicit sender is not silently replaced by another.
    assert_eq!(
        code(
            services
                .invoice_mail
                .send(&owner, owner.id, fourth, Some(disabled))
                .await
        ),
        ErrorCode::SmtpNotConfigured
    );
    assert_eq!(factory.hosts.lock().unwrap().len(), 2);
    assert!(memory.invoice_email(owner.id, fourth).emailed_at.is_none());
}

const TEMPLATE_SUBJECT: &str = "{{client_name}} Factura {{invoice_number}} : {{invoice_date}}";
const TEMPLATE_BODY: &str = "Hola, aquí le estoy dejando la factura de {{invoice_month}}";

/// An issued invoice (number `number`) of a client that can be emailed.
async fn another_invoice(w: &World, number: &str) -> i64 {
    let clients = w.services.clients.list(&w.owner, w.owner.id).await.unwrap();
    let client = match clients.first() {
        Some(client) => client.id,
        None => {
            let mut input = client_input("Acme C.A.", "J-1");
            input.billing_email = "billing@acme.test".into();
            w.services
                .clients
                .create(&w.owner, w.owner.id, &input)
                .await
                .unwrap()
                .id
        }
    };
    w.services
        .invoices
        .create(&w.owner, w.owner.id, invoice_input(number, client))
        .await
        .unwrap()
        .invoice
        .id
}

#[tokio::test]
async fn without_templates_the_generic_text_is_unchanged() {
    let w = shared_world().await;
    let id = another_invoice(&w, "000123").await;
    let view = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap();
    let mail = &w.memory.mails()[0];
    assert_eq!(mail.subject, "Nota de cobro 000001");
    assert_eq!(
        mail.body,
        "Adjuntamos la nota de cobro 000001.\n\nGracias.\n"
    );
    assert_eq!(view.emailed_template, None);
    assert_eq!(w.memory.invoice_email(w.owner.id, id).template_id, None);
}

#[tokio::test]
async fn the_requested_example_is_sent_through_the_default_template() {
    let w = shared_world().await;
    let template = w
        .memory
        .add_template(w.owner.id, "Mensual", TEMPLATE_SUBJECT, TEMPLATE_BODY);
    let id = another_invoice(&w, "000123").await;
    let view = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap();
    let mail = &w.memory.mails()[0];
    assert_eq!(mail.subject, "Acme C.A. Factura 000001 : 20/11/2026");
    assert_eq!(
        mail.body,
        "Hola, aquí le estoy dejando la factura de noviembre 2026"
    );
    assert_eq!(
        w.memory.invoice_email(w.owner.id, id).template_id,
        Some(template)
    );
    assert_eq!(view.emailed_template.as_deref(), Some("Mensual"));
}

#[tokio::test]
async fn the_template_is_chosen_explicit_then_recurring_then_default() {
    let w = shared_world().await;
    let default = w
        .memory
        .add_template(w.owner.id, "Default", "D {{invoice_number}}", "");
    let recurring = w
        .memory
        .add_template(w.owner.id, "Recurring", "R {{invoice_number}}", "");
    let explicit = w
        .memory
        .add_template(w.owner.id, "Explicit", "E {{invoice_number}}", "");
    let (a, b, c, d) = (
        another_invoice(&w, "1").await,
        another_invoice(&w, "2").await,
        another_invoice(&w, "3").await,
        another_invoice(&w, "4").await,
    );
    w.memory.link_template(w.owner.id, b, recurring);
    w.memory.link_template(w.owner.id, c, recurring);
    let send = |id, choice| {
        let w = &w;
        async move {
            w.services
                .invoice_mail
                .send(&w.owner, w.owner.id, id, choice)
                .await
                .unwrap();
            w.memory.invoice_email(w.owner.id, id).template_id
        }
    };
    let none = SendChoice::default();
    assert_eq!(send(a, none).await, Some(default));
    assert_eq!(send(b, none).await, Some(recurring));
    let pick = SendChoice {
        mail_template_id: Some(explicit),
        ..none
    };
    assert_eq!(send(c, pick).await, Some(explicit));
    // Automatic sends use the recurring template, else the default.
    w.memory.link_template(w.owner.id, d, recurring);
    w.services
        .invoice_mail
        .send_automatic(w.owner.id, d)
        .await
        .unwrap();
    let subjects: Vec<_> = w.memory.mails().into_iter().map(|m| m.subject).collect();
    assert_eq!(subjects, ["D 000001", "R 000002", "E 000003", "R 000004"]);
    let automatic = another_invoice(&w, "5").await;
    w.services
        .invoice_mail
        .send_automatic(w.owner.id, automatic)
        .await
        .unwrap();
    assert_eq!(w.memory.mails().last().unwrap().subject, "D 000005");
}

#[tokio::test]
async fn a_template_of_another_account_is_not_found_and_nothing_is_sent() {
    let w = shared_world().await;
    let foreign = w.memory.add_template(w.reader.id, "Ajena", "X", "");
    let id = another_invoice(&w, "1").await;
    let failure = w
        .services
        .invoice_mail
        .send(
            &w.owner,
            w.owner.id,
            id,
            SendChoice {
                mail_template_id: Some(foreign),
                sender_id: None,
                ..SendChoice::default()
            },
        )
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::MailTemplateNotFound);
    assert!(w.memory.mails().is_empty());
    assert!(w.memory.invoice_email(w.owner.id, id).emailed_at.is_none());
}

#[tokio::test]
async fn the_sender_name_variable_is_the_senders_from_name_else_its_name_else_empty() {
    let memory = Memory::default();
    let senders = Arc::new(MemSenders::default());
    let factory = Arc::new(CaptureFactory::default());
    let services = memory.services_with(
        senders.clone(),
        Arc::new(SecretCipher::new(None)),
        factory.clone(),
    );
    let owner = memory.add_user("owner", facturas_backend::domain::user::Role::User);
    let mut input = client_input("Acme", "J-1");
    input.billing_email = "billing@acme.test".into();
    let client = services
        .clients
        .create(&owner, owner.id, &input)
        .await
        .unwrap();
    memory.add_template(owner.id, "T", "[{{sender_name}}]", "");
    let invoice = |number: &'static str| {
        let input = invoice_input(number, client.id);
        let (services, owner) = (&services, &owner);
        async move {
            services
                .invoices
                .create(owner, owner.id, input)
                .await
                .unwrap()
                .invoice
                .id
        }
    };
    let (first, second, third) = (invoice("1").await, invoice("2").await, invoice("3").await);
    let send = |id| services.invoice_mail.send(&owner, owner.id, id, None);
    // Server SMTP: empty.
    send(first).await.unwrap();
    let mut named = sender_settings("a.test", true);
    named.smtp.from_name = "Facturación".into();
    senders.add(owner.id, "Principal", named);
    send(second).await.unwrap();
    let mut unnamed = sender_settings("b.test", true);
    unnamed.smtp.from_name = String::new();
    let other = senders.add(owner.id, "Secundario", unnamed);
    services
        .invoice_mail
        .send(&owner, owner.id, third, Some(other))
        .await
        .unwrap();
    let mut subjects: Vec<_> = memory.mails().into_iter().map(|m| m.subject).collect();
    subjects.extend(
        factory
            .sent
            .lock()
            .unwrap()
            .iter()
            .map(|m| m.subject.clone()),
    );
    assert_eq!(subjects, ["[]", "[Facturación]", "[Secundario]"]);
}

#[derive(Default)]
struct CaptureFactory {
    sent: Arc<std::sync::Mutex<Vec<EmailMessage>>>,
}

struct CaptureMailer(Arc<std::sync::Mutex<Vec<EmailMessage>>>);

#[async_trait]
impl Mailer for CaptureMailer {
    fn available(&self) -> bool {
        true
    }

    async fn send(&self, message: EmailMessage) -> DomainResult<()> {
        self.0.lock().unwrap().push(message);
        Ok(())
    }
}

impl MailerFactory for CaptureFactory {
    fn build(&self, _smtp: &AccountSmtp, _password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
        Ok(Arc::new(CaptureMailer(self.sent.clone())))
    }
}

async fn flag_all(w: &World, id: i64) {
    for file in with_files(w, id).await {
        w.services
            .attachments
            .set_send_by_email(&w.owner, w.owner.id, id, file.id, true)
            .await
            .unwrap();
    }
}

async fn set_attach_pdf(w: &World, id: i64, value: Option<bool>) {
    let current = w
        .services
        .invoices
        .get(&w.owner, w.owner.id, id)
        .await
        .unwrap();
    let mut input = invoice_input(&current.invoice.invoice_number, current.invoice.client_id);
    input.attach_pdf = value;
    w.services
        .invoices
        .update(&w.owner, w.owner.id, id, input)
        .await
        .unwrap();
}

#[tokio::test]
async fn attach_pdf_defaults_to_true_and_an_update_without_it_keeps_the_stored_value() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    let read = async |w: &World| {
        let view = w.services.invoices.get(&w.owner, w.owner.id, id).await;
        view.unwrap().invoice.attach_pdf
    };
    assert!(read(&w).await);
    set_attach_pdf(&w, id, Some(false)).await;
    assert!(!read(&w).await);
    // An older client that does not know the field must not reset it.
    set_attach_pdf(&w, id, None).await;
    assert!(!read(&w).await);
    set_attach_pdf(&w, id, Some(true)).await;
    assert!(read(&w).await);
}

#[tokio::test]
async fn without_the_pdf_only_the_flagged_attachments_are_sent() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    let files = with_files(&w, id).await;
    w.services
        .attachments
        .set_send_by_email(&w.owner, w.owner.id, id, files[1].id, true)
        .await
        .unwrap();
    set_attach_pdf(&w, id, Some(false)).await;
    w.services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap();
    let mails = w.memory.mails();
    assert_eq!(mails[0].attachments.len(), 1);
    assert_eq!(mails[0].attachments[0].file_name, "b.txt");
}

#[tokio::test]
async fn with_the_pdf_it_travels_first_and_then_every_flagged_attachment() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    flag_all(&w, id).await;
    set_attach_pdf(&w, id, Some(true)).await;
    w.services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap();
    let mails = w.memory.mails();
    assert_eq!(mails[0].attachments.len(), 3);
    assert_eq!(mails[0].attachments[0].content_type, "application/pdf");
}

#[tokio::test]
async fn a_manual_send_with_nothing_to_send_fails_and_marks_nothing() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    // An attachment that is not flagged does not count.
    with_files(&w, id).await;
    set_attach_pdf(&w, id, Some(false)).await;
    let failure = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::InvoiceEmailNothingToSend);
    assert!(w.memory.mails().is_empty());
    let email = w.memory.invoice_email(w.owner.id, id);
    assert!(email.emailed_at.is_none());
    assert!(email.error.is_none());
}

#[tokio::test]
async fn a_delivered_email_whose_record_failed_is_not_delivered_again_on_retry() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    // Every attempt to store the outcome fails: the email already left.
    w.memory.fail_next_record_email(100);
    let failure = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::InternalUnexpected);
    assert_eq!(w.memory.mails().len(), 1);
    // The store recovers; the retry (manual or automatic) must not resend.
    w.memory.fail_next_record_email(0);
    for automatic in [false, true] {
        let retry = if automatic {
            w.services.invoice_mail.send_automatic(w.owner.id, id).await
        } else {
            w.services
                .invoice_mail
                .send(&w.owner, w.owner.id, id, None)
                .await
        };
        assert_eq!(code(retry), ErrorCode::InvoiceEmailInProgress);
    }
    assert_eq!(w.memory.mails().len(), 1);
}

#[tokio::test]
async fn a_failed_record_after_delivery_is_retried_before_giving_up() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    w.memory.fail_next_record_email(1);
    let sent = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap();
    assert!(sent.email.emailed_at.is_some());
    assert_eq!(w.memory.mails().len(), 1);
    assert!(w.memory.invoice_email(w.owner.id, id).emailed_at.is_some());
}

/// A mailer whose first delivery stays "in flight" until released.
struct GatedMailer {
    sent: Arc<std::sync::atomic::AtomicUsize>,
    started: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
}

#[async_trait]
impl Mailer for GatedMailer {
    fn available(&self) -> bool {
        true
    }

    async fn send(&self, _message: EmailMessage) -> DomainResult<()> {
        let earlier = self.sent.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if earlier == 0 {
            self.started.notify_one();
            self.release.notified().await;
        }
        Ok(())
    }
}

struct GatedFactory(Arc<GatedMailer>);

impl MailerFactory for GatedFactory {
    fn build(&self, _smtp: &AccountSmtp, _password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
        Ok(self.0.clone())
    }
}

struct TestClock(std::sync::Mutex<chrono::DateTime<chrono::Utc>>);

impl facturas_backend::application::ports::Clock for TestClock {
    fn now(&self) -> chrono::DateTime<chrono::Utc> {
        *self.0.lock().unwrap()
    }
}

#[tokio::test]
async fn a_second_worker_after_minutes_does_not_resend_while_the_first_is_still_delivering() {
    use crate::fakes::{FakeResolver, MicrosoftParts, NoOAuth};
    use facturas_backend::infrastructure::microsoft::UnavailableMicrosoft;

    let memory = Memory::default();
    let cipher = SecretCipher::new(Some([9; 32]));
    let owner = memory.add_user("owner", facturas_backend::domain::user::Role::User);
    let senders = Arc::new(MemSenders::default());
    senders.add(
        owner.id,
        "Principal",
        StoredAccountSmtp {
            smtp: AccountSmtp {
                host: "smtp.example.test".into(),
                from_email: "me@example.test".into(),
                enabled: true,
                password_set: true,
                ..AccountSmtp::default()
            },
            sealed_password: Some(cipher.seal(PASSWORD.as_bytes()).unwrap()),
        },
    );
    let sent = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let clock = Arc::new(TestClock(std::sync::Mutex::new(chrono::Utc::now())));
    let services = memory.services_with_microsoft(
        senders,
        Arc::new(cipher),
        Arc::new(GatedFactory(Arc::new(GatedMailer {
            sent: sent.clone(),
            started: started.clone(),
            release: release.clone(),
        }))),
        Arc::new(FakeResolver::default()),
        false,
        MicrosoftParts {
            repository: Arc::new(NoOAuth),
            oauth: Arc::new(UnavailableMicrosoft),
            clock: clock.clone(),
        },
    );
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

    let first = services.invoice_mail.send_automatic(owner.id, id);
    let second = async {
        started.notified().await;
        // Minutes later (the recurring lease lapsed): another worker arrives
        // while the first delivery is still going.
        *clock.0.lock().unwrap() += chrono::Duration::minutes(4);
        let outcome = services.invoice_mail.send_automatic(owner.id, id).await;
        release.notify_one();
        outcome
    };
    let (first, second) = tokio::join!(first, second);
    assert!(first.is_ok(), "{first:?}");
    assert_eq!(code(second), ErrorCode::InvoiceEmailInProgress);
    assert_eq!(sent.load(std::sync::atomic::Ordering::SeqCst), 1);
}

/// A mailer that never answers.
struct HangingFactory(Arc<std::sync::atomic::AtomicUsize>);

struct HangingMailer(Arc<std::sync::atomic::AtomicUsize>);

#[async_trait]
impl Mailer for HangingMailer {
    fn available(&self) -> bool {
        true
    }

    async fn send(&self, _message: EmailMessage) -> DomainResult<()> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        std::future::pending().await
    }
}

impl MailerFactory for HangingFactory {
    fn build(&self, _smtp: &AccountSmtp, _password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
        Ok(Arc::new(HangingMailer(self.0.clone())))
    }
}

/// Services over a mailer of the test's own, one issued invoice and its
/// owner.
async fn world_with_factory(
    factory: Arc<dyn MailerFactory>,
) -> (
    Memory,
    facturas_backend::application::Services,
    facturas_backend::domain::user::User,
    i64,
) {
    let memory = Memory::default();
    let cipher = SecretCipher::new(Some([9; 32]));
    let owner = memory.add_user("owner", facturas_backend::domain::user::Role::User);
    let senders = Arc::new(MemSenders::default());
    senders.add(
        owner.id,
        "Principal",
        StoredAccountSmtp {
            smtp: AccountSmtp {
                host: "smtp.example.test".into(),
                from_email: "me@example.test".into(),
                enabled: true,
                password_set: true,
                ..AccountSmtp::default()
            },
            sealed_password: Some(cipher.seal(PASSWORD.as_bytes()).unwrap()),
        },
    );
    let services = memory.services_with(senders, Arc::new(cipher), factory);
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
    (memory, services, owner, id)
}

async fn email_state(
    services: &facturas_backend::application::Services,
    owner: &facturas_backend::domain::user::User,
    id: i64,
) -> facturas_backend::domain::invoice::InvoiceEmail {
    services
        .invoices
        .get(owner, owner.id, id)
        .await
        .unwrap()
        .email
}

fn confirmed() -> SendChoice {
    SendChoice {
        confirm_resend: true,
        ..SendChoice::default()
    }
}

#[tokio::test]
async fn the_claim_marks_the_attempt_and_a_recorded_success_clears_it() {
    let sent = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let (_memory, services, owner, id) =
        world_with_factory(Arc::new(GatedFactory(Arc::new(GatedMailer {
            sent: sent.clone(),
            started: started.clone(),
            release: release.clone(),
        }))))
        .await;
    assert_eq!(
        email_state(&services, &owner, id).await.attempt_started_at,
        None
    );
    let send = services.invoice_mail.send(&owner, owner.id, id, None);
    let watch = async {
        started.notified().await;
        let during = email_state(&services, &owner, id).await;
        release.notify_one();
        during
    };
    let (outcome, during) = tokio::join!(send, watch);
    assert!(outcome.is_ok(), "{outcome:?}");
    // While the delivery runs the attempt is marked and claimed, and that is
    // not "unconfirmed" (a send is under way).
    assert!(during.attempt_started_at.is_some());
    assert!(during.claim_until.is_some());
    assert!(!during.is_unconfirmed(chrono::Utc::now()));
    let after = email_state(&services, &owner, id).await;
    assert!(after.emailed_at.is_some());
    assert_eq!(after.attempt_started_at, None);
    assert_eq!(after.claim_until, None);
}

#[tokio::test]
async fn a_refused_delivery_clears_the_marker_and_the_retry_needs_no_confirmation() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    w.memory.fail_next_mails(vec![
        Failure::new(ErrorCode::EmailSendFailed).with(ErrorParam::Reason, "mailbox full"),
    ]);
    let failure = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::EmailSendFailed);
    let stored = email_state(&w.services, &w.owner, id).await;
    assert_eq!(stored.attempt_started_at, None);
    assert!(!stored.is_unconfirmed(chrono::Utc::now()));
    assert!(
        w.services
            .invoice_mail
            .send(&w.owner, w.owner.id, id, None)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_send_that_never_reached_the_server_leaves_no_marker() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    w.memory.turn_mailer_off();
    let failure = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::SmtpNotConfigured);
    assert_eq!(
        email_state(&w.services, &w.owner, id)
            .await
            .attempt_started_at,
        None
    );
}

#[tokio::test]
async fn a_process_that_dies_after_smtp_accepted_leaves_the_invoice_unconfirmed() {
    let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (memory, services, owner, id) =
        world_with_factory(Arc::new(HangingFactory(attempts.clone()))).await;
    // The delivery is under way when the process dies: its future is dropped
    // with the claim and the marker still stored.
    let dying = tokio::time::timeout(
        std::time::Duration::from_millis(300),
        services.invoice_mail.send(&owner, owner.id, id, None),
    )
    .await;
    assert!(dying.is_err());
    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 1);
    // The claim lapses; nobody confirmed anything.
    memory.lapse_email_claim(owner.id, id);
    let state = email_state(&services, &owner, id).await;
    assert!(state.is_unconfirmed(chrono::Utc::now()), "{state:?}");
    for automatic in [false, true] {
        let retry = if automatic {
            services.invoice_mail.send_automatic(owner.id, id).await
        } else {
            services.invoice_mail.send(&owner, owner.id, id, None).await
        };
        assert_eq!(code(retry), ErrorCode::InvoiceEmailUnconfirmed);
    }
    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_record_that_keeps_failing_leaves_the_invoice_unconfirmed_once_the_claim_lapses() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    w.memory.fail_next_record_email(100);
    let failure = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::InternalUnexpected);
    w.memory.fail_next_record_email(0);
    // Under the live claim it is a send in progress, not yet unconfirmed.
    let live = email_state(&w.services, &w.owner, id).await;
    assert!(!live.is_unconfirmed(chrono::Utc::now()));
    w.memory.lapse_email_claim(w.owner.id, id);
    let lapsed = email_state(&w.services, &w.owner, id).await;
    assert!(lapsed.is_unconfirmed(chrono::Utc::now()), "{lapsed:?}");
    for automatic in [false, true] {
        let retry = if automatic {
            w.services.invoice_mail.send_automatic(w.owner.id, id).await
        } else {
            w.services
                .invoice_mail
                .send(&w.owner, w.owner.id, id, None)
                .await
        };
        assert_eq!(code(retry), ErrorCode::InvoiceEmailUnconfirmed);
    }
    assert_eq!(w.memory.mails().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_delivery_that_hits_the_deadline_is_recorded_and_left_unconfirmed_at_once() {
    let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (memory, services, owner, id) =
        world_with_factory(Arc::new(HangingFactory(attempts.clone()))).await;
    let failure = services
        .invoice_mail
        .send(&owner, owner.id, id, None)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::EmailSendFailed);
    // The failure is still stored with its text, and the claim is not taken
    // again: the marker alone keeps the invoice from being resent.
    assert!(memory.invoice_email(owner.id, id).error.is_some());
    let state = email_state(&services, &owner, id).await;
    assert_eq!(state.claim_until, None);
    assert!(state.is_unconfirmed(chrono::Utc::now()), "{state:?}");
    for automatic in [false, true] {
        let retry = if automatic {
            services.invoice_mail.send_automatic(owner.id, id).await
        } else {
            services.invoice_mail.send(&owner, owner.id, id, None).await
        };
        assert_eq!(code(retry), ErrorCode::InvoiceEmailUnconfirmed);
    }
    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 1);
}

/// An invoice delivered once whose outcome was never stored, claim lapsed.
async fn unconfirmed_invoice(w: &World) -> i64 {
    let id = issued_invoice(w, "billing@acme.test").await;
    w.memory.fail_next_record_email(100);
    let _ = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await;
    w.memory.fail_next_record_email(0);
    w.memory.lapse_email_claim(w.owner.id, id);
    id
}

#[tokio::test]
async fn a_confirmed_resend_sends_an_unconfirmed_invoice_once_and_records_it() {
    let w = shared_world().await;
    let id = unconfirmed_invoice(&w).await;
    assert_eq!(w.memory.mails().len(), 1);
    let sent = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, confirmed())
        .await
        .unwrap();
    assert!(sent.email.emailed_at.is_some());
    assert_eq!(sent.email.attempt_started_at, None);
    assert!(!sent.email.is_unconfirmed(chrono::Utc::now()));
    assert_eq!(w.memory.mails().len(), 2);
    // Now it is emailed: a second confirmed send is still refused.
    let again = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, confirmed())
        .await;
    assert_eq!(code(again), ErrorCode::InvoiceAlreadyEmailed);
    assert_eq!(w.memory.mails().len(), 2);
}

#[tokio::test]
async fn a_confirmation_gets_past_neither_an_emailed_invoice_nor_a_live_claim() {
    let w = shared_world().await;
    // Emailed: still `invoice.already_emailed`.
    let emailed = issued_invoice(&w, "billing@acme.test").await;
    w.services
        .invoice_mail
        .send(&w.owner, w.owner.id, emailed, None)
        .await
        .unwrap();
    let again = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, emailed, confirmed())
        .await;
    assert_eq!(code(again), ErrorCode::InvoiceAlreadyEmailed);
    // A send under way (marker and live claim): still `in progress`.
    let busy = issued_invoice_numbered(&w, "000002").await;
    w.memory.fail_next_record_email(100);
    let _ = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, busy, None)
        .await;
    w.memory.fail_next_record_email(0);
    let before = w.memory.mails().len();
    let retry = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, busy, confirmed())
        .await;
    assert_eq!(code(retry), ErrorCode::InvoiceEmailInProgress);
    assert_eq!(w.memory.mails().len(), before);
}

#[tokio::test]
async fn the_unconfirmed_state_shows_only_when_an_attempt_may_have_been_delivered() {
    let w = shared_world().await;
    let id = unconfirmed_invoice(&w).await;
    let now = chrono::Utc::now();
    assert!(
        email_state(&w.services, &w.owner, id)
            .await
            .is_unconfirmed(now)
    );
    w.services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, confirmed())
        .await
        .unwrap();
    assert!(
        !email_state(&w.services, &w.owner, id)
            .await
            .is_unconfirmed(now)
    );
}

// `a_delivery_the_server_refused_releases_its_claim` is pinned by the
// existing `a_failed_attempt_is_stored_and_can_be_retried`.

/// A failure of the mail transport whose outcome is unknown: the connection
/// was lost after the body, or the reply could not be read.
fn unknown_outcome(reason: &str) -> Failure {
    Failure::new(ErrorCode::EmailSendFailed)
        .with(ErrorParam::Reason, reason)
        .with_unknown_outcome()
}

#[tokio::test]
async fn a_delivery_with_an_unknown_outcome_is_recorded_and_left_unconfirmed() {
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    w.memory
        .fail_next_mails(vec![unknown_outcome("network error: connection reset")]);
    let failure = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap_err();
    // The user still gets the same answer, and nothing of the distinction.
    assert_eq!(failure.code, ErrorCode::EmailSendFailed);
    // The failure and its text are stored as for any other failure.
    let stored = w.memory.invoice_email(w.owner.id, id);
    assert_eq!(
        stored.error.as_deref(),
        Some("network error: connection reset")
    );
    // The marker stays, no claim is held: unconfirmed at once.
    let state = email_state(&w.services, &w.owner, id).await;
    assert!(state.attempt_started_at.is_some(), "{state:?}");
    assert_eq!(state.claim_until, None);
    assert!(state.is_unconfirmed(chrono::Utc::now()), "{state:?}");
    // Neither send goes out without a person's confirmation.
    for automatic in [false, true] {
        let retry = if automatic {
            w.services.invoice_mail.send_automatic(w.owner.id, id).await
        } else {
            w.services
                .invoice_mail
                .send(&w.owner, w.owner.id, id, None)
                .await
        };
        assert_eq!(code(retry), ErrorCode::InvoiceEmailUnconfirmed);
    }
    assert_eq!(w.memory.mails().len(), 0);
    // A confirmed resend sends once and records it.
    let sent = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, confirmed())
        .await
        .unwrap();
    assert!(sent.email.emailed_at.is_some());
    assert_eq!(sent.email.attempt_started_at, None);
    assert_eq!(w.memory.mails().len(), 1);
}

#[tokio::test]
async fn a_definite_refusal_clears_the_marker_whatever_text_it_carries() {
    // The reason of an unknown outcome and of a refusal can read alike: only
    // the flag decides, never the text.
    let w = shared_world().await;
    let id = issued_invoice(&w, "billing@acme.test").await;
    w.memory.fail_next_mails(vec![
        Failure::new(ErrorCode::EmailSendFailed)
            .with(ErrorParam::Reason, "network error: connection reset"),
    ]);
    let failure = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::EmailSendFailed);
    let state = email_state(&w.services, &w.owner, id).await;
    assert_eq!(state.attempt_started_at, None);
    assert!(!state.is_unconfirmed(chrono::Utc::now()));
    assert!(
        w.services
            .invoice_mail
            .send(&w.owner, w.owner.id, id, None)
            .await
            .is_ok()
    );
    assert_eq!(w.memory.mails().len(), 1);
}

#[tokio::test]
async fn an_unknown_outcome_after_a_confirmed_resend_is_unconfirmed_again() {
    let w = shared_world().await;
    let id = unconfirmed_invoice(&w).await;
    w.memory
        .fail_next_mails(vec![unknown_outcome("incomplete response")]);
    let failure = w
        .services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, confirmed())
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::EmailSendFailed);
    let state = email_state(&w.services, &w.owner, id).await;
    assert!(state.is_unconfirmed(chrono::Utc::now()), "{state:?}");
}

/// Both kinds of transport failure, with the same reason text.
fn both_kinds_of_failure() -> [Failure; 2] {
    [
        Failure::new(ErrorCode::EmailSendFailed).with(ErrorParam::Reason, "connection lost"),
        unknown_outcome("connection lost"),
    ]
}

/// A sender whose mailer fails every send with the given failure.
struct FailingFactory(Failure);

struct FailingMailer(Failure);

#[async_trait]
impl Mailer for FailingMailer {
    fn available(&self) -> bool {
        true
    }

    async fn send(&self, _message: EmailMessage) -> DomainResult<()> {
        Err(self.0.clone())
    }
}

impl MailerFactory for FailingFactory {
    fn build(&self, _smtp: &AccountSmtp, _password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
        Ok(Arc::new(FailingMailer(self.0.clone())))
    }
}

#[tokio::test]
async fn a_test_send_fails_the_same_way_for_a_refusal_and_for_an_unknown_outcome() {
    use facturas_backend::application::smtp::TestEmailRequest;
    for failure in both_kinds_of_failure() {
        let (_memory, services, owner, _id) =
            world_with_factory(Arc::new(FailingFactory(failure))).await;
        let sender = services
            .smtp
            .list(&owner, owner.id)
            .await
            .unwrap()
            .remove(0);
        let request = TestEmailRequest {
            to: Some("dest@example.com"),
            ..TestEmailRequest::default()
        };
        let failure = services
            .smtp
            .send_test(&owner, owner.id, sender.id, &request)
            .await
            .unwrap_err();
        assert_eq!(failure.code, ErrorCode::SmtpTestFailed);
        assert_eq!(failure.param(ErrorParam::Reason), Some("connection lost"));
        assert!(!failure.outcome_unknown, "{failure:?}");
    }
}

#[tokio::test]
async fn a_code_email_fails_the_same_way_for_a_refusal_and_for_an_unknown_outcome() {
    for failure in both_kinds_of_failure() {
        let w = shared_world().await;
        w.memory.fail_next_mails(vec![failure]);
        let failed = w
            .services
            .mfa
            .set_email(&w.owner, "ana@example.com")
            .await
            .unwrap_err();
        assert_eq!(failed.code, ErrorCode::EmailSendFailed);
        assert_eq!(failed.param(ErrorParam::Reason), Some("connection lost"));
    }
}

#[tokio::test]
async fn a_delivery_through_an_account_sender_keeps_the_flag_and_redacts_the_reason() {
    // The invoice path goes through the sender's mailer: its refusal clears
    // the marker, its unknown outcome keeps it, and the password never shows.
    for unconfirmed in [false, true] {
        let reason = format!("rejected {PASSWORD}");
        let failure =
            Failure::new(ErrorCode::EmailSendFailed).with(ErrorParam::Reason, reason.as_str());
        let failure = if unconfirmed {
            failure.with_unknown_outcome()
        } else {
            failure
        };
        let (memory, services, owner, id) =
            world_with_factory(Arc::new(FailingFactory(failure))).await;
        let failed = services
            .invoice_mail
            .send(&owner, owner.id, id, None)
            .await
            .unwrap_err();
        assert_eq!(failed.code, ErrorCode::EmailSendFailed);
        let stored = memory.invoice_email(owner.id, id).error.unwrap();
        assert!(!stored.contains(PASSWORD), "{stored}");
        let state = email_state(&services, &owner, id).await;
        assert_eq!(state.is_unconfirmed(chrono::Utc::now()), unconfirmed);
    }
}

#[tokio::test]
async fn an_unreachable_mail_server_is_a_plain_failure_that_can_be_retried_at_once() {
    use facturas_backend::infrastructure::mail::TimedSmtpMailerFactory;
    // The real mailer against a host that does not resolve: no session is
    // ever established, so the invoice is not left unconfirmed.
    let factory = TimedSmtpMailerFactory::new(std::time::Duration::from_millis(300));
    let (_memory, services, owner, id) = world_with_factory(Arc::new(factory)).await;
    for _ in 0..2 {
        let failure = services
            .invoice_mail
            .send(&owner, owner.id, id, None)
            .await
            .unwrap_err();
        assert_eq!(failure.code, ErrorCode::EmailSendFailed);
        let state = email_state(&services, &owner, id).await;
        assert_eq!(state.attempt_started_at, None, "{state:?}");
        assert!(!state.is_unconfirmed(chrono::Utc::now()));
        assert!(state.error.is_some());
    }
}

#[tokio::test]
async fn a_notice_a_code_email_and_a_test_do_not_ask_for_the_session_check_but_the_invoice_does() {
    let w = shared_world().await;
    // A code email (the server's mailer) and a notice.
    w.services
        .mfa
        .set_email(&w.owner, "ana@example.com")
        .await
        .unwrap();
    let code = w.memory.last_code();
    w.services.mfa.verify_email(&w.owner, &code).await.unwrap();
    let admin = w.memory.add_admin_granted_user("boss");
    w.services
        .users
        .set_disabled(&admin, w.owner.id, true)
        .await
        .unwrap();
    w.services.users.notifier().settled().await;
    assert!(!w.memory.mails().is_empty());
    assert_eq!(w.memory.checked_mails(), 0);
    // An invoice delivery asks for it, once.
    let id = issued_invoice(&w, "billing@acme.test").await;
    w.services
        .invoice_mail
        .send(&w.owner, w.owner.id, id, None)
        .await
        .unwrap();
    assert_eq!(w.memory.checked_mails(), 1);
}

/// Counts which way a message was sent through an account sender's mailer.
#[derive(Default)]
struct SpyCounts {
    plain: std::sync::atomic::AtomicUsize,
    checked: std::sync::atomic::AtomicUsize,
}

struct SpyFactory(Arc<SpyCounts>);

struct SpyMailer(Arc<SpyCounts>);

#[async_trait]
impl Mailer for SpyMailer {
    fn available(&self) -> bool {
        true
    }

    async fn send(&self, _message: EmailMessage) -> DomainResult<()> {
        self.0
            .plain
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    async fn send_with_known_outcome(&self, _message: EmailMessage) -> DomainResult<()> {
        self.0
            .checked
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
}

impl MailerFactory for SpyFactory {
    fn build(&self, _smtp: &AccountSmtp, _password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
        Ok(Arc::new(SpyMailer(self.0.clone())))
    }
}

#[tokio::test]
async fn a_test_send_does_not_ask_for_the_session_check_and_the_invoice_delivery_does() {
    use facturas_backend::application::smtp::TestEmailRequest;
    use std::sync::atomic::Ordering::SeqCst;
    let counts = Arc::new(SpyCounts::default());
    let (_memory, services, owner, id) =
        world_with_factory(Arc::new(SpyFactory(counts.clone()))).await;
    let sender = services
        .smtp
        .list(&owner, owner.id)
        .await
        .unwrap()
        .remove(0);
    let request = TestEmailRequest {
        to: Some("dest@example.com"),
        ..TestEmailRequest::default()
    };
    services
        .smtp
        .send_test(&owner, owner.id, sender.id, &request)
        .await
        .unwrap();
    assert_eq!(
        (counts.plain.load(SeqCst), counts.checked.load(SeqCst)),
        (1, 0)
    );
    services
        .invoice_mail
        .send(&owner, owner.id, id, None)
        .await
        .unwrap();
    assert_eq!(
        (counts.plain.load(SeqCst), counts.checked.load(SeqCst)),
        (1, 1)
    );
}
