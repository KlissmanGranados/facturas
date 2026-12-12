//! Account notices are sent from tasks of their own: bounded in number and
//! time, and a failure never reaches the caller.

use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use facturas_backend::application::notifications::{Notice, Notifier, NotifierLimits};
use facturas_backend::application::ports::{EmailMessage, Mailer, SettingsRepository};
use facturas_backend::domain::error::{DomainResult, ErrorCode, Failure};
use facturas_backend::domain::user::Role;
use tokio::sync::watch;

use crate::fakes::Memory;

/// A mail host the test steers: it can stop answering, or refuse.
struct SteeredMailer {
    gate: watch::Sender<bool>,
    started: AtomicUsize,
    delivered: Mutex<Vec<EmailMessage>>,
    refuse: Mutex<bool>,
}

impl SteeredMailer {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            gate: watch::channel(true).0,
            started: AtomicUsize::new(0),
            delivered: Mutex::new(Vec::new()),
            refuse: Mutex::new(false),
        })
    }

    fn block(&self) {
        self.gate.send_replace(false);
    }

    fn release(&self) {
        self.gate.send_replace(true);
    }

    fn delivered(&self) -> usize {
        self.delivered.lock().unwrap().len()
    }
}

#[async_trait]
impl Mailer for SteeredMailer {
    fn available(&self) -> bool {
        true
    }

    async fn send(&self, message: EmailMessage) -> DomainResult<()> {
        self.started.fetch_add(1, Ordering::SeqCst);
        let mut gate = self.gate.subscribe();
        let _ = gate.wait_for(|open| *open).await;
        if *self.refuse.lock().unwrap() {
            return Err(Failure::new(ErrorCode::EmailSendFailed));
        }
        self.delivered.lock().unwrap().push(message);
        Ok(())
    }
}

fn notifier(mailer: Arc<SteeredMailer>, slots: usize, deadline: Duration) -> Notifier {
    limited(
        mailer,
        NotifierLimits {
            slots,
            waiting: 0,
            slot_wait: Duration::from_millis(50),
            deadline,
        },
    )
}

fn limited(mailer: Arc<SteeredMailer>, limits: NotifierLimits) -> Notifier {
    let settings: Arc<dyn SettingsRepository> = Arc::new(Memory::default());
    Notifier::with_limits(mailer, settings, limits)
}

/// Waits until `count` sends reached the mail host.
async fn until_started(mailer: &SteeredMailer, count: usize) {
    for _ in 0..200 {
        if mailer.started.load(Ordering::SeqCst) >= count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{count} sends never reached the mail host");
}

/// Everything logged by this test process, captured once.
fn captured_logs() -> Arc<Mutex<Vec<u8>>> {
    static LOGS: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    LOGS.get_or_init(|| {
        struct Sink(Arc<Mutex<Vec<u8>>>);
        impl Write for Sink {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let logs = Arc::new(Mutex::new(Vec::new()));
        let writer = logs.clone();
        let _ = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::WARN)
            .with_writer(move || Sink(writer.clone()))
            .try_init();
        logs
    })
    .clone()
}

fn logged() -> String {
    String::from_utf8_lossy(&captured_logs().lock().unwrap()).to_string()
}

#[tokio::test]
async fn notify_returns_at_once_and_the_notice_is_delivered_afterwards() {
    let mailer = SteeredMailer::new();
    let notifier = notifier(mailer.clone(), 4, Duration::from_secs(30));
    mailer.block();
    notifier.notify(1, Some("ana@example.com"), Notice::AccountDeactivated);
    assert_eq!(mailer.delivered(), 0, "the host has not answered");
    mailer.release();
    notifier.settled().await;
    assert_eq!(mailer.delivered(), 1);
    assert_eq!(mailer.delivered.lock().unwrap()[0].to, "ana@example.com");
}

#[tokio::test]
async fn a_burst_past_the_slots_and_the_queue_is_dropped_and_never_spawns_without_limit() {
    let _ = captured_logs();
    let mailer = SteeredMailer::new();
    let notifier = notifier(mailer.clone(), 2, Duration::from_secs(30));
    mailer.block();
    for user_id in 7100..7110 {
        notifier.notify(user_id, Some("burst@example.com"), Notice::AdminGranted);
    }
    // Let the accepted ones reach the mail host.
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        if mailer.started.load(Ordering::SeqCst) == 2 {
            break;
        }
    }
    assert_eq!(mailer.started.load(Ordering::SeqCst), 2, "only the slots");
    mailer.release();
    notifier.settled().await;
    assert_eq!(mailer.delivered(), 2);
    assert!(
        logged().contains("the waiting queue is full"),
        "{}",
        logged()
    );
    // The slots are free again.
    notifier.notify(7200, Some("burst@example.com"), Notice::AdminRevoked);
    notifier.settled().await;
    assert_eq!(mailer.delivered(), 3);
}

#[tokio::test]
async fn a_notice_the_host_never_answers_is_given_up_and_frees_its_slot() {
    let _ = captured_logs();
    let mailer = SteeredMailer::new();
    let notifier = notifier(mailer.clone(), 1, Duration::from_millis(100));
    mailer.block();
    notifier.notify(7300, Some("stuck@example.com"), Notice::MfaDisabled);
    tokio::time::timeout(Duration::from_secs(5), notifier.settled())
        .await
        .expect("the deadline frees the slot");
    assert_eq!(mailer.delivered(), 0);
    let logs = logged();
    assert!(
        logs.contains("account notification timed out") && logs.contains("user_id=7300"),
        "{logs}"
    );
    assert!(!logs.contains("stuck@example.com"), "no address in logs");
}

#[tokio::test]
async fn a_refused_notice_is_logged_with_its_context_and_without_the_address() {
    let _ = captured_logs();
    let mailer = SteeredMailer::new();
    *mailer.refuse.lock().unwrap() = true;
    let notifier = notifier(mailer.clone(), 2, Duration::from_secs(30));
    notifier.notify(
        7400,
        Some("refused@example.com"),
        Notice::PasswordResetByAdmin,
    );
    notifier.settled().await;
    let logs = logged();
    assert!(
        logs.contains("account notification was not delivered"),
        "{logs}"
    );
    assert!(logs.contains("user_id=7400"), "{logs}");
    assert!(
        logs.contains("notice=\"password_reset_by_admin\"")
            || logs.contains("notice=password_reset_by_admin"),
        "{logs}"
    );
    assert!(logs.contains("email.send_failed"), "{logs}");
    assert!(!logs.contains("refused@example.com"), "no address in logs");
}

#[tokio::test]
async fn a_failing_mailer_never_fails_or_delays_the_admin_action() {
    let memory = Memory::default();
    let services = memory.services();
    let admin = memory.add_admin_granted_user("boss");
    let user = memory.add_user("ana", Role::User);
    services
        .mfa
        .set_email(&user, "ana@example.com")
        .await
        .unwrap();
    let code = memory.last_code();
    let verified = services.mfa.verify_email(&user, &code).await.unwrap();
    memory.fail_next_mails(vec![Failure::new(ErrorCode::EmailSendFailed)]);
    let changed = tokio::time::timeout(
        Duration::from_secs(5),
        services.users.set_disabled(&admin, verified.id, true),
    )
    .await
    .expect("the action must not wait for the notice");
    assert!(changed.unwrap().is_disabled());
    services.users.notifier().settled().await;
}

#[tokio::test]
async fn a_notice_waits_for_a_free_slot_instead_of_being_dropped() {
    let mailer = SteeredMailer::new();
    let notifier = limited(
        mailer.clone(),
        NotifierLimits {
            slots: 1,
            waiting: 4,
            slot_wait: Duration::from_secs(5),
            deadline: Duration::from_secs(30),
        },
    );
    mailer.block();
    for user_id in 7500..7503 {
        notifier.notify(
            user_id,
            Some("wait@example.com"),
            Notice::AccountDeactivated,
        );
    }
    until_started(&mailer, 1).await;
    assert_eq!(mailer.started.load(Ordering::SeqCst), 1, "one slot");
    mailer.release();
    notifier.settled().await;
    assert_eq!(mailer.delivered(), 3, "every notice waited its turn");
}

#[tokio::test]
async fn a_notice_is_dropped_with_a_warning_when_the_wait_runs_out() {
    let _ = captured_logs();
    let mailer = SteeredMailer::new();
    let notifier = limited(
        mailer.clone(),
        NotifierLimits {
            slots: 1,
            waiting: 4,
            slot_wait: Duration::from_millis(150),
            deadline: Duration::from_secs(30),
        },
    );
    mailer.block();
    notifier.notify(7510, Some("first@example.com"), Notice::MfaDisabled);
    notifier.notify(7511, Some("second@example.com"), Notice::MfaDisabled);
    until_started(&mailer, 1).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let logs = logged();
    assert!(
        logs.contains("no free slot in time") && logs.contains("user_id=7511"),
        "{logs}"
    );
    assert!(!logs.contains("second@example.com"), "no address in logs");
    mailer.release();
    notifier.settled().await;
    assert_eq!(mailer.delivered(), 1, "only the one that held the slot");
}

#[tokio::test]
async fn the_notice_queue_is_bounded() {
    let _ = captured_logs();
    let mailer = SteeredMailer::new();
    let notifier = limited(
        mailer.clone(),
        NotifierLimits {
            slots: 1,
            waiting: 2,
            slot_wait: Duration::from_secs(5),
            deadline: Duration::from_secs(30),
        },
    );
    mailer.block();
    for user_id in 7600..7606 {
        notifier.notify(user_id, Some("queue@example.com"), Notice::AdminRevoked);
    }
    let logs = logged();
    for dropped in 7603..7606 {
        assert!(
            logs.contains(&format!("user_id={dropped}")),
            "{dropped} past slot + queue is dropped at once: {logs}"
        );
    }
    mailer.release();
    notifier.settled().await;
    assert_eq!(mailer.delivered(), 3, "one slot plus two waiting");
}

#[tokio::test]
async fn a_silent_mail_host_is_bounded_by_each_caller() {
    let mailer = SteeredMailer::new();
    let notifier = notifier(mailer.clone(), 1, Duration::from_millis(100));
    mailer.block();
    notifier.notify(7700, Some("silent@example.com"), Notice::AdminGranted);
    until_started(&mailer, 1).await;
    // The deadline ends the attempt and frees the slot for the next notice.
    tokio::time::timeout(Duration::from_secs(5), notifier.settled())
        .await
        .expect("a silent host is cut at the notice's deadline");
    mailer.release();
    notifier.notify(7701, Some("silent@example.com"), Notice::AdminGranted);
    notifier.settled().await;
    assert_eq!(
        mailer.delivered(),
        1,
        "the freed slot served the next notice"
    );
}

#[tokio::test]
async fn a_notice_failing_with_an_unknown_outcome_is_dropped_like_any_other_failure() {
    for failure in [
        Failure::new(ErrorCode::EmailSendFailed),
        Failure::new(ErrorCode::EmailSendFailed).with_unknown_outcome(),
    ] {
        let memory = Memory::default();
        let services = memory.services();
        let admin = memory.add_admin_granted_user("boss");
        let user = memory.add_user("ana", Role::User);
        services
            .mfa
            .set_email(&user, "ana@example.com")
            .await
            .unwrap();
        let code = memory.last_code();
        let verified = services.mfa.verify_email(&user, &code).await.unwrap();
        memory.fail_next_mails(vec![failure]);
        let changed = tokio::time::timeout(
            Duration::from_secs(5),
            services.users.set_disabled(&admin, verified.id, true),
        )
        .await
        .expect("the action must not wait for the notice");
        assert!(changed.unwrap().is_disabled());
        services.users.notifier().settled().await;
    }
}
