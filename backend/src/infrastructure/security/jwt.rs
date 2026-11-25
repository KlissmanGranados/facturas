use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{Duration, Utc};
use jsonwebtoken::errors::ErrorKind;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::application::ports::{IssuedToken, TokenClaims, TokenService};
use crate::domain::error::{DomainResult, ErrorCode, Failure};

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    sub: String,
    sid: i64,
    iat: i64,
    exp: i64,
}

pub struct JwtTokenService {
    encoding: EncodingKey,
    decoding: DecodingKey,
    validation: Validation,
    lenient_validation: Validation,
    ttl: Duration,
}

impl JwtTokenService {
    pub fn new(secret: &str, ttl_minutes: i64) -> Result<Self, jsonwebtoken::errors::Error> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = 0;
        let mut lenient_validation = validation.clone();
        lenient_validation.validate_exp = false;
        Ok(Self {
            encoding: EncodingKey::from_secret(secret.as_bytes())?,
            decoding: DecodingKey::from_secret(secret.as_bytes())?,
            validation,
            lenient_validation,
            ttl: Duration::minutes(ttl_minutes),
        })
    }
}

const REFRESH_TOKEN_BYTES: usize = 32;

impl JwtTokenService {
    fn decode_claims(&self, token: &str, validation: &Validation) -> DomainResult<TokenClaims> {
        match decode::<Claims>(token, &self.decoding, validation) {
            Ok(data) => data
                .claims
                .sub
                .parse::<i64>()
                .map(|user_id| TokenClaims {
                    user_id,
                    session_id: data.claims.sid,
                })
                .map_err(|_| Failure::new(ErrorCode::AuthTokenInvalid)),
            Err(error) if matches!(error.kind(), ErrorKind::ExpiredSignature) => {
                Err(Failure::new(ErrorCode::AuthTokenExpired))
            }
            Err(_) => Err(Failure::new(ErrorCode::AuthTokenInvalid)),
        }
    }
}

impl TokenService for JwtTokenService {
    fn issue(&self, user_id: i64, session_id: i64) -> DomainResult<IssuedToken> {
        let issued_at = Utc::now();
        let expires_at = issued_at + self.ttl;
        let claims = Claims {
            sub: user_id.to_string(),
            sid: session_id,
            iat: issued_at.timestamp(),
            exp: expires_at.timestamp(),
        };
        let token = encode(&Header::new(Algorithm::HS256), &claims, &self.encoding)
            .map_err(Failure::internal)?;
        Ok(IssuedToken {
            token,
            expires_at: chrono::DateTime::from_timestamp(claims.exp, 0).unwrap_or(expires_at),
        })
    }

    fn verify(&self, token: &str) -> DomainResult<TokenClaims> {
        self.decode_claims(token, &self.validation)
    }

    fn verify_ignoring_expiry(&self, token: &str) -> DomainResult<TokenClaims> {
        self.decode_claims(token, &self.lenient_validation)
    }

    fn new_refresh_token(&self) -> DomainResult<String> {
        let mut bytes = [0u8; REFRESH_TOKEN_BYTES];
        getrandom::fill(&mut bytes).map_err(Failure::internal)?;
        Ok(URL_SAFE_NO_PAD.encode(bytes))
    }

    fn hash_refresh_token(&self, token: &str) -> String {
        Sha256::digest(token.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "0123456789abcdef0123456789abcdef";
    const OTHER_SECRET: &str = "fedcba9876543210fedcba9876543210";

    #[test]
    fn issued_tokens_verify_with_the_same_secret_only() {
        let service = JwtTokenService::new(SECRET, 5).unwrap();
        let issued = service.issue(42, 7).unwrap();
        assert_eq!(
            service.verify(&issued.token).unwrap(),
            TokenClaims {
                user_id: 42,
                session_id: 7
            }
        );
        assert!(issued.expires_at > Utc::now());
        let other = JwtTokenService::new(OTHER_SECRET, 5).unwrap();
        assert_eq!(
            other.verify(&issued.token).unwrap_err().code,
            ErrorCode::AuthTokenInvalid
        );
        assert_eq!(
            service.verify("garbage").unwrap_err().code,
            ErrorCode::AuthTokenInvalid
        );
    }

    #[test]
    fn expired_tokens_are_rejected() {
        let service = JwtTokenService::new(SECRET, -1).unwrap();
        let issued = service.issue(1, 1).unwrap();
        assert_eq!(
            service.verify(&issued.token).unwrap_err().code,
            ErrorCode::AuthTokenExpired
        );
        assert_eq!(
            service
                .verify_ignoring_expiry(&issued.token)
                .unwrap()
                .session_id,
            1
        );
    }

    #[test]
    fn expired_tokens_with_a_bad_signature_are_invalid_not_expired() {
        let signer = JwtTokenService::new(OTHER_SECRET, -1).unwrap();
        let forged = signer.issue(1, 1).unwrap();
        let service = JwtTokenService::new(SECRET, 5).unwrap();
        assert_eq!(
            service.verify(&forged.token).unwrap_err().code,
            ErrorCode::AuthTokenInvalid
        );
        assert_eq!(
            service
                .verify_ignoring_expiry(&forged.token)
                .unwrap_err()
                .code,
            ErrorCode::AuthTokenInvalid
        );
    }

    #[test]
    fn refresh_tokens_are_random_and_hash_to_sha256_hex() {
        let service = JwtTokenService::new(SECRET, 5).unwrap();
        let first = service.new_refresh_token().unwrap();
        assert_eq!(first.len(), 43);
        assert_ne!(first, service.new_refresh_token().unwrap());
        assert_eq!(
            service.hash_refresh_token("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
