use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Duration, TimeZone, Utc};

use facturas_backend::application::Services;
use facturas_backend::application::ports::{
    Clock, DeviceCode, DevicePoll, EmailMessage, MailSenderRepository, Mailer, MailerFactory,
    MicrosoftConnection, MicrosoftOAuth, OAuthSession, OAuthTokenLock, OAuthTokens, RefreshOutcome,
    SenderDeletion, SmtpOAuthRepository, StoredOAuth,
};
use facturas_backend::application::smtp::{MailSenderInput, TestEmailRequest};
use facturas_backend::application::smtp_microsoft::PollOutcome;
use facturas_backend::domain::error::{DomainResult, ErrorCode, Failure};
use facturas_backend::domain::smtp::{
    AccountSmtp, AccountSmtpInput, MailSender, OauthStatus, SmtpAuthMethod, SmtpTls,
    StoredAccountSmtp, StoredMailSender,
};
use facturas_backend::domain::user::{Role, User};
use facturas_backend::infrastructure::security::cipher::SecretCipher;

use crate::fakes::{FakeResolver, Memory, MicrosoftParts};

const EMAIL: &str = "ana@outlook.com";
const DEVICE_CODE: &str = "device-code-secret";
const INTERVAL: i64 = 5;

struct FakeClock(Mutex<DateTime<Utc>>);

impl FakeClock {
    fn advance(&self, seconds: i64) {
        let mut now = self.0.lock().unwrap();
        *now += Duration::seconds(seconds);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}

#[derive(Clone)]
struct Row {
    account_id: i64,
    name: String,
    is_default: bool,
    stored: StoredAccountSmtp,
    refresh: Option<Vec<u8>>,
    access: Option<Vec<u8>>,
    expires: Option<DateTime<Utc>>,
}

impl Row {
    fn sender(&self, id: i64) -> StoredMailSender {
        StoredMailSender {
            sender: MailSender {
                id,
                name: self.name.clone(),
                is_default: self.is_default,
                smtp: self.stored.smtp.clone(),
            },
            sealed_password: self.stored.sealed_password.clone(),
        }
    }
}

#[derive(Default)]
struct Inner {
    rows: Mutex<BTreeMap<i64, Row>>,
    sessions: Mutex<Vec<OAuthSession>>,
    /// Stand in for the database row lock, one per sender.
    row_locks: Mutex<BTreeMap<i64, Arc<tokio::sync::Mutex<()>>>>,
}

#[derive(Clone, Default)]
struct MemMail(Arc<Inner>);

#[async_trait]
impl MailSenderRepository for MemMail {
    async fn list(&self, account_id: i64) -> DomainResult<Vec<StoredMailSender>> {
        Ok(self
            .0
            .rows
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, row)| row.account_id == account_id)
            .map(|(id, row)| row.sender(*id))
            .collect())
    }

    async fn find(&self, account_id: i64, id: i64) -> DomainResult<Option<StoredMailSender>> {
        Ok(self
            .0
            .rows
            .lock()
            .unwrap()
            .get(&id)
            .filter(|row| row.account_id == account_id)
            .map(|row| row.sender(id)))
    }

    async fn find_default(&self, account_id: i64) -> DomainResult<Option<StoredMailSender>> {
        Ok(self
            .0
            .rows
            .lock()
            .unwrap()
            .iter()
            .find(|(_, row)| row.account_id == account_id && row.is_default)
            .map(|(id, row)| row.sender(*id)))
    }

    async fn create(
        &self,
        account_id: i64,
        name: &str,
        stored: &StoredAccountSmtp,
    ) -> DomainResult<StoredMailSender> {
        let mut rows = self.0.rows.lock().unwrap();
        let id = rows.keys().next_back().map_or(1, |last| last + 1);
        let is_default = !rows.values().any(|row| row.account_id == account_id);
        let row = Row {
            account_id,
            name: name.to_string(),
            is_default,
            stored: stored.clone(),
            refresh: None,
            access: None,
            expires: None,
        };
        let created = row.sender(id);
        rows.insert(id, row);
        Ok(created)
    }

    async fn update(
        &self,
        account_id: i64,
        id: i64,
        name: &str,
        stored: &StoredAccountSmtp,
    ) -> DomainResult<Option<StoredMailSender>> {
        let mut rows = self.0.rows.lock().unwrap();
        let Some(row) = rows.get_mut(&id).filter(|row| row.account_id == account_id) else {
            return Ok(None);
        };
        // Like the database update, the OAuth columns are not touched.
        let oauth = (
            row.stored.smtp.auth_method,
            row.stored.smtp.oauth_email.clone(),
            row.stored.smtp.oauth_status,
        );
        row.name = name.to_string();
        row.stored = stored.clone();
        row.stored.smtp.auth_method = oauth.0;
        row.stored.smtp.oauth_email = oauth.1;
        row.stored.smtp.oauth_status = oauth.2;
        Ok(Some(row.sender(id)))
    }

    async fn delete(&self, account_id: i64, id: i64) -> DomainResult<SenderDeletion> {
        let mut rows = self.0.rows.lock().unwrap();
        if rows
            .get(&id)
            .is_some_and(|row| row.account_id == account_id)
        {
            rows.remove(&id);
            Ok(SenderDeletion::Deleted)
        } else {
            Ok(SenderDeletion::NotFound)
        }
    }

    async fn set_default(
        &self,
        account_id: i64,
        id: i64,
    ) -> DomainResult<Option<StoredMailSender>> {
        let mut rows = self.0.rows.lock().unwrap();
        if !rows
            .get(&id)
            .is_some_and(|row| row.account_id == account_id)
        {
            return Ok(None);
        }
        for (key, row) in rows.iter_mut().filter(|(_, r)| r.account_id == account_id) {
            row.is_default = *key == id;
        }
        Ok(rows.get(&id).map(|row| row.sender(id)))
    }
}

struct MemLock {
    _guard: tokio::sync::OwnedMutexGuard<()>,
    inner: Arc<Inner>,
    sender_id: i64,
    tokens: StoredOAuth,
}

#[async_trait]
impl OAuthTokenLock for MemLock {
    fn tokens(&self) -> &StoredOAuth {
        &self.tokens
    }

    async fn store(
        self: Box<Self>,
        refresh_sealed: Vec<u8>,
        access_sealed: Vec<u8>,
        access_expires_at: DateTime<Utc>,
    ) -> DomainResult<()> {
        let mut guard = self.inner.rows.lock().unwrap();
        let row = guard.get_mut(&self.sender_id).unwrap();
        row.refresh = Some(refresh_sealed);
        row.access = Some(access_sealed);
        row.expires = Some(access_expires_at);
        row.stored.smtp.oauth_status = Some(OauthStatus::Connected);
        Ok(())
    }

    async fn require_reconnect(self: Box<Self>) -> DomainResult<()> {
        let mut guard = self.inner.rows.lock().unwrap();
        let row = guard.get_mut(&self.sender_id).unwrap();
        row.stored.smtp.oauth_status = Some(OauthStatus::ReconnectRequired);
        row.access = None;
        row.expires = None;
        Ok(())
    }
}

#[async_trait]
impl SmtpOAuthRepository for MemMail {
    async fn create_session(&self, session: &OAuthSession, now: DateTime<Utc>) -> DomainResult<()> {
        let mut sessions = self.0.sessions.lock().unwrap();
        sessions.retain(|old| old.sender_id != session.sender_id && old.expires_at > now);
        sessions.push(session.clone());
        Ok(())
    }

    async fn find_session(&self, id: &str) -> DomainResult<Option<OAuthSession>> {
        Ok(self
            .0
            .sessions
            .lock()
            .unwrap()
            .iter()
            .find(|session| session.id == id)
            .cloned())
    }

    async fn claim_poll(
        &self,
        id: &str,
        now: DateTime<Utc>,
        next_poll_at: DateTime<Utc>,
    ) -> DomainResult<bool> {
        let mut sessions = self.0.sessions.lock().unwrap();
        match sessions
            .iter_mut()
            .find(|session| session.id == id && session.next_poll_at <= now)
        {
            Some(session) => {
                session.next_poll_at = next_poll_at;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn reschedule_session(
        &self,
        id: &str,
        interval_seconds: i64,
        next_poll_at: DateTime<Utc>,
    ) -> DomainResult<()> {
        if let Some(session) = self
            .0
            .sessions
            .lock()
            .unwrap()
            .iter_mut()
            .find(|session| session.id == id)
        {
            session.interval_seconds = interval_seconds;
            session.next_poll_at = next_poll_at;
        }
        Ok(())
    }

    async fn delete_session(&self, id: &str) -> DomainResult<()> {
        self.0.sessions.lock().unwrap().retain(|s| s.id != id);
        Ok(())
    }

    async fn connect(
        &self,
        account_id: i64,
        sender_id: i64,
        session_id: &str,
        connection: &MicrosoftConnection,
    ) -> DomainResult<MailSender> {
        let mut guard = self.0.rows.lock().unwrap();
        let row = guard
            .get_mut(&sender_id)
            .filter(|row| row.account_id == account_id)
            .ok_or_else(|| Failure::new(ErrorCode::MailSenderNotFound))?;
        row.stored.smtp = AccountSmtp {
            host: "smtp-mail.outlook.com".into(),
            port: 587,
            tls: SmtpTls::StartTls,
            username: connection.email.clone(),
            from_email: connection.email.clone(),
            from_name: row.stored.smtp.from_name.clone(),
            enabled: true,
            password_set: false,
            auth_method: SmtpAuthMethod::Microsoft,
            oauth_email: Some(connection.email.clone()),
            oauth_status: Some(OauthStatus::Connected),
        };
        row.stored.sealed_password = None;
        row.refresh = Some(connection.refresh_sealed.clone());
        row.access = Some(connection.access_sealed.clone());
        row.expires = Some(connection.access_expires_at);
        let sender = row.sender(sender_id).sender;
        self.0
            .sessions
            .lock()
            .unwrap()
            .retain(|s| s.id != session_id);
        Ok(sender)
    }

    async fn disconnect(&self, _account_id: i64, sender_id: i64) -> DomainResult<()> {
        if let Some(row) = self.0.rows.lock().unwrap().get_mut(&sender_id) {
            row.stored.smtp.auth_method = SmtpAuthMethod::Password;
            row.stored.smtp.oauth_email = None;
            row.stored.smtp.oauth_status = None;
            row.stored.smtp.enabled = false;
            row.refresh = None;
            row.access = None;
            row.expires = None;
        }
        self.0
            .sessions
            .lock()
            .unwrap()
            .retain(|s| s.sender_id != sender_id);
        Ok(())
    }

    async fn lock_tokens(
        &self,
        _account_id: i64,
        sender_id: i64,
    ) -> DomainResult<Option<Box<dyn OAuthTokenLock>>> {
        let gate = self
            .0
            .row_locks
            .lock()
            .unwrap()
            .entry(sender_id)
            .or_default()
            .clone();
        let guard = gate.lock_owned().await;
        let row = self.0.rows.lock().unwrap().get(&sender_id).cloned();
        let Some(row) = row.filter(|row| {
            row.stored.smtp.auth_method == SmtpAuthMethod::Microsoft && row.refresh.is_some()
        }) else {
            return Ok(None);
        };
        Ok(Some(Box::new(MemLock {
            _guard: guard,
            inner: self.0.clone(),
            sender_id,
            tokens: StoredOAuth {
                refresh_sealed: row.refresh.unwrap(),
                access_sealed: row.access,
                access_expires_at: row.expires,
                email: row.stored.smtp.oauth_email.clone().unwrap_or_default(),
                status: row
                    .stored
                    .smtp
                    .oauth_status
                    .unwrap_or(OauthStatus::Connected),
            },
        })))
    }
}

struct FakeMs {
    available: bool,
    polls: Mutex<VecDeque<DevicePoll>>,
    poll_calls: AtomicUsize,
    refresh_calls: AtomicUsize,
    refresh_tokens_seen: Mutex<Vec<String>>,
    invalid_grant: Mutex<bool>,
    /// Polls that fail with a transient error before the queue is read.
    transient_polls: AtomicUsize,
}

impl FakeMs {
    fn new(available: bool) -> Arc<Self> {
        Arc::new(Self {
            available,
            polls: Mutex::new(VecDeque::new()),
            poll_calls: AtomicUsize::new(0),
            refresh_calls: AtomicUsize::new(0),
            refresh_tokens_seen: Mutex::new(Vec::new()),
            invalid_grant: Mutex::new(false),
            transient_polls: AtomicUsize::new(0),
        })
    }

    fn queue(&self, poll: DevicePoll) {
        self.polls.lock().unwrap().push_back(poll);
    }
}

fn granted() -> DevicePoll {
    DevicePoll::Granted(OAuthTokens {
        access: "access-0".into(),
        refresh: "refresh-0".into(),
        expires_in: 3600,
        email: Some("Ana@Outlook.com".into()),
    })
}

#[async_trait]
impl MicrosoftOAuth for FakeMs {
    fn available(&self) -> bool {
        self.available
    }

    async fn start_device_code(&self) -> DomainResult<DeviceCode> {
        Ok(DeviceCode {
            device_code: DEVICE_CODE.into(),
            user_code: "ABCD1234".into(),
            verification_uri: "https://microsoft.com/devicelogin".into(),
            expires_in: 900,
            interval: INTERVAL as u64,
        })
    }

    async fn poll(&self, device_code: &str) -> DomainResult<DevicePoll> {
        assert_eq!(device_code, DEVICE_CODE, "the sealed code is opened again");
        self.poll_calls.fetch_add(1, Ordering::SeqCst);
        if self
            .transient_polls
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            return Err(Failure::new(ErrorCode::SmtpMicrosoftFailed));
        }
        Ok(self
            .polls
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(DevicePoll::Pending))
    }

    async fn refresh(&self, refresh_token: &str) -> DomainResult<RefreshOutcome> {
        // Slow enough for concurrent callers to pile up behind the lock.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let n = self.refresh_calls.fetch_add(1, Ordering::SeqCst) + 1;
        self.refresh_tokens_seen
            .lock()
            .unwrap()
            .push(refresh_token.to_string());
        if *self.invalid_grant.lock().unwrap() {
            return Ok(RefreshOutcome::InvalidGrant);
        }
        Ok(RefreshOutcome::Granted(OAuthTokens {
            access: format!("access-{n}"),
            refresh: format!("refresh-{n}"),
            expires_in: 3600,
            email: None,
        }))
    }
}

/// Records what every mailer was built with and what it sent.
#[derive(Default)]
struct Recording {
    built: Mutex<Vec<(SmtpAuthMethod, Option<String>)>>,
    sent: Arc<AtomicUsize>,
}

struct CountingMailer(Arc<AtomicUsize>);

#[async_trait]
impl Mailer for CountingMailer {
    fn available(&self) -> bool {
        true
    }

    async fn send(&self, _message: EmailMessage) -> DomainResult<()> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

impl MailerFactory for Recording {
    fn build(&self, smtp: &AccountSmtp, password: Option<&str>) -> DomainResult<Arc<dyn Mailer>> {
        self.built
            .lock()
            .unwrap()
            .push((smtp.auth_method, password.map(str::to_string)));
        Ok(Arc::new(CountingMailer(self.sent.clone())))
    }
}

struct Setup {
    services: Arc<Services>,
    owner: User,
    other: User,
    stranger: User,
    ms: Arc<FakeMs>,
    mail: MemMail,
    clock: Arc<FakeClock>,
    factory: Arc<Recording>,
    secrets: Arc<SecretCipher>,
    /// The owner's default sender, an unconnected Microsoft one.
    sender: i64,
}

fn setup(available: bool) -> Setup {
    let memory = Memory::default();
    let mail = MemMail::default();
    let ms = FakeMs::new(available);
    let clock = Arc::new(FakeClock(Mutex::new(
        Utc.with_ymd_and_hms(2026, 11, 26, 12, 0, 0).unwrap(),
    )));
    let factory = Arc::new(Recording::default());
    let secrets = Arc::new(SecretCipher::new(Some([7; 32])));
    let services = Arc::new(memory.services_with_microsoft(
        Arc::new(mail.clone()),
        secrets.clone(),
        factory.clone(),
        Arc::new(FakeResolver::default()),
        false,
        MicrosoftParts {
            repository: Arc::new(mail.clone()),
            oauth: ms.clone(),
            clock: clock.clone(),
        },
    ));
    let owner = memory.add_user("owner", Role::User);
    let other = memory.add_user("other", Role::User);
    let stranger = memory.add_user("stranger", Role::User);
    mail.0.rows.lock().unwrap().insert(
        1,
        Row {
            account_id: owner.id,
            name: "Outlook".into(),
            is_default: true,
            stored: StoredAccountSmtp {
                smtp: AccountSmtp::microsoft_placeholder("Ana"),
                sealed_password: None,
            },
            refresh: None,
            access: None,
            expires: None,
        },
    );
    Setup {
        sender: 1,
        services,
        owner,
        other,
        stranger,
        ms,
        mail,
        clock,
        factory,
        secrets,
    }
}

fn sender_input(smtp: AccountSmtpInput) -> MailSenderInput {
    MailSenderInput {
        name: "Outlook".into(),
        smtp,
        microsoft: false,
    }
}

fn message() -> EmailMessage {
    EmailMessage {
        to: "client@example.com".into(),
        subject: "s".into(),
        body: "b".into(),
        attachments: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
    }
}

impl Setup {
    async fn connect(&self) -> String {
        self.services
            .microsoft_smtp
            .connect(&self.owner, self.owner.id, self.sender)
            .await
            .unwrap()
            .session_id
    }

    async fn poll(&self, session: &str) -> PollOutcome {
        self.services
            .microsoft_smtp
            .poll(&self.owner, self.owner.id, self.sender, session)
            .await
            .unwrap()
    }

    /// Connects a mailbox and returns its row after the grant.
    async fn connected(&self) {
        let session = self.connect().await;
        self.ms.queue(granted());
        self.clock.advance(INTERVAL);
        assert!(matches!(
            self.poll(&session).await,
            PollOutcome::Connected(_)
        ));
        self.ms.polls.lock().unwrap().clear();
    }

    fn row(&self) -> Row {
        self.mail
            .0
            .rows
            .lock()
            .unwrap()
            .get(&self.sender)
            .cloned()
            .unwrap()
    }

    fn polled(&self) -> usize {
        self.ms.poll_calls.load(Ordering::SeqCst)
    }
}

#[tokio::test]
async fn connect_stores_a_sealed_session_and_returns_the_code() {
    let s = setup(true);
    let session = s
        .services
        .microsoft_smtp
        .connect(&s.owner, s.owner.id, s.sender)
        .await
        .unwrap();
    assert_eq!(session.user_code, "ABCD1234");
    assert_eq!(
        session.verification_uri,
        "https://microsoft.com/devicelogin"
    );
    assert_eq!(session.interval, INTERVAL);
    assert_eq!(session.expires_at, s.clock.now() + Duration::seconds(900));
    assert_eq!(session.session_id.len(), 32, "128 random bits as hex");
    let stored = s.mail.0.sessions.lock().unwrap().clone();
    assert_eq!(stored.len(), 1);
    assert_eq!(
        (stored[0].account_id, stored[0].user_id),
        (s.owner.id, s.owner.id)
    );
    assert!(
        !String::from_utf8_lossy(&stored[0].device_code_sealed).contains(DEVICE_CODE),
        "the device code is sealed"
    );
    assert_eq!(
        s.secrets.open(&stored[0].device_code_sealed).unwrap(),
        DEVICE_CODE.as_bytes()
    );
}

#[tokio::test]
async fn connect_without_a_client_id_is_unavailable_and_only_the_owner_may_connect() {
    let s = setup(false);
    assert!(!s.services.smtp.microsoft_available());
    let failure = s
        .services
        .microsoft_smtp
        .connect(&s.owner, s.owner.id, s.sender)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::SmtpMicrosoftUnavailable);

    let s = setup(true);
    assert!(s.services.smtp.microsoft_available());
    assert!(
        s.services
            .microsoft_smtp
            .connect(&s.stranger, s.owner.id, s.sender)
            .await
            .is_err()
    );
    assert!(s.mail.0.sessions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn connect_is_rate_limited_per_account() {
    let s = setup(true);
    for _ in 0..5 {
        s.connect().await;
    }
    let failure = s
        .services
        .microsoft_smtp
        .connect(&s.owner, s.owner.id, s.sender)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::AuthRateLimited);
}

#[tokio::test]
async fn poll_is_pending_and_never_calls_microsoft_before_the_interval() {
    let s = setup(true);
    let session = s.connect().await;
    // Too early: answered without calling Microsoft.
    assert_eq!(s.poll(&session).await, PollOutcome::Pending);
    s.clock.advance(INTERVAL - 1);
    assert_eq!(s.poll(&session).await, PollOutcome::Pending);
    assert_eq!(s.polled(), 0);
    s.clock.advance(1);
    assert_eq!(s.poll(&session).await, PollOutcome::Pending);
    assert_eq!(s.polled(), 1);
    // The claim moved the next poll a full interval ahead.
    assert_eq!(s.poll(&session).await, PollOutcome::Pending);
    assert_eq!(s.polled(), 1);
}

#[tokio::test]
async fn slow_down_pushes_the_next_poll_back() {
    let s = setup(true);
    let session = s.connect().await;
    s.ms.queue(DevicePoll::SlowDown);
    s.clock.advance(INTERVAL);
    assert_eq!(s.poll(&session).await, PollOutcome::Pending);
    assert_eq!(s.polled(), 1);
    s.clock.advance(INTERVAL);
    assert_eq!(s.poll(&session).await, PollOutcome::Pending);
    assert_eq!(s.polled(), 1, "the interval grew, so it is still too early");
    s.clock.advance(5);
    s.poll(&session).await;
    assert_eq!(s.polled(), 2);
}

#[tokio::test]
async fn declined_and_expired_end_the_session() {
    let s = setup(true);
    let session = s.connect().await;
    s.ms.queue(DevicePoll::Declined);
    s.clock.advance(INTERVAL);
    assert_eq!(s.poll(&session).await, PollOutcome::Declined);
    assert!(s.mail.0.sessions.lock().unwrap().is_empty());
    assert!(
        s.services
            .microsoft_smtp
            .poll(&s.owner, s.owner.id, s.sender, &session)
            .await
            .is_err(),
        "the session is gone"
    );

    let session = s.connect().await;
    s.clock.advance(901);
    assert_eq!(s.poll(&session).await, PollOutcome::Expired);
    assert!(s.mail.0.sessions.lock().unwrap().is_empty());
    assert_eq!(s.polled(), 1, "an expired session is not polled");

    let session = s.connect().await;
    s.ms.queue(DevicePoll::Expired);
    s.clock.advance(INTERVAL);
    assert_eq!(s.poll(&session).await, PollOutcome::Expired);
}

#[tokio::test]
async fn a_grant_upserts_the_fixed_outlook_settings_with_sealed_tokens() {
    let s = setup(true);
    // An existing password config keeps its sender name.
    s.mail
        .0
        .rows
        .lock()
        .unwrap()
        .get_mut(&s.sender)
        .unwrap()
        .stored = StoredAccountSmtp {
        smtp: AccountSmtp {
            host: "smtp.example.com".into(),
            port: 465,
            tls: SmtpTls::Implicit,
            username: "ana".into(),
            from_email: "ana@example.com".into(),
            from_name: "Ana Perez".into(),
            password_set: true,
            ..AccountSmtp::default()
        },
        sealed_password: Some(b"sealed".to_vec()),
    };
    let session = s.connect().await;
    s.ms.queue(granted());
    s.clock.advance(INTERVAL);
    let PollOutcome::Connected(sender) = s.poll(&session).await else {
        panic!("connected");
    };
    assert_eq!((sender.id, sender.name.as_str()), (s.sender, "Outlook"));
    let smtp = sender.smtp;
    assert_eq!(smtp.host, "smtp-mail.outlook.com");
    assert_eq!(smtp.port, 587);
    assert_eq!(smtp.tls, SmtpTls::StartTls);
    assert_eq!(smtp.username, EMAIL);
    assert_eq!(smtp.from_email, EMAIL);
    assert_eq!(smtp.from_name, "Ana Perez");
    assert!(smtp.enabled);
    assert!(!smtp.password_set);
    assert_eq!(smtp.auth_method, SmtpAuthMethod::Microsoft);
    assert_eq!(smtp.oauth_email.as_deref(), Some(EMAIL));
    assert_eq!(smtp.oauth_status, Some(OauthStatus::Connected));
    let row = s.row();
    assert!(row.stored.sealed_password.is_none(), "password cleared");
    for (sealed, plain) in [(&row.refresh, "refresh-0"), (&row.access, "access-0")] {
        let sealed = sealed.as_ref().unwrap();
        assert!(!String::from_utf8_lossy(sealed).contains(plain));
        assert_eq!(s.secrets.open(sealed).unwrap(), plain.as_bytes());
    }
    assert!(
        s.mail.0.sessions.lock().unwrap().is_empty(),
        "session deleted"
    );
}

#[tokio::test]
async fn a_session_of_another_account_or_user_is_not_found() {
    let s = setup(true);
    let session = s.connect().await;
    s.clock.advance(INTERVAL);
    // Another owner's own account, with this session id.
    let failure = s
        .services
        .microsoft_smtp
        .poll(&s.other, s.other.id, s.sender, &session)
        .await
        .unwrap_err();
    // The owner's sender is not the other account's: not found, session or not.
    assert_eq!(failure.code, ErrorCode::MailSenderNotFound);
    // The same user polling a different account path.
    let failure = s
        .services
        .microsoft_smtp
        .poll(&s.other, s.owner.id, s.sender, &session)
        .await
        .unwrap_err();
    assert_ne!(failure.code, ErrorCode::SmtpMicrosoftSessionNotFound);
    assert_eq!(s.polled(), 0);
    let failure = s
        .services
        .microsoft_smtp
        .poll(&s.owner, s.owner.id, s.sender, "nope")
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::SmtpMicrosoftSessionNotFound);
}

#[tokio::test]
async fn disconnect_clears_the_tokens_and_disables_the_account() {
    let s = setup(true);
    s.connected().await;
    s.services
        .microsoft_smtp
        .disconnect(&s.owner, s.owner.id, s.sender)
        .await
        .unwrap();
    let row = s.row();
    assert_eq!(row.stored.smtp.auth_method, SmtpAuthMethod::Password);
    assert!(!row.stored.smtp.enabled);
    assert!(row.stored.smtp.oauth_email.is_none());
    assert!(row.stored.smtp.oauth_status.is_none());
    assert!(row.refresh.is_none() && row.access.is_none());
    assert!(
        s.services
            .microsoft_smtp
            .disconnect(&s.stranger, s.owner.id, s.sender)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn saving_a_microsoft_config_fixes_the_server_and_edits_name_and_enabled() {
    let s = setup(true);
    s.connected().await;
    let input = |host: &str, username: &str| AccountSmtpInput {
        host: host.into(),
        port: 587,
        tls: "starttls".into(),
        username: username.into(),
        password: Some("ignored".into()),
        from_email: EMAIL.into(),
        from_name: "Nuevo Nombre".into(),
        enabled: false,
    };
    for bad in [
        input("smtp.example.com", EMAIL),
        input("smtp-mail.outlook.com", "other@outlook.com"),
    ] {
        let failure = s
            .services
            .smtp
            .update(&s.owner, s.owner.id, s.sender, &sender_input(bad))
            .await
            .unwrap_err();
        assert_eq!(failure.code, ErrorCode::SmtpMicrosoftFixed);
    }
    let saved = s
        .services
        .smtp
        .update(
            &s.owner,
            s.owner.id,
            s.sender,
            &sender_input(input("smtp-mail.outlook.com", EMAIL)),
        )
        .await
        .unwrap()
        .smtp;
    assert_eq!(saved.from_name, "Nuevo Nombre");
    assert!(!saved.enabled);
    assert!(!saved.password_set, "the password is ignored");
    assert_eq!(saved.auth_method, SmtpAuthMethod::Microsoft);
    assert!(s.row().stored.sealed_password.is_none());
    assert!(s.row().refresh.is_some(), "tokens untouched");
}

#[tokio::test]
async fn a_valid_token_is_used_as_is_and_the_mailer_gets_it_as_the_credential() {
    let s = setup(true);
    s.connected().await;
    s.services
        .smtp
        .deliver(s.owner.id, None, message())
        .await
        .unwrap();
    assert_eq!(s.ms.refresh_calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        s.factory.built.lock().unwrap().clone(),
        vec![(SmtpAuthMethod::Microsoft, Some("access-0".to_string()))]
    );
    assert_eq!(s.factory.sent.load(Ordering::SeqCst), 1);
    // Four minutes left is inside the five-minute margin: refreshed.
    s.clock.advance(3600 - 4 * 60);
    s.services
        .smtp
        .deliver(s.owner.id, None, message())
        .await
        .unwrap();
    assert_eq!(s.ms.refresh_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn concurrent_sends_refresh_once_and_store_the_rotated_refresh_token() {
    let s = setup(true);
    s.connected().await;
    s.clock.advance(3600 - 60);
    let mut sends = Vec::new();
    for _ in 0..8 {
        let services = s.services.clone();
        let account = s.owner.id;
        sends.push(tokio::spawn(async move {
            services.smtp.deliver(account, None, message()).await
        }));
    }
    for send in sends {
        send.await.unwrap().unwrap();
    }
    assert_eq!(
        s.ms.refresh_calls.load(Ordering::SeqCst),
        1,
        "single flight"
    );
    assert_eq!(s.factory.sent.load(Ordering::SeqCst), 8);
    assert!(
        s.factory
            .built
            .lock()
            .unwrap()
            .iter()
            .all(|(_, token)| token.as_deref() == Some("access-1"))
    );
    let row = s.row();
    assert_eq!(
        s.secrets.open(row.refresh.as_ref().unwrap()).unwrap(),
        b"refresh-1",
        "the rotated refresh token is stored"
    );
    assert_eq!(row.expires, Some(s.clock.now() + Duration::seconds(3600)));
    // The next refresh presents the rotated token.
    s.clock.advance(3600);
    s.services
        .smtp
        .deliver(s.owner.id, None, message())
        .await
        .unwrap();
    assert_eq!(
        s.ms.refresh_tokens_seen.lock().unwrap().clone(),
        vec!["refresh-0".to_string(), "refresh-1".to_string()]
    );
}

#[tokio::test]
async fn an_invalid_grant_requires_reconnecting_without_calling_microsoft_again() {
    let s = setup(true);
    s.connected().await;
    s.clock.advance(3600);
    *s.ms.invalid_grant.lock().unwrap() = true;
    let failure = s
        .services
        .smtp
        .deliver(s.owner.id, None, message())
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::SmtpMicrosoftReconnectRequired);
    assert_eq!(
        s.row().stored.smtp.oauth_status,
        Some(OauthStatus::ReconnectRequired)
    );
    assert_eq!(s.factory.sent.load(Ordering::SeqCst), 0);
    let failure = s
        .services
        .smtp
        .deliver(s.owner.id, None, message())
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::SmtpMicrosoftReconnectRequired);
    assert_eq!(
        s.ms.refresh_calls.load(Ordering::SeqCst),
        1,
        "no retry storm"
    );
    let test = s
        .services
        .smtp
        .send_test(
            &s.owner,
            s.owner.id,
            s.sender,
            &TestEmailRequest {
                to: Some("client@example.com"),
                ..Default::default()
            },
        )
        .await;
    assert!(test.is_err());
    // Connecting again restores sending.
    s.connected().await;
    assert_eq!(
        s.row().stored.smtp.oauth_status,
        Some(OauthStatus::Connected)
    );
}

#[tokio::test]
async fn password_configs_do_not_touch_microsoft() {
    let s = setup(true);
    let password_sender = s
        .services
        .smtp
        .create(
            &s.owner,
            s.owner.id,
            &sender_input(AccountSmtpInput {
                host: "smtp.example.com".into(),
                port: 587,
                tls: "starttls".into(),
                username: "ana".into(),
                password: Some("pw".into()),
                from_email: "ana@example.com".into(),
                from_name: String::new(),
                enabled: true,
            }),
        )
        .await
        .unwrap();
    s.services
        .smtp
        .deliver(s.owner.id, Some(password_sender.id), message())
        .await
        .unwrap();
    assert_eq!(
        s.factory.built.lock().unwrap().clone(),
        vec![(SmtpAuthMethod::Password, Some("pw".to_string()))]
    );
    assert_eq!(s.ms.refresh_calls.load(Ordering::SeqCst), 0);
    let _: Failure = s
        .services
        .microsoft_smtp
        .access_token(s.owner.id, password_sender.id)
        .await
        .unwrap_err();
}

#[tokio::test]
async fn a_transient_poll_error_keeps_the_session_pending_and_a_later_poll_connects() {
    let s = setup(true);
    let session = s.connect().await;
    s.ms.transient_polls.store(1, Ordering::SeqCst);
    s.ms.queue(granted());
    s.clock.advance(INTERVAL);
    assert_eq!(s.poll(&session).await, PollOutcome::Pending);
    assert_eq!(s.polled(), 1);
    // The session survives and the next attempt waits one interval.
    assert_eq!(s.poll(&session).await, PollOutcome::Pending);
    assert_eq!(s.polled(), 1);
    s.clock.advance(INTERVAL);
    assert!(matches!(s.poll(&session).await, PollOutcome::Connected(_)));
}

#[tokio::test]
async fn a_microsoft_token_never_reaches_a_mailer_for_another_host_port_or_tls() {
    for (host, port, tls) in [
        ("evil.example", 587, SmtpTls::StartTls),
        ("smtp-mail.outlook.com", 25, SmtpTls::StartTls),
        ("smtp-mail.outlook.com", 587, SmtpTls::None),
    ] {
        let s = setup(true);
        s.connected().await;
        {
            let mut guard = s.mail.0.rows.lock().unwrap();
            let smtp = &mut guard.get_mut(&s.sender).unwrap().stored.smtp;
            smtp.host = host.into();
            smtp.port = port;
            smtp.tls = tls;
        }
        let error = s
            .services
            .smtp
            .deliver(s.owner.id, None, message())
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::SmtpMicrosoftReconnectRequired);
        let error = s
            .services
            .smtp
            .send_test(
                &s.owner,
                s.owner.id,
                s.sender,
                &TestEmailRequest {
                    to: Some("client@example.com"),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::SmtpMicrosoftReconnectRequired);
        assert!(s.factory.built.lock().unwrap().is_empty());
        assert_eq!(s.ms.refresh_calls.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn token_refreshes_are_single_flight_per_sender_not_per_account() {
    let s = setup(true);
    s.connected().await;
    // A second Outlook mailbox of the same account.
    let second = s
        .services
        .smtp
        .create(
            &s.owner,
            s.owner.id,
            &MailSenderInput {
                name: "Otro Outlook".into(),
                smtp: AccountSmtpInput {
                    host: String::new(),
                    port: 0,
                    tls: String::new(),
                    username: String::new(),
                    password: None,
                    from_email: String::new(),
                    from_name: "Otro".into(),
                    enabled: false,
                },
                microsoft: true,
            },
        )
        .await
        .unwrap();
    assert_eq!(second.smtp.auth_method, SmtpAuthMethod::Microsoft);
    assert!(!second.is_default, "only the first sender is the default");
    let session = s
        .services
        .microsoft_smtp
        .connect(&s.owner, s.owner.id, second.id)
        .await
        .unwrap()
        .session_id;
    s.ms.queue(granted());
    s.clock.advance(INTERVAL);
    let outcome = s
        .services
        .microsoft_smtp
        .poll(&s.owner, s.owner.id, second.id, &session)
        .await
        .unwrap();
    assert!(matches!(outcome, PollOutcome::Connected(_)));
    // A session of one sender cannot be polled through another.
    assert!(
        s.services
            .microsoft_smtp
            .poll(&s.owner, s.owner.id, s.sender, &session)
            .await
            .is_err()
    );

    s.clock.advance(3600 - 60);
    let mut sends = Vec::new();
    for id in [s.sender, second.id] {
        for _ in 0..4 {
            let services = s.services.clone();
            let account = s.owner.id;
            sends.push(tokio::spawn(async move {
                services.smtp.deliver(account, Some(id), message()).await
            }));
        }
    }
    for send in sends {
        send.await.unwrap().unwrap();
    }
    assert_eq!(
        s.ms.refresh_calls.load(Ordering::SeqCst),
        2,
        "one refresh per sender, not one per send nor one per account"
    );
    // Each sender stored its own rotated token.
    let rows = s.mail.0.rows.lock().unwrap();
    assert!(rows[&s.sender].refresh != rows[&second.id].refresh);
}
