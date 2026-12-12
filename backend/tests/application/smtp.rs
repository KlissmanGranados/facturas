use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use facturas_backend::application::Services;
use facturas_backend::application::ports::{EmailMessage, Mailer, MailerFactory};
use facturas_backend::application::smtp::{MailSenderInput, TestEmailRequest};
use facturas_backend::domain::error::{DomainResult, ErrorCode};
use facturas_backend::domain::smtp::{
    AccountSmtp, AccountSmtpInput, MailSender, SmtpTls, StoredAccountSmtp, TEST_EMAIL_BODY,
    TEST_EMAIL_SUBJECT,
};
use facturas_backend::domain::user::{Role, User};
use facturas_backend::infrastructure::security::cipher::SecretCipher;

use crate::code;
use crate::fakes::{FakeResolver, MemSenders, Memory};

/// Counts the mailers built and the messages sent through them.
#[derive(Default)]
struct CountingFactory {
    built: AtomicUsize,
    sent: Arc<AtomicUsize>,
    last: Arc<Mutex<Option<EmailMessage>>>,
}

struct CountingMailer(Arc<AtomicUsize>, Arc<Mutex<Option<EmailMessage>>>);

#[async_trait]
impl Mailer for CountingMailer {
    fn available(&self) -> bool {
        true
    }

    async fn send(&self, message: EmailMessage) -> DomainResult<()> {
        self.0.fetch_add(1, Ordering::SeqCst);
        *self.1.lock().unwrap() = Some(message);
        Ok(())
    }
}

impl MailerFactory for CountingFactory {
    fn build(&self, _smtp: &AccountSmtp, _password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
        self.built.fetch_add(1, Ordering::SeqCst);
        Ok(Arc::new(CountingMailer(
            self.sent.clone(),
            self.last.clone(),
        )))
    }
}

struct Setup {
    services: Services,
    owner: User,
    resolver: Arc<FakeResolver>,
    factory: Arc<CountingFactory>,
    memory: Memory,
    senders: Arc<MemSenders>,
}

fn setup(allow_private_hosts: bool) -> Setup {
    let memory = Memory::default();
    let resolver = Arc::new(FakeResolver::default());
    let factory = Arc::new(CountingFactory::default());
    let senders = Arc::new(MemSenders::default());
    let services = memory.services_with_hosts(
        senders.clone(),
        Arc::new(SecretCipher::new(Some([9; 32]))),
        factory.clone(),
        resolver.clone(),
        allow_private_hosts,
    );
    let owner = memory.add_user("owner", Role::User);
    Setup {
        services,
        owner,
        resolver,
        factory,
        memory,
        senders,
    }
}

fn input(host: &str, password: Option<&str>) -> AccountSmtpInput {
    AccountSmtpInput {
        host: host.into(),
        port: 587,
        tls: "starttls".into(),
        username: "ana@example.com".into(),
        password: password.map(str::to_string),
        from_email: "ana@example.com".into(),
        from_name: "Ana".into(),
        enabled: true,
    }
}

fn to(address: &str) -> TestEmailRequest<'_> {
    TestEmailRequest {
        to: Some(address),
        ..TestEmailRequest::default()
    }
}

impl Setup {
    /// The account's one sender is created on the first save and updated
    /// after, as the single-SMTP settings used to behave.
    async fn save(&self, input: &AccountSmtpInput) -> Result<AccountSmtp, ErrorCode> {
        let request = MailSenderInput {
            name: "Principal".into(),
            smtp: input.clone(),
            microsoft: false,
        };
        let smtp = &self.services.smtp;
        let result = match self.sender().await {
            Some(current) => {
                smtp.update(&self.owner, self.owner.id, current.id, &request)
                    .await
            }
            None => smtp.create(&self.owner, self.owner.id, &request).await,
        };
        result.map(|sender| sender.smtp).map_err(|f| f.code)
    }

    async fn sender(&self) -> Option<MailSender> {
        let list = self
            .services
            .smtp
            .list(&self.owner, self.owner.id)
            .await
            .unwrap();
        list.into_iter().next()
    }

    async fn test(&self) -> Result<(), ErrorCode> {
        let id = self.sender().await.map_or(0, |sender| sender.id);
        self.services
            .smtp
            .send_test(&self.owner, self.owner.id, id, &to("dest@example.com"))
            .await
            .map_err(|failure| failure.code)
    }
}

#[tokio::test]
async fn internal_ip_literals_are_refused_when_saving() {
    let s = setup(false);
    for host in [
        "127.0.0.1",
        "10.0.0.5",
        "::1",
        "[::1]",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "0.0.0.0",
        "224.0.0.1",
        "fd00::1",
        "fe80::1",
        "::ffff:127.0.0.1",
    ] {
        assert_eq!(
            s.save(&input(host, Some("pw"))).await.unwrap_err(),
            ErrorCode::SmtpHostNotAllowed,
            "{host}"
        );
    }
    assert!(s.sender().await.is_none(), "nothing was saved");
    for host in ["8.8.8.8", "2001:4860:4860::8888"] {
        assert!(s.save(&input(host, Some("pw"))).await.is_ok(), "{host}");
    }
}

#[tokio::test]
async fn names_are_resolved_when_saving_and_unresolvable_ones_are_kept() {
    let s = setup(false);
    s.resolver.set("smtp.internal.test", &["10.1.2.3"]);
    s.resolver
        .set("smtp.mixed.test", &["93.184.216.34", "127.0.0.1"]);
    s.resolver.set("smtp.public.test", &["93.184.216.34"]);
    for host in ["smtp.internal.test", "smtp.mixed.test"] {
        assert_eq!(
            s.save(&input(host, Some("pw"))).await.unwrap_err(),
            ErrorCode::SmtpHostNotAllowed,
            "{host}"
        );
    }
    assert!(s.save(&input("smtp.public.test", Some("pw"))).await.is_ok());
    // Resolution may fail now (offline, DNS not ready): the connection check
    // runs again before every send.
    assert!(
        s.save(&input("smtp.unknown.test", Some("pw")))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn the_flag_allows_internal_hosts() {
    let s = setup(true);
    s.resolver.set("smtp.internal.test", &["10.1.2.3"]);
    for host in ["127.0.0.1", "10.0.0.5", "::1", "smtp.internal.test"] {
        assert!(s.save(&input(host, Some("pw"))).await.is_ok(), "{host}");
    }
    assert_eq!(s.test().await, Ok(()));
    assert_eq!(s.factory.sent.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_host_that_turns_internal_is_refused_when_connecting() {
    let s = setup(false);
    s.resolver.set("smtp.rebind.test", &["93.184.216.34"]);
    s.save(&input("smtp.rebind.test", Some("pw")))
        .await
        .unwrap();
    assert_eq!(s.test().await, Ok(()));
    let built = s.factory.built.load(Ordering::SeqCst);

    s.resolver.set("smtp.rebind.test", &["169.254.169.254"]);
    assert_eq!(s.test().await, Err(ErrorCode::SmtpHostNotAllowed));
    let message = EmailMessage {
        to: "x@example.com".into(),
        subject: "s".into(),
        body: "b".into(),
        attachments: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
    };
    assert_eq!(
        code(s.services.smtp.deliver(s.owner.id, None, message).await),
        ErrorCode::SmtpHostNotAllowed
    );
    assert_eq!(
        s.factory.built.load(Ordering::SeqCst),
        built,
        "nothing was built"
    );
    assert_eq!(s.factory.sent.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_server_smtp_is_not_subject_to_the_host_check() {
    let s = setup(false);
    let message = EmailMessage {
        to: "x@example.com".into(),
        subject: "s".into(),
        body: "b".into(),
        attachments: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
    };
    s.services
        .smtp
        .deliver(s.owner.id, None, message)
        .await
        .unwrap();
    assert_eq!(s.memory.mails().len(), 1);
}

#[tokio::test]
async fn changing_host_or_username_requires_the_password_again() {
    let s = setup(false);
    s.save(&input("smtp.example.com", Some("pw")))
        .await
        .unwrap();
    for change in [
        |i: &mut AccountSmtpInput| i.host = "smtp.other.com".into(),
        |i: &mut AccountSmtpInput| i.username = "other@example.com".into(),
    ] {
        for password in [None, Some("")] {
            let mut next = input("smtp.example.com", password);
            change(&mut next);
            assert_eq!(
                s.save(&next).await.unwrap_err(),
                ErrorCode::SmtpPasswordRequired
            );
        }
    }
    let stored = s.sender().await.unwrap().smtp;
    assert_eq!(stored.host, "smtp.example.com", "nothing was saved");
    // A new password makes the change valid.
    let mut moved = input("smtp.other.com", Some("new-pw"));
    moved.username = "other@example.com".into();
    assert!(s.save(&moved).await.is_ok());
}

#[tokio::test]
async fn the_same_host_and_username_keep_an_empty_password() {
    let s = setup(false);
    s.save(&input("smtp.example.com", Some("pw")))
        .await
        .unwrap();
    for password in [None, Some("")] {
        let mut same = input(" SMTP.Example.com ", password);
        same.from_name = "Ana Maria".into();
        let saved = s.save(&same).await.unwrap();
        assert!(saved.password_set);
        assert_eq!(saved.from_name, "Ana Maria");
    }
}

#[tokio::test]
async fn without_a_stored_password_a_host_change_needs_none() {
    let s = setup(false);
    s.save(&input("smtp.example.com", None)).await.unwrap();
    let saved = s.save(&input("smtp.other.com", None)).await.unwrap();
    assert!(!saved.password_set);
}

#[tokio::test]
async fn the_test_email_is_rate_limited_per_account() {
    let s = setup(false);
    s.save(&input("8.8.8.8", Some("pw"))).await.unwrap();
    for _ in 0..5 {
        assert_eq!(s.test().await, Ok(()));
    }
    assert_eq!(s.test().await, Err(ErrorCode::AuthRateLimited));
    assert_eq!(s.factory.sent.load(Ordering::SeqCst), 5);
    // Another account has its own budget.
    let other = s.memory.add_user("other", Role::User);
    let created = s
        .services
        .smtp
        .create(
            &other,
            other.id,
            &MailSenderInput {
                name: "Otro".into(),
                smtp: input("8.8.8.8", Some("pw")),
                microsoft: false,
            },
        )
        .await
        .unwrap();
    let result = s
        .services
        .smtp
        .send_test(&other, other.id, created.id, &to("dest@example.com"))
        .await;
    assert!(result.is_ok(), "{result:?}");
}

#[tokio::test]
async fn the_test_email_carries_the_chosen_recipient_subject_and_body() {
    let s = setup(false);
    s.resolver.set("smtp.example.test", &["93.184.216.34"]);
    s.save(&input("smtp.example.test", Some("pw")))
        .await
        .unwrap();
    let request = TestEmailRequest {
        to: Some("dest@example.com"),
        subject: Some("Asunto de prueba"),
        body: Some("Hola,\nesto es una prueba."),
        ..TestEmailRequest::default()
    };
    let id = s.sender().await.unwrap().id;
    s.services
        .smtp
        .send_test(&s.owner, s.owner.id, id, &request)
        .await
        .unwrap();
    let sent = s.factory.last.lock().unwrap().clone().unwrap();
    assert_eq!(sent.to, "dest@example.com");
    assert_eq!(sent.subject, "Asunto de prueba");
    assert_eq!(sent.body, "Hola,\nesto es una prueba.");

    s.services
        .smtp
        .send_test(&s.owner, s.owner.id, id, &to("dest@example.com"))
        .await
        .unwrap();
    let sent = s.factory.last.lock().unwrap().clone().unwrap();
    assert_eq!(sent.subject, TEST_EMAIL_SUBJECT, "blank keeps the default");
    assert_eq!(sent.body, TEST_EMAIL_BODY);
}

fn plain(username: &str, password: Option<&str>) -> AccountSmtpInput {
    let mut value = input("smtp.example.com", password);
    value.tls = "none".into();
    value.port = 25;
    value.username = username.into();
    value
}

/// A sender stored before credentials without TLS were refused.
fn legacy_sender(s: &Setup) -> i64 {
    let smtp = AccountSmtp {
        host: "smtp.example.com".into(),
        port: 25,
        tls: SmtpTls::None,
        username: "ana@example.com".into(),
        from_email: "ana@example.com".into(),
        from_name: "Ana".into(),
        enabled: true,
        password_set: true,
        ..AccountSmtp::default()
    };
    let sealed = SecretCipher::new(Some([9; 32])).seal(b"pw").unwrap();
    s.senders.add(
        s.owner.id,
        "Antiguo",
        StoredAccountSmtp {
            smtp,
            sealed_password: Some(sealed),
        },
    )
}

#[tokio::test]
async fn creating_a_sender_with_credentials_and_no_tls_is_refused() {
    let s = setup(false);
    assert_eq!(
        s.save(&plain("ana@example.com", Some("secret")))
            .await
            .unwrap_err(),
        ErrorCode::SmtpCredentialsRequireTls
    );
    assert!(s.sender().await.is_none(), "nothing was saved");
}

#[tokio::test]
async fn updating_to_credentials_and_no_tls_is_refused_even_keeping_the_stored_password() {
    let s = setup(false);
    s.save(&input("smtp.example.com", Some("pw")))
        .await
        .unwrap();
    for password in [Some("new-pw"), None, Some("")] {
        assert_eq!(
            s.save(&plain("ana@example.com", password))
                .await
                .unwrap_err(),
            ErrorCode::SmtpCredentialsRequireTls
        );
    }
    assert_eq!(s.sender().await.unwrap().smtp.tls, SmtpTls::StartTls);
}

#[tokio::test]
async fn no_tls_without_credentials_is_accepted() {
    let s = setup(false);
    let saved = s.save(&plain("", None)).await.unwrap();
    assert_eq!(saved.tls, SmtpTls::None);
    // An empty user with an empty password is no credentials either.
    assert!(s.save(&plain("", Some(""))).await.is_ok());
}

#[tokio::test]
async fn every_tls_mode_accepts_credentials() {
    let s = setup(false);
    for tls in ["starttls", "tls"] {
        let mut value = input("smtp.example.com", Some("pw"));
        value.tls = tls.into();
        assert!(s.save(&value).await.is_ok(), "{tls}");
    }
}

#[tokio::test]
async fn a_sender_stored_with_credentials_and_no_tls_keeps_working() {
    let s = setup(false);
    s.resolver.set("smtp.example.com", &["93.184.216.34"]);
    let id = legacy_sender(&s);
    s.test().await.unwrap();
    assert_eq!(s.factory.sent.load(Ordering::SeqCst), 1);
    let smtp = &s.services.smtp;
    smtp.set_default(&s.owner, s.owner.id, id).await.unwrap();
    assert_eq!(s.sender().await.unwrap().smtp.tls, SmtpTls::None);
    // Saving it again as it is stays refused, changing it to TLS is accepted.
    assert_eq!(
        s.save(&plain("ana@example.com", None)).await.unwrap_err(),
        ErrorCode::SmtpCredentialsRequireTls
    );
    let saved = s.save(&input("smtp.example.com", None)).await.unwrap();
    assert_eq!(saved.tls, SmtpTls::StartTls);
    assert!(saved.password_set, "the stored password is kept");
    smtp.delete(&s.owner, s.owner.id, id).await.unwrap();
    assert!(s.sender().await.is_none());
}

#[tokio::test]
async fn a_legacy_sender_can_drop_its_credentials_and_stay_without_tls() {
    let s = setup(false);
    s.resolver.set("smtp.example.com", &["93.184.216.34"]);
    legacy_sender(&s);
    // Without a user the password is never used to authenticate. (The
    // existing rule that a changed user needs the password typed again holds.)
    assert_eq!(
        s.save(&plain("", None)).await.unwrap_err(),
        ErrorCode::SmtpPasswordRequired
    );
    let saved = s.save(&plain("", Some("pw"))).await.unwrap();
    assert_eq!(saved.tls, SmtpTls::None);
    assert!(saved.username.is_empty());
}

#[tokio::test]
async fn a_user_name_of_only_spaces_counts_as_no_credentials() {
    let s = setup(false);
    let saved = s.save(&plain("   ", Some("pw"))).await.unwrap();
    assert_eq!(saved.tls, SmtpTls::None);
    assert!(saved.username.is_empty());
    assert!(s.sender().await.unwrap().smtp.username.is_empty());
}

#[tokio::test]
async fn the_environment_seed_is_not_checked_by_the_save_rule() {
    use facturas_backend::application::system_mail::SeedOutcome;
    let s = setup(false);
    let outcome = s
        .services
        .system_mail
        .seed_and_load(Some(&plain("ana@example.com", Some("pw"))))
        .await
        .unwrap();
    assert_eq!(outcome, SeedOutcome::Seeded);
    let stored = s.services.system_mail.get().await.unwrap().unwrap().stored;
    assert_eq!(stored.smtp.tls, SmtpTls::None);
    assert!(stored.smtp.password_set);
}
