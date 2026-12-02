use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};

pub const PASSKEY_NAME_MAX_LEN: usize = 60;
/// Minutes a started WebAuthn ceremony may wait for the browser's answer.
pub const CHALLENGE_TTL_MINUTES: i64 = 5;

/// A passkey as the account sees it; the credential itself never leaves the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passkey {
    pub id: i64,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChallengeKind {
    Registration,
    Authentication,
}

impl ChallengeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Registration => "registration",
            Self::Authentication => "authentication",
        }
    }
}

/// Trims the name and checks it is present and not longer than the limit.
pub fn normalize_name(raw: &str) -> DomainResult<String> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > PASSKEY_NAME_MAX_LEN {
        return Err(
            Failure::new(ErrorCode::PasskeyNameInvalid).with(ErrorParam::Max, PASSKEY_NAME_MAX_LEN)
        );
    }
    Ok(name.to_string())
}

/// The WebAuthn user handle of an account: its id, reversible so a
/// usernameless sign-in finds the account from the handle alone.
pub fn user_handle(user_id: i64) -> Uuid {
    Uuid::from_u64_pair(0, user_id as u64)
}

/// The account id a handle made by [`user_handle`] stands for.
pub fn user_id_from_handle(handle: Uuid) -> Option<i64> {
    let (high, low) = handle.as_u64_pair();
    if high != 0 {
        return None;
    }
    i64::try_from(low).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_bounded() {
        assert_eq!(normalize_name("  Pixel 8 ").unwrap(), "Pixel 8");
        assert!(normalize_name("   ").is_err());
        assert!(normalize_name(&"a".repeat(PASSKEY_NAME_MAX_LEN)).is_ok());
        let failure = normalize_name(&"a".repeat(PASSKEY_NAME_MAX_LEN + 1)).unwrap_err();
        assert_eq!(failure.code, ErrorCode::PasskeyNameInvalid);
        assert_eq!(failure.param(ErrorParam::Max), Some("60"));
    }

    #[test]
    fn handles_round_trip_to_the_user_id() {
        assert_eq!(user_id_from_handle(user_handle(42)), Some(42));
        assert_eq!(user_id_from_handle(Uuid::new_v4()), None);
    }
}
