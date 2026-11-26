//! Microsoft identity platform client for the device code flow.

use std::time::Duration;

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;

use crate::application::ports::{
    DeviceCode, DevicePoll, MicrosoftOAuth, OAuthTokens, RefreshOutcome,
};
use crate::domain::error::{DomainResult, ErrorCode, Failure};

pub const DEFAULT_AUTHORITY: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0";
const SCOPE: &str = "https://outlook.office.com/SMTP.Send offline_access openid email profile";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
const TIMEOUT: Duration = Duration::from_secs(15);
/// Largest answer read from Microsoft.
const MAX_BODY_BYTES: usize = 256 * 1024;
const DEFAULT_INTERVAL: u64 = 5;
const DEFAULT_EXPIRES_IN: i64 = 3600;

/// Used when the server has no `MS_OAUTH_CLIENT_ID`.
pub struct UnavailableMicrosoft;

#[async_trait]
impl MicrosoftOAuth for UnavailableMicrosoft {
    fn available(&self) -> bool {
        false
    }

    async fn start_device_code(&self) -> DomainResult<DeviceCode> {
        Err(ErrorCode::SmtpMicrosoftUnavailable.into())
    }

    async fn poll(&self, _device_code: &str) -> DomainResult<DevicePoll> {
        Err(ErrorCode::SmtpMicrosoftUnavailable.into())
    }

    async fn refresh(&self, _refresh_token: &str) -> DomainResult<RefreshOutcome> {
        Err(ErrorCode::SmtpMicrosoftUnavailable.into())
    }
}

/// A public client (no secret, no redirect URI) of the Microsoft identity
/// platform. Tokens and device codes are never logged: only HTTP statuses and
/// Microsoft's error codes are.
pub struct HttpMicrosoftOAuth {
    client: reqwest::Client,
    client_id: String,
    authority: String,
}

impl HttpMicrosoftOAuth {
    pub fn new(client_id: &str, authority: &str) -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: reqwest::Client::builder()
                .timeout(TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            client_id: client_id.to_string(),
            authority: authority.trim_end_matches('/').to_string(),
        })
    }

    async fn post(&self, path: &str, form: &[(&str, &str)]) -> DomainResult<(u16, Vec<u8>)> {
        let response = self
            .client
            .post(format!("{}/{path}", self.authority))
            .form(form)
            .send()
            .await
            .map_err(|error| {
                tracing::warn!(path, kind = describe(&error), "microsoft request failed");
                Failure::new(ErrorCode::SmtpMicrosoftFailed)
            })?;
        let status = response.status().as_u16();
        let mut body = Vec::new();
        let mut response = response;
        while let Some(chunk) = response.chunk().await.map_err(|_| failed())? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_BODY_BYTES {
                return Err(failed());
            }
        }
        Ok((status, body))
    }
}

fn failed() -> Failure {
    Failure::new(ErrorCode::SmtpMicrosoftFailed)
}

fn describe(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connect"
    } else {
        "other"
    }
}

#[derive(Deserialize)]
struct DeviceCodeBody {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    interval: Option<u64>,
}

#[derive(Deserialize)]
struct TokenBody {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
    id_token: Option<String>,
}

#[derive(Deserialize)]
struct ErrorBody {
    error: Option<String>,
}

fn error_code(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<ErrorBody>(body).ok()?.error
}

/// The mailbox an id token names (`email`, else `preferred_username`).
///
/// The payload is decoded WITHOUT verifying the signature, and that is safe
/// only because the address is read for display and as the SMTP user name:
/// the token came directly from Microsoft's token endpoint over TLS in
/// answer to our own request, so it is not attacker-supplied input, and
/// nothing is authorized on the strength of it (the access token is what
/// Microsoft checks when sending).
fn email_from_id_token(id_token: &str) -> Option<String> {
    let payload = id_token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    ["email", "preferred_username"]
        .iter()
        .filter_map(|claim| claims.get(claim)?.as_str())
        .map(str::trim)
        .find(|value| value.contains('@'))
        .map(str::to_string)
}

/// `previous_refresh` is kept when Microsoft does not rotate the refresh token.
fn tokens(body: &[u8], previous_refresh: Option<&str>) -> DomainResult<OAuthTokens> {
    let parsed: TokenBody = serde_json::from_slice(body).map_err(|_| failed())?;
    Ok(OAuthTokens {
        access: parsed.access_token,
        refresh: parsed
            .refresh_token
            .or_else(|| previous_refresh.map(str::to_string))
            .ok_or_else(failed)?,
        expires_in: parsed.expires_in.unwrap_or(DEFAULT_EXPIRES_IN),
        email: parsed.id_token.as_deref().and_then(email_from_id_token),
    })
}

#[async_trait]
impl MicrosoftOAuth for HttpMicrosoftOAuth {
    fn available(&self) -> bool {
        true
    }

    async fn start_device_code(&self) -> DomainResult<DeviceCode> {
        let (status, body) = self
            .post(
                "devicecode",
                &[("client_id", &self.client_id), ("scope", SCOPE)],
            )
            .await?;
        if status != 200 {
            tracing::warn!(status, error = ?error_code(&body), "microsoft device code refused");
            return Err(failed());
        }
        let parsed: DeviceCodeBody = serde_json::from_slice(&body).map_err(|_| failed())?;
        Ok(DeviceCode {
            device_code: parsed.device_code,
            user_code: parsed.user_code,
            verification_uri: parsed.verification_uri,
            expires_in: parsed.expires_in,
            interval: parsed.interval.unwrap_or(DEFAULT_INTERVAL),
        })
    }

    async fn poll(&self, device_code: &str) -> DomainResult<DevicePoll> {
        let (status, body) = self
            .post(
                "token",
                &[
                    ("client_id", &self.client_id),
                    ("grant_type", DEVICE_GRANT),
                    ("device_code", device_code),
                ],
            )
            .await?;
        if status == 200 {
            return Ok(DevicePoll::Granted(tokens(&body, None)?));
        }
        let code = error_code(&body);
        Ok(match code.as_deref() {
            Some("authorization_pending") => DevicePoll::Pending,
            Some("slow_down") => DevicePoll::SlowDown,
            Some("authorization_declined") | Some("access_denied") => DevicePoll::Declined,
            Some("expired_token") | Some("code_expired") => DevicePoll::Expired,
            other => {
                tracing::warn!(status, error = ?other, "microsoft device poll refused");
                if status >= 500 {
                    return Err(failed());
                }
                DevicePoll::Failed(other.unwrap_or("unknown_error").to_string())
            }
        })
    }

    async fn refresh(&self, refresh_token: &str) -> DomainResult<RefreshOutcome> {
        let (status, body) = self
            .post(
                "token",
                &[
                    ("client_id", &self.client_id),
                    ("grant_type", "refresh_token"),
                    ("refresh_token", refresh_token),
                    ("scope", SCOPE),
                ],
            )
            .await?;
        if status == 200 {
            return Ok(RefreshOutcome::Granted(tokens(&body, Some(refresh_token))?));
        }
        let code = error_code(&body);
        // Only a definitive refusal of the grant needs the user to connect
        // again; anything else (outage, throttling) may pass on its own.
        if status == 400 && code.as_deref() == Some("invalid_grant") {
            return Ok(RefreshOutcome::InvalidGrant);
        }
        tracing::warn!(status, error = ?code, "microsoft token refresh failed");
        Err(failed())
    }
}
