use std::rc::Rc;

use super::login_flow::is_code;
use super::ports::{AppResult, EmailCodeSent, MfaSetup, SecurityPort};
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

    /// The password is sent exactly as typed; only the code is cleaned.
    pub fn enable(&self, password: &str, code: &str) -> AppResult<User> {
        self.port.mfa_enable(password, code.trim())
    }

    pub fn send_disable_code(&self) -> AppResult<EmailCodeSent> {
        self.port.mfa_send_disable_email()
    }

    pub fn disable(&self, password: &str, email_code: &str) -> AppResult<User> {
        self.port.mfa_disable(password, email_code.trim())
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
    /// The password the server asks for to turn the second factor on.
    pub enable_password: String,
    pub copied: bool,
    pub disabling: bool,
    pub disable_password: String,
    /// Masked address the disable code went to; `None` until it was sent.
    pub disable_sent_to: Option<String>,
    /// The code that arrived by email.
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
        self.enable_password.clear();
        self.copied = false;
        self.error = None;
    }

    pub fn mark_copied(&mut self) {
        self.copied = true;
    }

    pub fn cancel_setup(&mut self) {
        self.setup = None;
        self.mfa_code.clear();
        self.enable_password.clear();
        self.copied = false;
        self.error = None;
    }

    pub fn mfa_enabled(&mut self) {
        self.cancel_setup();
        self.notice = None;
    }

    pub fn can_enable(&self) -> bool {
        self.setup.is_some() && !self.enable_password.is_empty() && is_code(&self.mfa_code)
    }

    pub fn start_disable(&mut self) {
        self.disabling = true;
        self.error = None;
    }

    pub fn cancel_disable(&mut self) {
        self.disabling = false;
        self.disable_password.clear();
        self.disable_sent_to = None;
        self.disable_code.clear();
        self.error = None;
    }

    /// The server sent the disable code (or sent it again).
    pub fn disable_code_sent(&mut self, email_hint: String) {
        self.disable_sent_to = Some(email_hint);
        self.disable_code.clear();
        self.error = None;
    }

    pub fn can_send_disable_code(&self) -> bool {
        !self.disable_password.is_empty()
    }

    pub fn mfa_disabled(&mut self) {
        self.cancel_disable();
    }

    pub fn can_disable(&self) -> bool {
        self.can_send_disable_code()
            && self.disable_sent_to.is_some()
            && is_code(&self.disable_code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::fakes::{Call, FakeApi};

    fn service() -> (Rc<FakeApi>, SecurityService) {
        let api = Rc::new(FakeApi::default());
        (api.clone(), SecurityService::new(api))
    }

    #[test]
    fn enabling_forwards_the_password_untouched_and_trims_the_code() {
        let (api, service) = service();
        service.enable(" pa ss ", " 123456 ").unwrap();
        assert_eq!(
            api.calls(),
            vec![Call::MfaEnable(" pa ss ".into(), "123456".into())]
        );
    }

    #[test]
    fn asking_for_the_disable_code_reaches_the_port() {
        let (api, service) = service();
        let sent = service.send_disable_code().unwrap();
        assert_eq!(api.calls(), vec![Call::MfaSendDisableEmail]);
        assert!(!sent.email_hint.is_empty());
    }

    #[test]
    fn disabling_forwards_the_password_and_trims_the_email_code() {
        let (api, service) = service();
        service.disable("secret", " 654321 ").unwrap();
        assert_eq!(
            api.calls(),
            vec![Call::MfaDisable("secret".into(), "654321".into())]
        );
    }

    fn setup() -> MfaSetup {
        MfaSetup {
            secret: "S".into(),
            otpauth_url: String::new(),
            qr_png_base64: String::new(),
        }
    }

    #[test]
    fn enabling_needs_the_password_and_a_six_digit_code() {
        let mut state = SecurityState::default();
        state.setup_started(setup());
        state.mfa_code = "123456".into();
        assert!(!state.can_enable());
        state.enable_password = "secret".into();
        assert!(state.can_enable());
        state.mfa_code = "12".into();
        assert!(!state.can_enable());
    }

    #[test]
    fn cancelling_the_setup_forgets_the_typed_password() {
        let mut state = SecurityState::default();
        state.setup_started(setup());
        state.enable_password = "secret".into();
        state.cancel_setup();
        assert!(state.enable_password.is_empty());
    }

    #[test]
    fn the_disable_code_can_only_be_asked_for_with_a_password() {
        let mut state = SecurityState::default();
        state.start_disable();
        assert!(!state.can_send_disable_code());
        state.disable_password = "secret".into();
        assert!(state.can_send_disable_code());
    }

    #[test]
    fn disabling_needs_the_code_to_have_been_sent_and_typed() {
        let mut state = SecurityState::default();
        state.start_disable();
        state.disable_password = "secret".into();
        state.disable_code = "654321".into();
        assert!(!state.can_disable());
        state.disable_code_sent("a***@x.com".into());
        assert_eq!(state.disable_sent_to.as_deref(), Some("a***@x.com"));
        assert!(!state.can_disable());
        state.disable_code = "654321".into();
        assert!(state.can_disable());
        state.disable_code = "65".into();
        assert!(!state.can_disable());
    }

    #[test]
    fn sending_the_disable_code_again_clears_the_typed_code_and_error() {
        let mut state = SecurityState {
            disable_code: "654321".into(),
            error: Some("x".into()),
            ..SecurityState::default()
        };
        state.disable_code_sent("a***@x.com".into());
        assert!(state.disable_code.is_empty() && state.error.is_none());
    }

    #[test]
    fn cancelling_or_finishing_the_disable_resets_every_step() {
        let mut state = SecurityState::default();
        state.start_disable();
        state.disable_password = "secret".into();
        state.disable_code_sent("a***@x.com".into());
        state.disable_code = "654321".into();
        state.cancel_disable();
        assert!(!state.disabling && state.disable_sent_to.is_none());
        assert!(state.disable_password.is_empty() && state.disable_code.is_empty());
        state.disable_code_sent("h".into());
        state.mfa_disabled();
        assert!(state.disable_sent_to.is_none());
    }
}
