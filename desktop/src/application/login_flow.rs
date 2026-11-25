use super::ports::MfaChallenge;

/// Where the login screen is: the password, then (when the account has a
/// second factor) the authenticator code or the email recovery.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum LoginFlow {
    #[default]
    Password,
    Code {
        challenge: MfaChallenge,
    },
    /// The authenticator is lost: a code is sent to the account's email.
    /// `email_hint` is known once the server sent it.
    Recovery {
        challenge: MfaChallenge,
        email_hint: Option<String>,
    },
}

impl LoginFlow {
    pub fn challenged(challenge: MfaChallenge) -> Self {
        LoginFlow::Code { challenge }
    }

    pub fn lost_factor(self) -> Self {
        match self {
            LoginFlow::Code { challenge } => LoginFlow::Recovery {
                challenge,
                email_hint: None,
            },
            other => other,
        }
    }

    pub fn email_sent(self, hint: String) -> Self {
        match self {
            LoginFlow::Recovery { challenge, .. } => LoginFlow::Recovery {
                challenge,
                email_hint: Some(hint),
            },
            other => other,
        }
    }

    pub fn back(self) -> Self {
        match self {
            LoginFlow::Recovery { challenge, .. } => LoginFlow::Code { challenge },
            _ => LoginFlow::Password,
        }
    }

    /// The server no longer accepts the second-step token.
    pub fn token_invalid(self) -> Self {
        LoginFlow::Password
    }

    pub fn token(&self) -> Option<&str> {
        match self {
            LoginFlow::Password => None,
            LoginFlow::Code { challenge } | LoginFlow::Recovery { challenge, .. } => {
                Some(&challenge.mfa_token)
            }
        }
    }

    pub fn email_hint(&self) -> Option<&str> {
        match self {
            LoginFlow::Recovery { email_hint, .. } => email_hint.as_deref(),
            _ => None,
        }
    }

    /// True when the step has a code input to submit.
    pub fn can_submit(&self) -> bool {
        match self {
            LoginFlow::Password => false,
            LoginFlow::Code { .. } => true,
            LoginFlow::Recovery { email_hint, .. } => email_hint.is_some(),
        }
    }
}

const CODE_LENGTH: usize = 6;

/// A six-digit code, as typed (surrounding spaces are ignored).
pub fn is_code(text: &str) -> bool {
    let text = text.trim();
    text.len() == CODE_LENGTH && text.chars().all(|c| c.is_ascii_digit())
}
