use std::rc::Rc;

use super::login_flow::is_code;
use super::ports::{AppResult, MfaSetup, SecurityPort};
use crate::domain::User;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailStatus {
    Missing,
    Unverified,
    Verified,
}

pub fn email_status(user: &User) -> EmailStatus {
    match (&user.email, user.email_verified) {
        (None, _) => EmailStatus::Missing,
        (Some(_), false) => EmailStatus::Unverified,
        (Some(_), true) => EmailStatus::Verified,
    }
}

/// Two-step verification needs a verified email (to recover the account).
pub fn can_set_up(user: &User) -> bool {
    !user.mfa_enabled && email_status(user) == EmailStatus::Verified
}

/// Thin wrapper over the port that cleans what the user typed.
pub struct SecurityService {
    port: Rc<dyn SecurityPort>,
}

impl SecurityService {
    pub fn new(port: Rc<dyn SecurityPort>) -> Self {
        Self { port }
    }

    pub fn set_email(&self, email: &str) -> AppResult<User> {
        self.port.set_email(email.trim())
    }

    pub fn verify_email(&self, code: &str) -> AppResult<User> {
        self.port.verify_email(code.trim())
    }

    pub fn start_setup(&self) -> AppResult<MfaSetup> {
        self.port.mfa_setup()
    }

    pub fn enable(&self, code: &str) -> AppResult<User> {
        self.port.mfa_enable(code.trim())
    }

    pub fn disable(&self, password: &str, code: &str) -> AppResult<User> {
        self.port.mfa_disable(password, code.trim())
    }
}

/// What the Security section is showing and what the user typed.
#[derive(Debug, Default)]
pub struct SecurityState {
    pub editing_email: bool,
    pub email_input: String,
    pub email_code: String,
    /// A started setup: the secret and QR the user adds to the authenticator.
    pub setup: Option<MfaSetup>,
    pub mfa_code: String,
    pub copied: bool,
    pub disabling: bool,
    pub disable_password: String,
    pub disable_code: String,
    pub error: Option<String>,
    /// Shown after a recovery login turned the second factor off.
    pub notice: Option<String>,
}

impl SecurityState {
    pub fn edit_email(&mut self, current: Option<&str>) {
        self.editing_email = true;
        self.email_input = current.unwrap_or_default().to_string();
        self.error = None;
    }

    pub fn cancel_email(&mut self) {
        self.editing_email = false;
        self.email_input.clear();
        self.error = None;
    }

    /// The server accepted the email and sent the verification code.
    pub fn email_saved(&mut self) {
        self.editing_email = false;
        self.email_input.clear();
        self.email_code.clear();
        self.error = None;
    }

    pub fn email_verified(&mut self) {
        self.email_code.clear();
        self.error = None;
    }

    pub fn setup_started(&mut self, setup: MfaSetup) {
        self.setup = Some(setup);
        self.mfa_code.clear();
        self.copied = false;
        self.error = None;
    }

    pub fn mark_copied(&mut self) {
        self.copied = true;
    }

    pub fn cancel_setup(&mut self) {
        self.setup = None;
        self.mfa_code.clear();
        self.copied = false;
        self.error = None;
    }

    pub fn mfa_enabled(&mut self) {
        self.cancel_setup();
        self.notice = None;
    }

    pub fn can_enable(&self) -> bool {
        self.setup.is_some() && is_code(&self.mfa_code)
    }

    pub fn start_disable(&mut self) {
        self.disabling = true;
        self.error = None;
    }

    pub fn cancel_disable(&mut self) {
        self.disabling = false;
        self.disable_password.clear();
        self.disable_code.clear();
        self.error = None;
    }

    pub fn mfa_disabled(&mut self) {
        self.cancel_disable();
    }

    pub fn can_disable(&self) -> bool {
        !self.disable_password.is_empty() && is_code(&self.disable_code)
    }
}
