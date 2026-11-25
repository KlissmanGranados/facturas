use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{Aead, KeyInit};
use chrono::{DateTime, Utc};
use totp_rs::{Algorithm, Builder, Secret, Totp};

use crate::application::ports::{TotpEngine, TotpEnrollment};
use crate::domain::error::{DomainResult, Failure};

pub const KEY_BYTES: usize = 32;
pub const ISSUER: &str = "Facturador";
const NONCE_BYTES: usize = 12;
const DIGITS: u8 = 6;
const SKEW_STEPS: u16 = 1;
const STEP_SECONDS: u64 = 30;

pub struct Aes256GcmTotp {
    cipher: Option<Aes256Gcm>,
}

impl Aes256GcmTotp {
    pub fn new(key: Option<[u8; KEY_BYTES]>) -> Self {
        Self {
            cipher: key.map(|key| Aes256Gcm::new((&key).into())),
        }
    }

    fn cipher(&self) -> DomainResult<&Aes256Gcm> {
        self.cipher
            .as_ref()
            .ok_or_else(|| crate::domain::error::ErrorCode::MfaUnavailable.into())
    }

    fn seal(&self, plain: &[u8]) -> DomainResult<Vec<u8>> {
        let mut nonce = [0u8; NONCE_BYTES];
        getrandom::fill(&mut nonce).map_err(Failure::internal)?;
        let encrypted = self
            .cipher()?
            .encrypt((&nonce).into(), plain)
            .map_err(|_| Failure::internal("secret encryption failed"))?;
        let mut sealed = nonce.to_vec();
        sealed.extend(encrypted);
        Ok(sealed)
    }

    fn open(&self, sealed: &[u8]) -> DomainResult<Vec<u8>> {
        if sealed.len() <= NONCE_BYTES {
            return Err(Failure::internal("stored secret is malformed"));
        }
        let (nonce, encrypted) = sealed.split_at(NONCE_BYTES);
        let nonce: [u8; NONCE_BYTES] = nonce
            .try_into()
            .map_err(|_| Failure::internal("stored secret is malformed"))?;
        self.cipher()?
            .decrypt((&nonce).into(), encrypted)
            .map_err(|_| Failure::internal("stored secret cannot be decrypted"))
    }

    fn totp(secret: Secret, username: &str) -> DomainResult<Totp> {
        Builder::new()
            .with_algorithm(Algorithm::SHA1)
            .with_digits(DIGITS)
            .with_skew(SKEW_STEPS)
            .with_step_duration(STEP_SECONDS)
            .with_secret(secret)
            .with_account_name(username)
            .with_issuer(Some(ISSUER))
            .build()
            .map_err(Failure::internal)
    }
}

impl TotpEngine for Aes256GcmTotp {
    fn available(&self) -> bool {
        self.cipher.is_some()
    }

    fn enroll(&self, username: &str) -> DomainResult<TotpEnrollment> {
        self.cipher()?;
        let secret = Secret::generate();
        let base32 = secret.to_base32();
        let totp = Self::totp(secret, username)?;
        Ok(TotpEnrollment {
            otpauth_url: totp.to_url().map_err(Failure::internal)?,
            qr_png_base64: totp.to_qr_base64().map_err(Failure::internal)?,
            sealed_secret: self.seal(base32.as_bytes())?,
            secret: base32,
        })
    }

    fn verify(
        &self,
        sealed_secret: &[u8],
        code: &str,
        now: DateTime<Utc>,
    ) -> DomainResult<Option<i64>> {
        let plain = self.open(sealed_secret)?;
        let base32 = String::from_utf8(plain).map_err(Failure::internal)?;
        let secret = Secret::try_from_base32(base32).map_err(Failure::internal)?;
        let totp = Self::totp(secret, "")?;
        let time = u64::try_from(now.timestamp()).unwrap_or_default();
        Ok(totp
            .check(code, time)
            .and_then(|step| i64::try_from(step).ok()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; KEY_BYTES] = [7; KEY_BYTES];

    fn at(seconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(seconds, 0).unwrap()
    }

    fn code_for(sealed: &[u8], engine: &Aes256GcmTotp, seconds: i64) -> String {
        let base32 = String::from_utf8(engine.open(sealed).unwrap()).unwrap();
        let totp = Aes256GcmTotp::totp(Secret::try_from_base32(base32).unwrap(), "x").unwrap();
        totp.generate(seconds as u64).to_string()
    }

    #[test]
    fn enrollment_exposes_secret_url_and_qr_but_stores_it_encrypted() {
        let engine = Aes256GcmTotp::new(Some(KEY));
        let enrollment = engine.enroll("ana").unwrap();
        assert!(
            enrollment
                .otpauth_url
                .starts_with("otpauth://totp/Facturador:ana?")
        );
        assert!(enrollment.otpauth_url.contains("issuer=Facturador"));
        assert!(
            enrollment
                .otpauth_url
                .contains(&format!("secret={}", enrollment.secret))
        );
        assert!(!enrollment.qr_png_base64.is_empty());
        let stored = String::from_utf8_lossy(&enrollment.sealed_secret).to_string();
        assert!(!stored.contains(&enrollment.secret));
        assert_ne!(
            enrollment.sealed_secret,
            engine.seal(enrollment.secret.as_bytes()).unwrap()
        );
    }

    #[test]
    fn codes_verify_within_one_step_and_report_the_step() {
        let engine = Aes256GcmTotp::new(Some(KEY));
        let sealed = engine.enroll("ana").unwrap().sealed_secret;
        let now = 1_700_000_010;
        let code = code_for(&sealed, &engine, now);
        assert_eq!(
            engine.verify(&sealed, &code, at(now)).unwrap(),
            Some(now / 30)
        );
        assert_eq!(
            engine.verify(&sealed, &code, at(now + 30)).unwrap(),
            Some(now / 30)
        );
        assert_eq!(engine.verify(&sealed, &code, at(now + 90)).unwrap(), None);
        assert_eq!(engine.verify(&sealed, "000000x", at(now)).unwrap(), None);
    }

    #[test]
    fn a_wrong_key_cannot_open_the_secret_and_a_missing_key_disables_mfa() {
        let engine = Aes256GcmTotp::new(Some(KEY));
        let sealed = engine.enroll("ana").unwrap().sealed_secret;
        let other = Aes256GcmTotp::new(Some([8; KEY_BYTES]));
        assert!(other.verify(&sealed, "123456", at(0)).is_err());
        let disabled = Aes256GcmTotp::new(None);
        assert!(!disabled.available());
        assert_eq!(
            disabled.enroll("ana").unwrap_err().code,
            crate::domain::error::ErrorCode::MfaUnavailable
        );
    }
}
