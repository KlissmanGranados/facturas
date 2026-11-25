use std::cell::{Cell, RefCell};
use std::rc::Rc;

use chrono::{DateTime, Utc};

use super::AppError;
use super::expiry::{ExpiryState, expiry_state};
use super::ports::{
    AccountPort, AppResult, AuthPort, ConnectionPort, EmailCodeSent, LoginOutcome, LoginResult,
    MfaChallenge, SessionStore, SettingsPort, StoredSession,
};
use crate::domain::{AccountAccess, AppSettings, Locale, Permission, User};

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub user: User,
    pub expires_at: String,
    pub accounts: Vec<AccountAccess>,
    active: usize,
}

impl Session {
    pub fn new(user: User, expires_at: String, accounts: Vec<AccountAccess>) -> Self {
        let mut session = Self {
            user,
            expires_at,
            accounts: Vec::new(),
            active: 0,
        };
        session.set_accounts(accounts);
        session
    }

    pub fn set_accounts(&mut self, accounts: Vec<AccountAccess>) {
        let previous = self.accounts.get(self.active).map(AccountAccess::id);
        let own_id = self.user.id;
        let mut accounts = accounts;
        if !accounts
            .iter()
            .any(|a| a.id() == own_id && a.permission == Permission::Owner)
        {
            accounts.retain(|a| a.id() != own_id);
            accounts.insert(
                0,
                AccountAccess {
                    owner: self.user.summary(),
                    permission: Permission::Owner,
                },
            );
        }
        self.accounts = accounts;
        self.active = previous
            .and_then(|id| self.accounts.iter().position(|a| a.id() == id))
            .unwrap_or_else(|| self.own_index());
    }

    fn own_index(&self) -> usize {
        self.accounts
            .iter()
            .position(|a| a.id() == self.user.id)
            .unwrap_or(0)
    }

    pub fn active(&self) -> &AccountAccess {
        &self.accounts[self.active]
    }

    pub fn own(&self) -> &AccountAccess {
        &self.accounts[self.own_index()]
    }

    pub fn is_own_active(&self) -> bool {
        self.active().id() == self.user.id
    }

    pub fn can_write(&self) -> bool {
        self.active().is_writable()
    }

    pub fn is_admin(&self) -> bool {
        self.user.is_admin()
    }

    pub fn select(&mut self, account_id: i64) -> bool {
        match self.accounts.iter().position(|a| a.id() == account_id) {
            Some(index) => {
                self.active = index;
                true
            }
            None => false,
        }
    }

    pub fn shared_with_me(&self) -> impl Iterator<Item = &AccountAccess> {
        self.accounts
            .iter()
            .filter(|a| a.permission == Permission::Read)
    }
}

pub fn effective_locale(login_choice: Locale, own_settings: Option<&AppSettings>) -> Locale {
    own_settings.map(|s| s.locale).unwrap_or(login_choice)
}

/// What starting the app found: a restored session, or the login screen
/// (with the remembered server address and why the session was not resumed).
#[derive(Debug, Default)]
pub struct Resumed {
    pub restored: Option<(Session, AppSettings)>,
    pub server_url: Option<String>,
    pub error: Option<AppError>,
}

/// What a password login led to.
#[derive(Debug)]
pub enum SignIn {
    Done(Session, Box<AppSettings>),
    /// The account asks for a second factor before it issues a session.
    Mfa(MfaChallenge),
}

/// A login completed with the email recovery code.
#[derive(Debug)]
pub struct Recovered {
    pub session: Session,
    pub settings: AppSettings,
    /// The server turned the second factor off: the user should set it up again.
    pub mfa_reset: bool,
}

pub struct AuthService {
    connection: Rc<dyn ConnectionPort>,
    auth: Rc<dyn AuthPort>,
    accounts: Rc<dyn AccountPort>,
    settings: Rc<dyn SettingsPort>,
    store: Rc<dyn SessionStore>,
    /// The credentials of the current session, as they are kept.
    current: RefCell<Option<StoredSession>>,
    persistence_failed: Cell<bool>,
}

impl AuthService {
    pub fn new(
        connection: Rc<dyn ConnectionPort>,
        auth: Rc<dyn AuthPort>,
        accounts: Rc<dyn AccountPort>,
        settings: Rc<dyn SettingsPort>,
        store: Rc<dyn SessionStore>,
    ) -> Self {
        Self {
            connection,
            auth,
            accounts,
            settings,
            store,
            current: RefCell::new(None),
            persistence_failed: Cell::new(false),
        }
    }

    pub fn login(
        &self,
        server_url: &str,
        username: &str,
        password: &str,
        locale: Locale,
    ) -> AppResult<SignIn> {
        let server_url = server_url.trim();
        self.connection.set_server(server_url);
        self.connection.set_locale(locale);
        self.connection.set_token(None);
        match self.auth.login(username.trim(), password)? {
            LoginOutcome::Authenticated(login) => self
                .establish(server_url, login, locale)
                .map(|(session, settings)| SignIn::Done(session, Box::new(settings))),
            LoginOutcome::MfaRequired(challenge) => Ok(SignIn::Mfa(challenge)),
        }
    }

    /// Second step with the authenticator code.
    pub fn login_mfa(
        &self,
        server_url: &str,
        mfa_token: &str,
        code: &str,
        locale: Locale,
    ) -> AppResult<(Session, AppSettings)> {
        let server_url = server_url.trim();
        self.connection.set_server(server_url);
        self.connection.set_locale(locale);
        self.connection.set_token(None);
        let login = self.auth.login_mfa(mfa_token, code.trim())?;
        self.establish(server_url, login, locale)
    }

    pub fn send_recovery_email(&self, mfa_token: &str) -> AppResult<EmailCodeSent> {
        self.auth.send_mfa_email(mfa_token)
    }

    /// Second step with the code sent by email.
    pub fn recover(
        &self,
        server_url: &str,
        mfa_token: &str,
        code: &str,
        locale: Locale,
    ) -> AppResult<Recovered> {
        let server_url = server_url.trim();
        self.connection.set_server(server_url);
        self.connection.set_locale(locale);
        self.connection.set_token(None);
        let recovered = self.auth.recover_mfa(mfa_token, code.trim())?;
        let (session, settings) = self.establish(server_url, recovered.login, locale)?;
        Ok(Recovered {
            session,
            settings,
            mfa_reset: recovered.mfa_reset,
        })
    }

    /// Loads the account of a fresh login and keeps its credentials.
    fn establish(
        &self,
        server_url: &str,
        login: LoginResult,
        locale: Locale,
    ) -> AppResult<(Session, AppSettings)> {
        let credentials = StoredSession {
            server_url: server_url.to_string(),
            token: login.token.clone(),
            expires_at: login.expires_at.clone(),
            refresh_token: login.refresh_token.clone(),
        };
        self.connection.set_token(Some(login.token));
        let loaded = self.accounts.accounts().and_then(|accounts| {
            let session = Session::new(login.user, login.expires_at, accounts);
            let settings = self.settings.get_settings(session.user.id)?;
            Ok((session, settings))
        });
        match loaded {
            Ok((session, settings)) => {
                self.connection
                    .set_locale(effective_locale(locale, Some(&settings)));
                self.remember(credentials);
                Ok((session, settings))
            }
            Err(error) => {
                self.connection.set_token(None);
                Err(error)
            }
        }
    }

    /// Restores the stored session when its token is still valid at `now`.
    pub fn resume(&self, locale: Locale, now: DateTime<Utc>) -> Resumed {
        let stored = match self.store.load() {
            Ok(Some(stored)) => stored,
            Ok(None) => return Resumed::default(),
            Err(_) => {
                self.persistence_failed.set(true);
                return Resumed::default();
            }
        };
        let server_url = Some(stored.server_url.clone());
        let expired = !stored.has_tokens()
            || matches!(expiry_state(&stored.expires_at, now), ExpiryState::Expired);
        if expired {
            self.keep_only_server(&stored.server_url);
            return Resumed {
                server_url,
                ..Resumed::default()
            };
        }
        self.connection.set_server(&stored.server_url);
        self.connection.set_locale(locale);
        self.connection.set_token(Some(stored.token.clone()));
        let loaded = self.auth.current_user().and_then(|user| {
            let accounts = self.accounts.accounts()?;
            let session = Session::new(user, stored.expires_at.clone(), accounts);
            let settings = self.settings.get_settings(session.user.id)?;
            Ok((session, settings))
        });
        match loaded {
            Ok((session, settings)) => {
                self.connection
                    .set_locale(effective_locale(locale, Some(&settings)));
                *self.current.borrow_mut() = Some(stored);
                Resumed {
                    restored: Some((session, settings)),
                    server_url,
                    error: None,
                }
            }
            Err(error) => {
                self.connection.set_token(None);
                let rejected = error.is_unauthorized();
                if rejected {
                    self.keep_only_server(&stored.server_url);
                }
                Resumed {
                    restored: None,
                    server_url,
                    error: (!rejected).then_some(error),
                }
            }
        }
    }

    /// Trades the refresh token for a new pair; on success the connection,
    /// the session and the store all carry the new credentials.
    pub fn refresh(&self, session: &mut Session) -> AppResult<()> {
        let Some(current) = self.current.borrow().clone() else {
            return Err(AppError::NoSession);
        };
        let LoginResult {
            token,
            expires_at,
            refresh_token,
            ..
        } = self.auth.refresh(&current.refresh_token)?;
        self.connection.set_token(Some(token.clone()));
        session.expires_at = expires_at.clone();
        self.remember(StoredSession {
            token,
            expires_at,
            refresh_token,
            ..current
        });
        Ok(())
    }

    pub fn refresh_accounts(&self, session: &mut Session) -> AppResult<()> {
        let accounts = self.accounts.accounts()?;
        session.set_accounts(accounts);
        Ok(())
    }

    pub fn set_locale(&self, locale: Locale) {
        self.connection.set_locale(locale);
    }

    /// Ends the session: revokes it on the server (a network failure does not
    /// matter) and forgets the tokens everywhere.
    pub fn logout(&self) {
        let _ = self.auth.logout();
        self.forget();
    }

    /// Forgets the credentials, in memory and in the store.
    fn forget(&self) {
        self.connection.set_token(None);
        *self.current.borrow_mut() = None;
        if self.store.clear().is_err() {
            self.persistence_failed.set(true);
        }
    }

    pub fn expire_on_unauthorized(&self, error: &AppError) -> bool {
        if error.is_unauthorized() {
            self.forget();
            true
        } else {
            false
        }
    }

    /// True once after the store failed, so the app can say so one time.
    pub fn take_persistence_notice(&self) -> bool {
        self.persistence_failed.replace(false)
    }

    fn remember(&self, credentials: StoredSession) {
        if self.store.save(&credentials).is_err() {
            self.persistence_failed.set(true);
        }
        *self.current.borrow_mut() = Some(credentials);
    }

    fn keep_only_server(&self, server_url: &str) {
        let only_server = StoredSession {
            server_url: server_url.to_string(),
            ..StoredSession::default()
        };
        if self.store.save(&only_server).is_err() {
            self.persistence_failed.set(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::fakes::{Call, FakeApi, MemoryStore, account, user};
    use crate::application::ports::{LoginOutcome, MfaChallenge, StoredSession};
    use chrono::TimeZone;

    fn service(api: &Rc<FakeApi>) -> AuthService {
        service_with(api, &Rc::new(MemoryStore::default()))
    }

    fn service_with(api: &Rc<FakeApi>, store: &Rc<MemoryStore>) -> AuthService {
        AuthService::new(
            api.clone(),
            api.clone(),
            api.clone(),
            api.clone(),
            store.clone(),
        )
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap()
    }

    const VALID_UNTIL: &str = "2026-01-01T13:00:00Z";
    const EXPIRED_AT: &str = "2026-01-01T11:59:00Z";

    fn stored(expires_at: &str) -> StoredSession {
        StoredSession {
            server_url: "http://saved:8080".into(),
            token: "stored-token".into(),
            expires_at: expires_at.into(),
            refresh_token: "stored-refresh".into(),
        }
    }

    fn done(step: SignIn) -> (Session, AppSettings) {
        match step {
            SignIn::Done(session, settings) => (session, *settings),
            SignIn::Mfa(_) => panic!("expected a session"),
        }
    }

    fn challenge() -> MfaChallenge {
        MfaChallenge {
            mfa_token: "m".into(),
            expires_at: VALID_UNTIL.into(),
        }
    }

    fn stored_login(token_expires: &str) -> StoredSession {
        StoredSession {
            server_url: "http://x".into(),
            token: FakeApi::TOKEN.into(),
            expires_at: token_expires.into(),
            refresh_token: FakeApi::REFRESH.into(),
        }
    }

    fn signed_in(api: &Rc<FakeApi>, store: &Rc<MemoryStore>) -> (AuthService, Session) {
        *api.expires_at.borrow_mut() = VALID_UNTIL.into();
        let auth = service_with(api, store);
        let (session, _) = done(
            auth.login(" http://server:8080 ", "ana", "secret123", Locale::Es)
                .unwrap(),
        );
        (auth, session)
    }

    #[test]
    fn login_persists_server_tokens_and_expiry() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        let (_, session) = signed_in(&api, &store);
        assert_eq!(session.expires_at, VALID_UNTIL);
        assert_eq!(
            *store.stored.borrow(),
            Some(StoredSession {
                server_url: "http://server:8080".into(),
                token: FakeApi::TOKEN.into(),
                expires_at: VALID_UNTIL.into(),
                refresh_token: FakeApi::REFRESH.into(),
            })
        );
    }

    #[test]
    fn a_second_factor_request_returns_the_challenge_and_stores_nothing() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        *api.mfa.borrow_mut() = Some(challenge());
        let step = service_with(&api, &store)
            .login("http://x", "ana", "secret123", Locale::Es)
            .unwrap();
        assert!(matches!(step, SignIn::Mfa(c) if c == challenge()));
        assert_eq!(api.token(), None);
        assert_eq!(*store.stored.borrow(), None);
        assert!(matches!(
            LoginOutcome::MfaRequired(challenge()),
            LoginOutcome::MfaRequired(_)
        ));
    }

    #[test]
    fn a_correct_code_signs_in_and_persists_like_a_normal_login() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        *api.expires_at.borrow_mut() = VALID_UNTIL.into();
        let auth = service_with(&api, &store);
        let (session, _) = auth
            .login_mfa(" http://x ", "m", " 123456 ", Locale::Es)
            .unwrap();
        assert_eq!(session.expires_at, VALID_UNTIL);
        assert!(
            api.calls()
                .contains(&Call::LoginMfa("m".into(), "123456".into()))
        );
        assert_eq!(api.token().as_deref(), Some(FakeApi::TOKEN));
        assert_eq!(*store.stored.borrow(), Some(stored_login(VALID_UNTIL)));
    }

    #[test]
    fn a_wrong_code_or_dead_token_stores_nothing() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        let auth = service_with(&api, &store);
        api.fail_next(AppError::Server {
            status: 422,
            code: "mfa.code_invalid".into(),
            message: "no".into(),
        });
        let error = auth
            .login_mfa("http://x", "m", "000000", Locale::Es)
            .unwrap_err();
        assert!(error.has_code("mfa.code_invalid"));
        api.fail_next(AppError::Unauthorized {
            message: "vencido".into(),
        });
        let error = auth
            .login_mfa("http://x", "m", "000000", Locale::Es)
            .unwrap_err();
        assert!(error.is_unauthorized());
        assert_eq!(api.token(), None);
        assert_eq!(*store.stored.borrow(), None);
    }

    #[test]
    fn the_recovery_email_returns_the_masked_address() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        let sent = service_with(&api, &store).send_recovery_email("m").unwrap();
        assert_eq!(sent.email_hint, FakeApi::EMAIL_HINT);
        assert!(api.calls().contains(&Call::SendMfaEmail("m".into())));
    }

    #[test]
    fn recovery_signs_in_persists_and_reports_the_reset() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        *api.expires_at.borrow_mut() = VALID_UNTIL.into();
        let recovered = service_with(&api, &store)
            .recover("http://x", "m", "654321", Locale::Es)
            .unwrap();
        assert!(recovered.mfa_reset);
        assert_eq!(recovered.session.user.username, "recovered");
        assert!(
            api.calls()
                .contains(&Call::RecoverMfa("m".into(), "654321".into()))
        );
        assert_eq!(*store.stored.borrow(), Some(stored_login(VALID_UNTIL)));
    }

    #[test]
    fn refresh_sends_the_refresh_token_and_stores_the_new_pair() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        let (auth, mut session) = signed_in(&api, &store);
        auth.refresh(&mut session).unwrap();
        assert!(
            api.calls()
                .contains(&Call::Refresh(FakeApi::REFRESH.into()))
        );
        assert_eq!(api.token(), Some(FakeApi::NEW_TOKEN.to_string()));
        assert_eq!(session.expires_at, FakeApi::NEW_EXPIRES_AT);
        let kept = store.stored.borrow().clone().unwrap();
        assert_eq!(kept.token, FakeApi::NEW_TOKEN);
        assert_eq!(kept.refresh_token, FakeApi::NEW_REFRESH);
        assert_eq!(kept.expires_at, FakeApi::NEW_EXPIRES_AT);
        assert_eq!(kept.server_url, "http://server:8080");
        auth.refresh(&mut session).unwrap();
        assert_eq!(
            api.calls().last(),
            Some(&Call::Refresh(FakeApi::NEW_REFRESH.into()))
        );
    }

    #[test]
    fn a_failed_refresh_changes_nothing() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        let (auth, mut session) = signed_in(&api, &store);
        api.fail_next(AppError::Unauthorized {
            message: "refresh".into(),
        });
        assert!(auth.refresh(&mut session).unwrap_err().is_unauthorized());
        assert_eq!(api.token(), Some(FakeApi::TOKEN.to_string()));
        assert_eq!(session.expires_at, VALID_UNTIL);
    }

    #[test]
    fn logout_calls_the_api_and_clears_memory_and_keyring() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        let (auth, _) = signed_in(&api, &store);
        auth.logout();
        assert_eq!(api.calls().last(), Some(&Call::Logout));
        assert_eq!(api.token(), None);
        assert_eq!(*store.stored.borrow(), None);
    }

    #[test]
    fn logout_ignores_network_errors() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        let (auth, _) = signed_in(&api, &store);
        api.fail_next(AppError::Transport {
            detail: "down".into(),
        });
        auth.logout();
        assert_eq!(api.token(), None);
        assert_eq!(*store.stored.borrow(), None);
    }

    #[test]
    fn a_rejected_token_is_forgotten_without_calling_logout() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        let (auth, _) = signed_in(&api, &store);
        assert!(auth.expire_on_unauthorized(&AppError::Unauthorized {
            message: "expired".into()
        }));
        assert!(!api.calls().contains(&Call::Logout));
        assert_eq!(*store.stored.borrow(), None);
    }

    #[test]
    fn startup_resumes_a_stored_session_that_is_still_valid() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        *store.stored.borrow_mut() = Some(stored(VALID_UNTIL));
        let auth = service_with(&api, &store);
        let resumed = auth.resume(Locale::Es, now());
        let (session, _) = resumed.restored.expect("restored");
        assert_eq!(session.user.username, "ana");
        assert_eq!(session.expires_at, VALID_UNTIL);
        assert_eq!(api.token(), Some("stored-token".into()));
        let calls = api.calls();
        assert!(calls.contains(&Call::SetServer("http://saved:8080".into())));
        assert!(calls.contains(&Call::CurrentUser));
        // The restored session can be refreshed with the stored refresh token.
        let mut session = session;
        auth.refresh(&mut session).unwrap();
        assert!(
            api.calls()
                .contains(&Call::Refresh("stored-refresh".into()))
        );
    }

    #[test]
    fn startup_with_an_expired_session_asks_for_login_and_forgets_the_tokens() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        *store.stored.borrow_mut() = Some(stored(EXPIRED_AT));
        let resumed = service_with(&api, &store).resume(Locale::Es, now());
        assert!(resumed.restored.is_none());
        assert_eq!(resumed.server_url.as_deref(), Some("http://saved:8080"));
        assert!(!api.calls().contains(&Call::CurrentUser));
        assert_eq!(api.token(), None);
        let kept = store.stored.borrow().clone().unwrap();
        assert!(!kept.has_tokens());
        assert_eq!(kept.refresh_token, "");
        assert_eq!(kept.server_url, "http://saved:8080");
    }

    #[test]
    fn startup_without_stored_session_asks_for_login() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        let resumed = service_with(&api, &store).resume(Locale::Es, now());
        assert!(resumed.restored.is_none());
        assert_eq!(resumed.server_url, None);
        assert!(api.calls().is_empty());
    }

    #[test]
    fn startup_rejected_by_the_server_goes_to_login() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        *store.stored.borrow_mut() = Some(stored(VALID_UNTIL));
        api.fail_next(AppError::Unauthorized {
            message: "revoked".into(),
        });
        let resumed = service_with(&api, &store).resume(Locale::Es, now());
        assert!(resumed.restored.is_none());
        assert_eq!(api.token(), None);
        assert!(!store.stored.borrow().clone().unwrap().has_tokens());
    }

    #[test]
    fn startup_with_the_server_down_keeps_the_stored_session() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        *store.stored.borrow_mut() = Some(stored(VALID_UNTIL));
        api.fail_next(AppError::Transport {
            detail: "down".into(),
        });
        let resumed = service_with(&api, &store).resume(Locale::Es, now());
        assert!(resumed.restored.is_none());
        assert!(matches!(resumed.error, Some(AppError::Transport { .. })));
        assert!(store.stored.borrow().clone().unwrap().has_tokens());
    }

    #[test]
    fn an_unavailable_keyring_is_reported_once_and_never_blocks() {
        let (api, store) = (Rc::new(FakeApi::default()), Rc::new(MemoryStore::default()));
        store.unavailable.set(true);
        let auth = service_with(&api, &store);
        assert!(auth.resume(Locale::Es, now()).restored.is_none());
        assert!(auth.take_persistence_notice());
        assert!(!auth.take_persistence_notice());
        *api.expires_at.borrow_mut() = VALID_UNTIL.into();
        let (session, _) = done(
            auth.login("http://x", "ana", "secret123", Locale::Es)
                .unwrap(),
        );
        assert_eq!(session.expires_at, VALID_UNTIL);
        assert_eq!(api.token(), Some(FakeApi::TOKEN.to_string()));
        assert!(auth.take_persistence_notice());
    }

    #[test]
    fn login_stores_token_and_switches_to_the_account_locale() {
        let api = Rc::new(FakeApi::default());
        api.settings.borrow_mut().locale = Locale::En;
        let (session, settings) = done(
            service(&api)
                .login(" http://server:8080 ", " ana ", "secret123", Locale::Es)
                .unwrap(),
        );
        assert_eq!(settings.locale, Locale::En);
        assert_eq!(session.active().id(), session.user.id);
        assert!(session.can_write());
        let calls = api.calls();
        assert_eq!(calls[0], Call::SetServer("http://server:8080".into()));
        assert_eq!(calls[1], Call::SetLocale(Locale::Es));
        assert!(calls.contains(&Call::Login("ana".into())));
        assert_eq!(api.token(), Some(FakeApi::TOKEN.to_string()));
        assert_eq!(calls.last(), Some(&Call::SetLocale(Locale::En)));
    }

    #[test]
    fn failed_login_keeps_no_token() {
        let api = Rc::new(FakeApi::default());
        api.fail_next(AppError::Unauthorized {
            message: "Credenciales inválidas".into(),
        });
        let error = service(&api)
            .login("http://x", "ana", "bad", Locale::Es)
            .unwrap_err();
        assert!(error.is_unauthorized());
        assert_eq!(api.token(), None);
    }

    #[test]
    fn unauthorized_errors_drop_the_token() {
        let api = Rc::new(FakeApi::default());
        let auth = service(&api);
        done(
            auth.login("http://x", "ana", "secret123", Locale::Es)
                .unwrap(),
        );
        assert!(!auth.expire_on_unauthorized(&AppError::ReadOnly));
        assert!(api.token().is_some());
        assert!(auth.expire_on_unauthorized(&AppError::Unauthorized {
            message: "expired".into()
        }));
        assert_eq!(api.token(), None);
    }

    #[test]
    fn locale_comes_from_settings_after_login_and_from_the_selector_before() {
        let settings = AppSettings {
            locale: Locale::En,
            ..AppSettings::default()
        };
        assert_eq!(effective_locale(Locale::Es, None), Locale::Es);
        assert_eq!(effective_locale(Locale::Es, Some(&settings)), Locale::En);
    }

    #[test]
    fn shared_accounts_are_read_only_and_selection_survives_refresh() {
        let me = user(1, "ana");
        let mut session = Session::new(
            me.clone(),
            String::new(),
            vec![
                account(1, "ana", Permission::Owner),
                account(2, "luis", Permission::Read),
            ],
        );
        assert!(session.can_write());
        assert_eq!(session.shared_with_me().count(), 1);
        assert!(session.select(2));
        assert!(!session.can_write());
        assert!(!session.is_own_active());
        assert!(!session.select(99));
        assert_eq!(session.active().id(), 2);
        session.set_accounts(vec![
            account(1, "ana", Permission::Owner),
            account(2, "luis", Permission::Read),
        ]);
        assert_eq!(session.active().id(), 2);
        session.set_accounts(vec![account(1, "ana", Permission::Owner)]);
        assert_eq!(session.active().id(), 1);
        assert!(session.can_write());
    }

    #[test]
    fn own_account_is_always_present() {
        let session = Session::new(
            user(7, "eva"),
            String::new(),
            vec![account(2, "luis", Permission::Read)],
        );
        assert_eq!(session.own().id(), 7);
        assert_eq!(session.accounts.len(), 2);
        assert!(session.can_write());
    }
}
