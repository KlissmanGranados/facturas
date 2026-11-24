use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher as _, PasswordVerifier as _};

use crate::application::ports::PasswordHasher;
use crate::domain::error::{DomainResult, Failure};

#[derive(Default)]
pub struct Argon2Hasher {
    argon2: Argon2<'static>,
}

impl Argon2Hasher {
    pub fn new() -> Self {
        Self::default()
    }
}

impl PasswordHasher for Argon2Hasher {
    fn hash(&self, password: &str) -> DomainResult<String> {
        self.argon2
            .hash_password(password.as_bytes())
            .map(|hash| hash.to_string())
            .map_err(Failure::internal)
    }

    fn verify(&self, password: &str, hash: &str) -> bool {
        PasswordHash::new(hash)
            .map(|parsed| {
                self.argon2
                    .verify_password(password.as_bytes(), &parsed)
                    .is_ok()
            })
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARGON2ID_PREFIX: &str = "$argon2id$";

    #[test]
    fn hashes_with_argon2id_and_verifies() {
        let hasher = Argon2Hasher::new();
        let hash = hasher.hash("secret-password").unwrap();
        assert!(hash.starts_with(ARGON2ID_PREFIX));
        assert!(hasher.verify("secret-password", &hash));
        assert!(!hasher.verify("wrong-password", &hash));
        assert!(!hasher.verify("secret-password", "not-a-hash"));
    }
}
