use axum::Json;
use axum::extract::rejection::JsonRejection;
use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequest, FromRequestParts, Multipart, Path, Query, Request};
use axum::http::StatusCode;
use axum::http::header::{AUTHORIZATION, USER_AGENT};
use axum::http::request::Parts;
use serde::de::DeserializeOwned;

use crate::application::auth::ClientContext;
use crate::domain::error::{ErrorCode, Failure};
use crate::domain::user::User;

use super::error::ApiError;
use super::headers::{AUTH_SCHEME_SEPARATOR, BEARER_SCHEME, FORWARDED_SEPARATOR, X_FORWARDED_FOR};
use super::state::AppState;

/// The authenticated user. Rejected with `auth.password_change_required`
/// while an administrator-set password still has to be replaced; only
/// `SessionUser` endpoints (`GET /me`, `PUT /me/password`) stay reachable.
pub struct CurrentUser(pub User);

/// The authenticated user, even while a password change is pending.
pub struct SessionUser(pub User);

/// A user allowed to administer the system: a pure admin or a user that was
/// granted administration rights.
pub struct AdminUser(pub User);

pub struct BearerToken(pub String);

pub struct ClientInfo(pub ClientContext);

fn bearer_token(parts: &Parts) -> Option<&str> {
    let value = parts.headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.trim().split_once(AUTH_SCHEME_SEPARATOR)?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case(BEARER_SCHEME) && !token.is_empty()).then_some(token)
}

impl FromRequestParts<AppState> for BearerToken {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        _state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        bearer_token(parts)
            .map(|token| Self(token.to_string()))
            .ok_or(ApiError::from(ErrorCode::AuthTokenMissing))
    }
}

fn forwarded_address(parts: &Parts) -> Option<String> {
    let value = parts.headers.get(X_FORWARDED_FOR)?.to_str().ok()?;
    let last = value.rsplit(FORWARDED_SEPARATOR).next()?.trim();
    last.parse::<IpAddr>().ok().map(|ip| ip.to_string())
}

impl FromRequestParts<AppState> for ClientInfo {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(address)| address.ip().to_string());
        let ip = if state.trust_proxy_headers {
            forwarded_address(parts).or(peer)
        } else {
            peer
        };
        let user_agent = parts
            .headers
            .get(USER_AGENT)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        Ok(Self(ClientContext { ip, user_agent }))
    }
}

impl FromRequestParts<AppState> for SessionUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let BearerToken(token) = BearerToken::from_request_parts(parts, state).await?;
        let user = state.services.auth.authenticate(&token).await?;
        Ok(Self(user))
    }
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let SessionUser(user) = SessionUser::from_request_parts(parts, state).await?;
        if user.must_change_password {
            return Err(ErrorCode::AuthPasswordChangeRequired.into());
        }
        Ok(Self(user))
    }
}

impl FromRequestParts<AppState> for AdminUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let CurrentUser(user) = CurrentUser::from_request_parts(parts, state).await?;
        user.require_admin()?;
        Ok(Self(user))
    }
}

pub struct ApiJson<T>(pub T);

impl<T, S> FromRequest<S> for ApiJson<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(rejection) => Err(json_failure(&rejection).into()),
        }
    }
}

fn json_failure(rejection: &JsonRejection) -> ErrorCode {
    if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ErrorCode::RequestBodyTooLarge
    } else {
        ErrorCode::RequestMalformedJson
    }
}

pub struct ApiPath<T>(pub T);

impl<T, S> FromRequestParts<S> for ApiPath<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        Path::<T>::from_request_parts(parts, state)
            .await
            .map(|Path(value)| Self(value))
            .map_err(|_| ErrorCode::RequestInvalidPath.into())
    }
}

pub struct ApiQuery<T>(pub T);

impl<T, S> FromRequestParts<S> for ApiQuery<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|Query(value)| Self(value))
            .map_err(|_| ErrorCode::RequestInvalidQuery.into())
    }
}

pub struct ApiMultipart(pub Result<Multipart, Failure>);

impl<S> FromRequest<S> for ApiMultipart
where
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(Multipart::from_request(request, state).await.map_err(
            |_| Failure::new(ErrorCode::RequestInvalidMultipart),
        )))
    }
}
