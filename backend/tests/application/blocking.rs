//! CPU-heavy work (password hashing, PDF rendering) must not occupy the
//! async worker threads. The tests run on the default current-thread
//! runtime: a fake that waits for a signal only another async task can send
//! sees the signal only when the work ran off the async thread.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use facturas_backend::application::invoices::InvoiceDocument;
use facturas_backend::application::ports::{InvoiceRenderer, PasswordHasher, RenderedInvoice};
use facturas_backend::domain::error::{DomainResult, ErrorCode};
use facturas_backend::domain::user::Role;

use crate::fakes::Memory;
use crate::{LoginSession, client};
use crate::{client_input, invoice_input};

const WAIT: Duration = Duration::from_secs(3);

/// A gate that opens when another async task sends on `Opener`.
struct Gate(Mutex<Receiver<()>>);

struct Opener(Sender<()>);

fn gate() -> (Gate, Opener) {
    let (tx, rx) = channel();
    (Gate(Mutex::new(rx)), Opener(tx))
}

impl Gate {
    fn passes(&self) -> bool {
        self.0.lock().unwrap().recv_timeout(WAIT).is_ok()
    }
}

/// Opens the gate from a separate async task; it can only run when the
/// current-thread runtime is free.
fn open_from_another_task(opener: Opener) {
    tokio::spawn(async move {
        let _ = opener.0.send(());
    });
}

struct GatedHasher {
    inner: Memory,
    gate: Gate,
}

impl PasswordHasher for GatedHasher {
    fn hash(&self, password: &str) -> DomainResult<String> {
        if !self.gate.passes() {
            return Err(facturas_backend::domain::error::Failure::internal(
                "ran on the async thread",
            ));
        }
        self.inner.hash(password)
    }

    fn verify(&self, password: &str, hash: &str) -> bool {
        self.gate.passes() && self.inner.verify(password, hash)
    }
}

struct PanickingHasher;

impl PasswordHasher for PanickingHasher {
    fn hash(&self, _password: &str) -> DomainResult<String> {
        panic!("hasher exploded");
    }

    fn verify(&self, _password: &str, _hash: &str) -> bool {
        panic!("hasher exploded");
    }
}

struct CountingRenderer {
    calls: AtomicUsize,
    gate: Option<Gate>,
}

impl CountingRenderer {
    fn plain() -> Arc<Self> {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            gate: None,
        })
    }
}

impl InvoiceRenderer for CountingRenderer {
    fn render(&self, _document: &InvoiceDocument) -> RenderedInvoice {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let on_time = self.gate.as_ref().is_none_or(Gate::passes);
        RenderedInvoice {
            file_name: "invoice.pdf".into(),
            content_type: "application/pdf".into(),
            bytes: if on_time {
                b"%PDF".to_vec()
            } else {
                b"ran on the async thread".to_vec()
            },
        }
    }
}

#[tokio::test]
async fn verifying_a_password_does_not_occupy_the_async_thread() {
    let memory = Memory::default();
    memory.add_user("owner", Role::User);
    let (gate, opener) = gate();
    let services = memory.services_with_cpu_work(
        Arc::new(GatedHasher {
            inner: memory.clone(),
            gate,
        }),
        CountingRenderer::plain(),
    );
    open_from_another_task(opener);
    let session = services
        .auth
        .login_session("owner", "password-owner", &client("1.1.1.1"))
        .await;
    assert!(session.is_ok(), "{:?}", session.err());
}

#[tokio::test]
async fn hashing_a_password_does_not_occupy_the_async_thread() {
    let memory = Memory::default();
    let admin = memory.add_user("admin", Role::Admin);
    let target = memory.add_user("target", Role::User);
    let (gate, opener) = gate();
    let services = memory.services_with_cpu_work(
        Arc::new(GatedHasher {
            inner: memory.clone(),
            gate,
        }),
        CountingRenderer::plain(),
    );
    open_from_another_task(opener);
    let result = services
        .users
        .reset_password(&admin, target.id, "a-brand-new-password")
        .await;
    assert!(result.is_ok(), "{:?}", result.err());
}

#[tokio::test]
async fn a_panic_while_verifying_fails_the_login_with_an_internal_error() {
    let memory = Memory::default();
    memory.add_user("owner", Role::User);
    let services =
        memory.services_with_cpu_work(Arc::new(PanickingHasher), CountingRenderer::plain());
    let failure = services
        .auth
        .login_session("owner", "password-owner", &client("1.1.1.1"))
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::InternalUnexpected);
}

#[tokio::test]
async fn a_panic_while_hashing_fails_the_password_change_and_keeps_the_old_one() {
    let memory = Memory::default();
    let owner = memory.add_user("owner", Role::User);
    let before = memory.password_hash_of("owner");
    let services =
        memory.services_with_cpu_work(Arc::new(PanickingHasher), CountingRenderer::plain());
    let failure = services
        .users
        .change_own_password(&owner, 1, "password-owner", "another-long-password")
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::InternalUnexpected);
    assert_eq!(memory.password_hash_of("owner"), before);
}

/// An owner, a client and one issued invoice; returns the services too.
async fn with_invoice(
    renderer: Arc<CountingRenderer>,
) -> (
    facturas_backend::application::Services,
    facturas_backend::domain::user::User,
    i64,
) {
    let memory = Memory::default();
    let owner = memory.add_user("owner", Role::User);
    let services = memory.services_with_cpu_work(Arc::new(memory.clone()), renderer);
    let client = services
        .clients
        .create(&owner, owner.id, &client_input("Acme", "J-1"))
        .await
        .unwrap();
    let id = services
        .invoices
        .create(&owner, owner.id, invoice_input("000001", client.id))
        .await
        .unwrap()
        .invoice
        .id;
    (services, owner, id)
}

#[tokio::test]
async fn rendering_the_pdf_does_not_occupy_the_async_thread() {
    let (gate, opener) = gate();
    let renderer = Arc::new(CountingRenderer {
        calls: AtomicUsize::new(0),
        gate: Some(gate),
    });
    let (services, owner, id) = with_invoice(renderer.clone()).await;
    open_from_another_task(opener);
    let rendered = services
        .invoices
        .render_pdf(&owner, owner.id, id)
        .await
        .unwrap();
    assert_eq!(rendered.bytes, b"%PDF");
}

/// Sends the invoice's email with a flagged attachment and `attach_pdf`
/// set as given; returns how many times the renderer ran.
async fn renders_for_a_send(attach_pdf: bool) -> usize {
    let renderer = CountingRenderer::plain();
    let (services, owner, id) = with_invoice(renderer.clone()).await;
    let current = services.invoices.get(&owner, owner.id, id).await.unwrap();
    let mut billing = client_input("Acme", "J-1");
    billing.billing_email = "billing@acme.test".into();
    services
        .clients
        .update(&owner, owner.id, current.invoice.client_id, &billing)
        .await
        .unwrap();
    let mut input = invoice_input("000001", current.invoice.client_id);
    input.attach_pdf = Some(attach_pdf);
    services
        .invoices
        .update(&owner, owner.id, id, input)
        .await
        .unwrap();
    let files = services
        .attachments
        .upload(
            &owner,
            owner.id,
            id,
            &mut crate::FakeUpload::new(vec![Ok(crate::upload("a.txt", b"hello"))]),
        )
        .await
        .unwrap();
    services
        .attachments
        .set_send_by_email(&owner, owner.id, id, files[0].id, true)
        .await
        .unwrap();
    services
        .invoice_mail
        .send(&owner, owner.id, id, None)
        .await
        .unwrap();
    renderer.calls.load(Ordering::SeqCst)
}

#[tokio::test]
async fn an_email_without_the_pdf_never_renders_it() {
    assert_eq!(renders_for_a_send(false).await, 0);
}

#[tokio::test]
async fn an_email_with_the_pdf_renders_it_once() {
    assert_eq!(renders_for_a_send(true).await, 1);
}

/// A configurable hasher that records how it is used.
#[derive(Default)]
struct ProbeHasher {
    inner: Memory,
    current: AtomicUsize,
    peak: AtomicUsize,
    verifies: AtomicUsize,
    hashes: AtomicUsize,
    entered: std::sync::atomic::AtomicBool,
    hold_until_released: std::sync::atomic::AtomicBool,
    released: std::sync::atomic::AtomicBool,
    fail_first_hash: std::sync::atomic::AtomicBool,
    panic_verify: std::sync::atomic::AtomicBool,
    pause: Duration,
}

impl PasswordHasher for ProbeHasher {
    fn hash(&self, password: &str) -> DomainResult<String> {
        self.hashes.fetch_add(1, Ordering::SeqCst);
        if self.fail_first_hash.swap(false, Ordering::SeqCst) {
            return Err(facturas_backend::domain::error::Failure::internal(
                "first hash fails",
            ));
        }
        self.inner.hash(password)
    }

    fn verify(&self, password: &str, hash: &str) -> bool {
        if self.panic_verify.load(Ordering::SeqCst) {
            panic!("hasher exploded");
        }
        self.verifies.fetch_add(1, Ordering::SeqCst);
        let now = self.current.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        self.entered.store(true, Ordering::SeqCst);
        std::thread::sleep(self.pause);
        while self.hold_until_released.load(Ordering::SeqCst)
            && !self.released.load(Ordering::SeqCst)
        {
            std::thread::sleep(Duration::from_millis(1));
        }
        self.current.fetch_sub(1, Ordering::SeqCst);
        self.inner.verify(password, hash)
    }
}

fn probe(memory: &Memory) -> Arc<ProbeHasher> {
    Arc::new(ProbeHasher {
        inner: memory.clone(),
        ..ProbeHasher::default()
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn password_work_never_exceeds_the_permit_count() {
    let memory = Memory::default();
    memory.add_user("owner", Role::User);
    let hasher = Arc::new(ProbeHasher {
        inner: memory.clone(),
        pause: Duration::from_millis(30),
        ..ProbeHasher::default()
    });
    let services = memory.services_with_cpu_work(hasher.clone(), CountingRenderer::plain());
    let services = Arc::new(services);
    let mut tasks = Vec::new();
    for n in 0..96 {
        let services = services.clone();
        tasks.push(tokio::spawn(async move {
            services
                .auth
                .login_session("owner", "password-owner", &client(&format!("10.0.0.{n}")))
                .await
                .is_ok()
        }));
    }
    for task in tasks {
        assert!(task.await.unwrap());
    }
    let limit = facturas_backend::application::blocking::password_permit_count();
    assert!(limit >= 2);
    let peak = hasher.peak.load(Ordering::SeqCst);
    assert!(peak <= limit, "peak {peak} above the limit {limit}");
}

#[tokio::test]
async fn a_dropped_request_keeps_its_permit_until_the_hash_ends() {
    use facturas_backend::application::blocking::{Limiter, verify_password_with};
    let memory = Memory::default();
    let hasher = Arc::new(ProbeHasher {
        inner: memory.clone(),
        hold_until_released: std::sync::atomic::AtomicBool::new(true),
        ..ProbeHasher::default()
    });
    let port: Arc<dyn PasswordHasher> = hasher.clone();
    let limiter = Limiter::new(1);
    let request = {
        let limiter = limiter.clone();
        tokio::spawn(async move { verify_password_with(&limiter, &port, "pw", "hash").await })
    };
    while !hasher.entered.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    // Lets the hasher go even when an assertion below fails.
    struct Release(Arc<ProbeHasher>);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.released.store(true, Ordering::SeqCst);
        }
    }
    let _release = Release(hasher.clone());
    request.abort();
    let _ = request.await;
    assert_eq!(limiter.available(), 0, "the permit left with the request");
    hasher.released.store(true, Ordering::SeqCst);
    let deadline = std::time::Instant::now() + WAIT;
    while limiter.available() == 0 {
        assert!(
            std::time::Instant::now() < deadline,
            "permit never returned"
        );
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test]
async fn a_failed_decoy_hash_is_tried_again() {
    let memory = Memory::default();
    let hasher = probe(&memory);
    hasher.fail_first_hash.store(true, Ordering::SeqCst);
    let services = memory.services_with_cpu_work(hasher.clone(), CountingRenderer::plain());
    let first = services
        .auth
        .login_session("nobody", "whatever", &client("1.1.1.1"))
        .await
        .unwrap_err();
    assert_eq!(first.code, ErrorCode::AuthInvalidCredentials);
    assert_eq!(hasher.verifies.load(Ordering::SeqCst), 0);
    let second = services
        .auth
        .login_session("nobody", "whatever", &client("1.1.1.2"))
        .await
        .unwrap_err();
    assert_eq!(second.code, ErrorCode::AuthInvalidCredentials);
    assert_eq!(hasher.verifies.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_unknown_user_costs_one_verification_like_a_wrong_password() {
    let memory = Memory::default();
    memory.add_user("owner", Role::User);
    let hasher = probe(&memory);
    let services = memory.services_with_cpu_work(hasher.clone(), CountingRenderer::plain());
    let _ = services
        .auth
        .login_session("owner", "wrong", &client("1.1.1.1"))
        .await;
    assert_eq!(hasher.verifies.load(Ordering::SeqCst), 1);
    let _ = services
        .auth
        .login_session("nobody", "wrong", &client("1.1.1.2"))
        .await;
    assert_eq!(hasher.verifies.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_panic_while_verifying_an_unknown_user_still_rejects_as_invalid_credentials() {
    let memory = Memory::default();
    let hasher = probe(&memory);
    hasher.panic_verify.store(true, Ordering::SeqCst);
    let services = memory.services_with_cpu_work(hasher, CountingRenderer::plain());
    let failure = services
        .auth
        .login_session("nobody", "whatever", &client("1.1.1.1"))
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::AuthInvalidCredentials);
}

#[tokio::test]
async fn a_panic_in_the_mfa_and_passkey_password_checks_is_internal_and_never_ok() {
    let memory = Memory::default();
    let owner = memory.add_user("owner", Role::User);
    let hasher = probe(&memory);
    let services = memory.services_with_cpu_work(hasher.clone(), CountingRenderer::plain());
    services
        .mfa
        .set_email(&owner, "owner@example.test")
        .await
        .unwrap();
    let owner = services
        .mfa
        .verify_email(&owner, &memory.last_code())
        .await
        .unwrap();
    services.mfa.setup(&owner).await.unwrap();
    hasher.panic_verify.store(true, Ordering::SeqCst);
    let mfa = services
        .mfa
        .enable(&owner, "password-owner", "000000")
        .await
        .unwrap_err();
    assert_eq!(mfa.code, ErrorCode::InternalUnexpected);
    let passkey = services
        .passkeys
        .start_registration(&owner, "password-owner")
        .await
        .unwrap_err();
    assert_eq!(passkey.code, ErrorCode::InternalUnexpected);
}

#[tokio::test]
async fn concurrent_first_unknown_user_logins_hash_the_decoy_once() {
    let memory = Memory::default();
    let hasher = probe(&memory);
    let services =
        Arc::new(memory.services_with_cpu_work(hasher.clone(), CountingRenderer::plain()));
    let mut tasks = Vec::new();
    for n in 0..8 {
        let services = services.clone();
        tasks.push(tokio::spawn(async move {
            services
                .auth
                .login_session("nobody", "whatever", &client(&format!("2.2.2.{n}")))
                .await
        }));
    }
    for task in tasks {
        assert_eq!(
            task.await.unwrap().unwrap_err().code,
            ErrorCode::AuthInvalidCredentials
        );
    }
    assert_eq!(hasher.hashes.load(Ordering::SeqCst), 1);
}
