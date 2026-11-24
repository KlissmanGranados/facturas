use chrono::{Duration, Utc};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};

use crate::application::ports::{IssuedToken, TokenService};
use crate::domain::error::{DomainResult, ErrorCode, Failure};

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    sub: String,
    iat: i64,
    exp: i64,
}

pub struct JwtTokenService {
    encoding: EncodingKey,
    decoding: DecodingKey,
    validation: Validation,
    ttl: Duration,
}

impl JwtTokenService {
    pub fn new(secret: &str, ttl_minutes: i64) -> Result<Self, jsonwebtoken::errors::Error> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = 0;
        Ok(Self {
            encoding: EncodingKey::from_secret(secret.as_bytes())?,
            decoding: DecodingKey::from_secret(secret.as_bytes())?,
            validation,
            ttl: Duration::minutes(ttl_minutes),
        })
    }
}

impl TokenService for JwtTokenService {
    fn issue(&self, user_id: i64) -> DomainResult<IssuedToken> {
        let issued_at = Utc::now();
        let expires_at = issued_at + self.ttl;
        let claims = Claims {
            sub: user_id.to_string(),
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

    fn verify(&self, token: &str) -> DomainResult<i64> {
        decode::<Claims>(token, &self.decoding, &self.validation)
            .ok()
            .and_then(|data| data.claims.sub.parse::<i64>().ok())
            .ok_or(Failure::new(ErrorCode::AuthTokenInvalid))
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
        let issued = service.issue(42).unwrap();
        assert_eq!(service.verify(&issued.token).unwrap(), 42);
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
        let issued = service.issue(1).unwrap();
        assert_eq!(
            service.verify(&issued.token).unwrap_err().code,
            ErrorCode::AuthTokenInvalid
        );
    }
}
