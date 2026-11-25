//! When a session needs attention. Pure so the timing can be tested with an
//! injected clock.

use chrono::{DateTime, Utc};

/// How long before the token expires the user is warned.
pub const WARNING_WINDOW_SECS: i64 = 5 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpiryState {
    /// Outside the warning window; `warn_in` seconds until it opens.
    Active { warn_in: i64 },
    /// Inside the warning window; `remaining` seconds until the token expires.
    Warning { remaining: i64 },
    /// The token expired: the session must end.
    Expired,
}

/// The state of a token that expires at `expires_at` (RFC 3339) as of `now`.
/// A missing or unreadable expiry never ends the session by itself; the
/// server still answers 401 when the token is not valid.
pub fn expiry_state(expires_at: &str, now: DateTime<Utc>) -> ExpiryState {
    let Ok(expires) = DateTime::parse_from_rfc3339(expires_at) else {
        return ExpiryState::Active { warn_in: i64::MAX };
    };
    let remaining = (expires.with_timezone(&Utc) - now).num_seconds();
    if remaining <= 0 {
        ExpiryState::Expired
    } else if remaining <= WARNING_WINDOW_SECS {
        ExpiryState::Warning { remaining }
    } else {
        ExpiryState::Active {
            warn_in: remaining - WARNING_WINDOW_SECS,
        }
    }
}

/// `mm:ss` for a countdown of `secs` seconds.
pub fn countdown(secs: i64) -> String {
    let secs = secs.max(0);
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    fn at(secs: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap() + Duration::seconds(secs)
    }

    const EXPIRES: &str = "2026-01-01T13:00:00Z";

    #[test]
    fn outside_the_window_the_session_is_active() {
        // 13:00 expiry, 12:00 now: the window opens at 12:55.
        assert_eq!(
            expiry_state(EXPIRES, at(0)),
            ExpiryState::Active { warn_in: 3300 }
        );
        assert_eq!(
            expiry_state(EXPIRES, at(3299)),
            ExpiryState::Active { warn_in: 1 }
        );
    }

    #[test]
    fn the_window_opens_five_minutes_before_expiry() {
        assert_eq!(
            expiry_state(EXPIRES, at(3300)),
            ExpiryState::Warning { remaining: 300 }
        );
        assert_eq!(
            expiry_state(EXPIRES, at(3599)),
            ExpiryState::Warning { remaining: 1 }
        );
    }

    #[test]
    fn already_inside_the_window_at_startup_warns_immediately() {
        assert_eq!(
            expiry_state("2026-01-01T12:02:30+00:00", at(0)),
            ExpiryState::Warning { remaining: 150 }
        );
    }

    #[test]
    fn at_zero_and_after_the_session_is_expired() {
        assert_eq!(expiry_state(EXPIRES, at(3600)), ExpiryState::Expired);
        assert_eq!(expiry_state(EXPIRES, at(9999)), ExpiryState::Expired);
    }

    #[test]
    fn offsets_are_honoured() {
        assert_eq!(
            expiry_state("2026-01-01T09:00:00-04:00", at(0)),
            ExpiryState::Active { warn_in: 3300 }
        );
    }

    #[test]
    fn unreadable_expiry_never_expires_locally() {
        for value in ["", "soon"] {
            assert!(matches!(
                expiry_state(value, at(0)),
                ExpiryState::Active { .. }
            ));
        }
    }

    #[test]
    fn countdown_is_minutes_and_seconds() {
        assert_eq!(countdown(300), "05:00");
        assert_eq!(countdown(61), "01:01");
        assert_eq!(countdown(9), "00:09");
        assert_eq!(countdown(0), "00:00");
        assert_eq!(countdown(-4), "00:00");
    }
}
