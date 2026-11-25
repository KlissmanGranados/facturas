//! The session in the operating system keyring (Secret Service, Keychain or
//! Credential Manager). There is deliberately no file fallback: without a
//! keyring the session is simply not remembered.

use crate::application::ports::{SessionStore, StoreError, StoredSession};

const SERVICE: &str = "facturador";
const ENTRY: &str = "session";

pub struct KeyringStore;

impl KeyringStore {
    fn entry() -> Result<keyring::Entry, StoreError> {
        keyring::Entry::new(SERVICE, ENTRY).map_err(|e| StoreError(e.to_string()))
    }
}

fn encode(session: &StoredSession) -> Result<String, StoreError> {
    serde_json::to_string(session).map_err(|e| StoreError(e.to_string()))
}

/// An entry that cannot be read back is treated as absent rather than as an
/// error: it is replaced by the next login.
fn decode(secret: &str) -> Option<StoredSession> {
    serde_json::from_str(secret).ok()
}

impl SessionStore for KeyringStore {
    fn load(&self) -> Result<Option<StoredSession>, StoreError> {
        match Self::entry()?.get_password() {
            Ok(secret) => Ok(decode(&secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(StoreError(e.to_string())),
        }
    }

    fn save(&self, session: &StoredSession) -> Result<(), StoreError> {
        Self::entry()?
            .set_password(&encode(session)?)
            .map_err(|e| StoreError(e.to_string()))
    }

    fn clear(&self) -> Result<(), StoreError> {
        match Self::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(StoreError(e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stored_secret_round_trips() {
        let session = StoredSession {
            server_url: "http://s".into(),
            token: "t".into(),
            expires_at: "2026-01-01T00:00:00Z".into(),
            refresh_token: "r".into(),
        };
        assert_eq!(decode(&encode(&session).unwrap()), Some(session));
    }

    #[test]
    fn an_unreadable_secret_is_treated_as_absent() {
        assert_eq!(decode("not json"), None);
    }
}
