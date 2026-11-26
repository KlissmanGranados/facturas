use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{Aead, KeyInit};

use crate::application::ports::SecretSealer;
use crate::domain::error::{DomainResult, ErrorCode, Failure};

pub const KEY_BYTES: usize = 32;
const NONCE_BYTES: usize = 12;

/// AES-256-GCM sealing with the server key (`MFA_ENCRYPTION_KEY`). A sealed
/// value is the random nonce followed by the ciphertext.
pub struct SecretCipher {
    cipher: Option<Aes256Gcm>,
}

impl SecretCipher {
    pub fn new(key: Option<[u8; KEY_BYTES]>) -> Self {
        Self {
            cipher: key.map(|key| Aes256Gcm::new((&key).into())),
        }
    }

    pub fn available(&self) -> bool {
        self.cipher.is_some()
    }

    fn cipher(&self) -> DomainResult<&Aes256Gcm> {
        self.cipher
            .as_ref()
            .ok_or_else(|| ErrorCode::SmtpSecretKeyMissing.into())
    }

    pub fn seal(&self, plain: &[u8]) -> DomainResult<Vec<u8>> {
        let cipher = self.cipher()?;
        let mut nonce = [0u8; NONCE_BYTES];
        getrandom::fill(&mut nonce).map_err(Failure::internal)?;
        let encrypted = cipher
            .encrypt((&nonce).into(), plain)
            .map_err(|_| Failure::internal("secret encryption failed"))?;
        let mut sealed = nonce.to_vec();
        sealed.extend(encrypted);
        Ok(sealed)
    }

    pub fn open(&self, sealed: &[u8]) -> DomainResult<Vec<u8>> {
        let cipher = self.cipher()?;
        if sealed.len() <= NONCE_BYTES {
            return Err(Failure::internal("stored secret is malformed"));
        }
        let (nonce, encrypted) = sealed.split_at(NONCE_BYTES);
        let nonce: [u8; NONCE_BYTES] = nonce
            .try_into()
            .map_err(|_| Failure::internal("stored secret is malformed"))?;
        cipher
            .decrypt((&nonce).into(), encrypted)
            .map_err(|_| Failure::internal("stored secret cannot be decrypted"))
    }
}

impl SecretSealer for SecretCipher {
    fn available(&self) -> bool {
        SecretCipher::available(self)
    }

    fn seal(&self, plain: &[u8]) -> DomainResult<Vec<u8>> {
        SecretCipher::seal(self, plain)
    }

    fn open(&self, sealed: &[u8]) -> DomainResult<Vec<u8>> {
        SecretCipher::open(self, sealed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_secrets_round_trip_and_are_not_plaintext() {
        let cipher = SecretCipher::new(Some([3; KEY_BYTES]));
        let sealed = cipher.seal(b"hunter2-password").unwrap();
        assert!(!String::from_utf8_lossy(&sealed).contains("hunter2"));
        assert_ne!(sealed, cipher.seal(b"hunter2-password").unwrap());
        assert_eq!(cipher.open(&sealed).unwrap(), b"hunter2-password");
    }

    #[test]
    fn a_missing_key_fails_with_its_own_code_and_a_wrong_key_cannot_open() {
        let none = SecretCipher::new(None);
        assert!(!none.available());
        assert_eq!(
            none.seal(b"x").unwrap_err().code,
            crate::domain::error::ErrorCode::SmtpSecretKeyMissing
        );
        let sealed = SecretCipher::new(Some([3; KEY_BYTES])).seal(b"x").unwrap();
        assert!(
            SecretCipher::new(Some([4; KEY_BYTES]))
                .open(&sealed)
                .is_err()
        );
    }
}
