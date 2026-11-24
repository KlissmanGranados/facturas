use std::rc::Rc;

use super::AppError;
use super::ports::{AccountPort, AppResult, AuthPort, ConnectionPort, SettingsPort};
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

pub struct AuthService {
    connection: Rc<dyn ConnectionPort>,
    auth: Rc<dyn AuthPort>,
    accounts: Rc<dyn AccountPort>,
    settings: Rc<dyn SettingsPort>,
}

impl AuthService {
    pub fn new(
        connection: Rc<dyn ConnectionPort>,
        auth: Rc<dyn AuthPort>,
        accounts: Rc<dyn AccountPort>,
        settings: Rc<dyn SettingsPort>,
    ) -> Self {
        Self {
            connection,
            auth,
            accounts,
            settings,
        }
    }

    pub fn login(
        &self,
        server_url: &str,
        username: &str,
        password: &str,
        locale: Locale,
    ) -> AppResult<(Session, AppSettings)> {
        self.connection.set_server(server_url.trim());
        self.connection.set_locale(locale);
        self.connection.set_token(None);
        let login = self.auth.login(username.trim(), password)?;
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
                Ok((session, settings))
            }
            Err(error) => {
                self.connection.set_token(None);
                Err(error)
            }
        }
    }

    pub fn refresh_accounts(&self, session: &mut Session) -> AppResult<()> {
        let accounts = self.accounts.accounts()?;
        session.set_accounts(accounts);
        Ok(())
    }

    pub fn set_locale(&self, locale: Locale) {
        self.connection.set_locale(locale);
    }

    pub fn logout(&self) {
        self.connection.set_token(None);
    }

    pub fn expire_on_unauthorized(&self, error: &AppError) -> bool {
        if error.is_unauthorized() {
            self.logout();
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::fakes::{Call, FakeApi, account, user};

    fn service(api: &Rc<FakeApi>) -> AuthService {
        AuthService::new(api.clone(), api.clone(), api.clone(), api.clone())
    }

    #[test]
    fn login_stores_token_and_switches_to_the_account_locale() {
        let api = Rc::new(FakeApi::default());
        api.settings.borrow_mut().locale = Locale::En;
        let (session, settings) = service(&api)
            .login(" http://server:8080 ", " ana ", "secret123", Locale::Es)
            .unwrap();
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
        auth.login("http://x", "ana", "secret123", Locale::Es)
            .unwrap();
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
