//! Payload encryption of the bank-sync queue (contract C2): the `payload`
//! field is `base64(nonce[12] || AES-256-GCM ciphertext || tag[16])` with
//! `AAD = job:{runId}:{attempt}` or `result:{runId}:{attempt}`.

use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{Aead, KeyInit, Payload};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use uuid::Uuid;

pub const KEY_BYTES: usize = 32;
const NONCE_BYTES: usize = 12;
const TAG_BYTES: usize = 16;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PayloadKeyError {
    #[error("the payload key is not valid base64")]
    NotBase64,
    #[error("the payload key must decode to exactly {KEY_BYTES} bytes")]
    WrongLength,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PayloadError {
    #[error("the payload is not valid base64")]
    NotBase64,
    #[error("the payload is too short")]
    TooShort,
    #[error("the payload cannot be decrypted")]
    Decrypt,
    #[error("the payload cannot be encrypted")]
    Encrypt,
}

/// Which queue message a payload belongs to (part of the AAD).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayloadKind {
    Job,
    Result,
}

/// The associated data binding a payload to its run and attempt.
pub fn aad(kind: PayloadKind, run_id: Uuid, attempt: i32) -> String {
    let prefix = match kind {
        PayloadKind::Job => "job",
        PayloadKind::Result => "result",
    };
    format!("{prefix}:{run_id}:{attempt}")
}

#[derive(Clone)]
pub struct PayloadCipher {
    cipher: Aes256Gcm,
}

impl std::fmt::Debug for PayloadCipher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PayloadCipher([redacted])")
    }
}

impl PayloadCipher {
    pub fn new(key: &[u8; KEY_BYTES]) -> Self {
        Self {
            cipher: Aes256Gcm::new(key.into()),
        }
    }

    /// From the base64 text of `BANK_SYNC_PAYLOAD_KEY`.
    pub fn from_base64(key: &str) -> Result<Self, PayloadKeyError> {
        let bytes = STANDARD
            .decode(key.trim())
            .map_err(|_| PayloadKeyError::NotBase64)?;
        let key = <[u8; KEY_BYTES]>::try_from(bytes).map_err(|_| PayloadKeyError::WrongLength)?;
        Ok(Self::new(&key))
    }

    /// Encrypts with a fresh random nonce.
    pub fn encrypt(&self, plain: &[u8], aad: &str) -> Result<String, PayloadError> {
        let mut nonce = [0u8; NONCE_BYTES];
        getrandom::fill(&mut nonce).map_err(|_| PayloadError::Encrypt)?;
        self.encrypt_with_nonce(plain, aad, &nonce)
    }

    /// Encrypts with the given nonce (deterministic: for test vectors only).
    pub fn encrypt_with_nonce(
        &self,
        plain: &[u8],
        aad: &str,
        nonce: &[u8; NONCE_BYTES],
    ) -> Result<String, PayloadError> {
        let sealed = self
            .cipher
            .encrypt(
                nonce.into(),
                Payload {
                    msg: plain,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| PayloadError::Encrypt)?;
        let mut wire = nonce.to_vec();
        wire.extend(sealed);
        Ok(STANDARD.encode(wire))
    }

    pub fn decrypt(&self, payload: &str, aad: &str) -> Result<Vec<u8>, PayloadError> {
        let wire = STANDARD
            .decode(payload.trim())
            .map_err(|_| PayloadError::NotBase64)?;
        if wire.len() < NONCE_BYTES + TAG_BYTES {
            return Err(PayloadError::TooShort);
        }
        let (nonce, sealed) = wire.split_at(NONCE_BYTES);
        let nonce: [u8; NONCE_BYTES] = nonce.try_into().map_err(|_| PayloadError::TooShort)?;
        self.cipher
            .decrypt(
                (&nonce).into(),
                Payload {
                    msg: sealed,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| PayloadError::Decrypt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; KEY_BYTES] = [0x42; KEY_BYTES];

    fn run() -> Uuid {
        Uuid::parse_str("11111111-2222-4333-8444-555555555555").unwrap()
    }

    #[test]
    fn round_trips_and_hides_the_plaintext() {
        let cipher = PayloadCipher::new(&KEY);
        let aad = aad(PayloadKind::Job, run(), 1);
        let wire = cipher.encrypt(b"{\"password\":\"secreto\"}", &aad).unwrap();
        assert!(!wire.contains("secreto"));
        assert_ne!(
            wire,
            cipher.encrypt(b"{\"password\":\"secreto\"}", &aad).unwrap()
        );
        assert_eq!(
            cipher.decrypt(&wire, &aad).unwrap(),
            b"{\"password\":\"secreto\"}"
        );
    }

    #[test]
    fn tampering_a_wrong_aad_or_a_wrong_key_fail() {
        let cipher = PayloadCipher::new(&KEY);
        let job = aad(PayloadKind::Job, run(), 1);
        let wire = cipher.encrypt(b"hello", &job).unwrap();
        // A flipped bit of the ciphertext.
        let mut bytes = STANDARD.decode(&wire).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        assert_eq!(
            cipher.decrypt(&STANDARD.encode(bytes), &job),
            Err(PayloadError::Decrypt)
        );
        // Another attempt, another kind, another run: AAD mismatch.
        for other in [
            aad(PayloadKind::Job, run(), 2),
            aad(PayloadKind::Result, run(), 1),
            aad(PayloadKind::Job, Uuid::nil(), 1),
        ] {
            assert_eq!(cipher.decrypt(&wire, &other), Err(PayloadError::Decrypt));
        }
        assert_eq!(
            PayloadCipher::new(&[0x43; KEY_BYTES]).decrypt(&wire, &job),
            Err(PayloadError::Decrypt)
        );
        assert_eq!(cipher.decrypt("!!!", &job), Err(PayloadError::NotBase64));
        assert_eq!(cipher.decrypt("AAAA", &job), Err(PayloadError::TooShort));
    }

    #[test]
    fn the_key_must_be_exactly_32_base64_bytes() {
        assert!(PayloadCipher::from_base64(&STANDARD.encode(KEY)).is_ok());
        assert_eq!(
            PayloadCipher::from_base64(&STANDARD.encode([1u8; 16])).unwrap_err(),
            PayloadKeyError::WrongLength
        );
        assert_eq!(
            PayloadCipher::from_base64("not base64!").unwrap_err(),
            PayloadKeyError::NotBase64
        );
    }

    /// The same vector is checked by bank-sync: key 0x42 * 32, nonce
    /// 0x00..0x0b, AAD `job:{run}:1`.
    #[test]
    fn cross_language_vector() {
        let cipher = PayloadCipher::new(&KEY);
        let nonce: [u8; NONCE_BYTES] = std::array::from_fn(|index| index as u8);
        let wire = cipher
            .encrypt_with_nonce(
                br#"{"bank":"banesco","accountSuffix":"4508"}"#,
                &aad(PayloadKind::Job, run(), 1),
                &nonce,
            )
            .unwrap();
        assert_eq!(
            wire,
            "AAECAwQFBgcICQoLfvzzvN9H0DG/ZCV9tK44VBCx7AvDKo2cfe1zUvxy1Id2gauWRAAa25cqEH+6ax6pRtZCtcdN2bRy"
        );
    }
}
