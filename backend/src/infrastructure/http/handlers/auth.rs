use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::header::{COOKIE, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{AppendHeaders, IntoResponse, Response};

use crate::application::auth::Session;
use crate::domain::error::{ErrorCode, Failure};
use crate::infrastructure::http::dto::{LoginRequest, LoginResponse, RefreshRequest, UserDto};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, BearerToken, ClientInfo, CurrentUser};
use crate::infrastructure::http::headers::{REFRESH_COOKIE, read_cookie, refresh_cookie};
use crate::infrastructure::http::routes::AUTH_COOKIE_PATH;
use crate::infrastructure::http::state::AppState;

fn cookie_header(value: String) -> Result<HeaderValue, ApiError> {
    HeaderValue::from_str(&value).map_err(|error| Failure::internal(error).into())
}

fn session_response(state: &AppState, session: Session) -> Result<Response, ApiError> {
    let max_age = (session.session_expires_at - chrono::Utc::now())
        .num_seconds()
        .max(0);
    let cookie = cookie_header(refresh_cookie(
        &session.refresh_token,
        max_age,
        state.refresh_cookie_secure,
        AUTH_COOKIE_PATH,
    ))?;
    Ok((
        AppendHeaders([(SET_COOKIE, cookie)]),
        Json(LoginResponse::from(session)),
    )
        .into_response())
}

pub async fn login(
    State(state): State<AppState>,
    ClientInfo(client): ClientInfo,
    ApiJson(request): ApiJson<LoginRequest>,
) -> Result<Response, ApiError> {
    let session = state
        .services
        .auth
        .login(&request.username, &request.password, &client)
        .await?;
    session_response(&state, session)
}

fn presented_refresh_token(headers: &HeaderMap, body: &Bytes) -> Result<Option<String>, ApiError> {
    if !body.iter().all(u8::is_ascii_whitespace) {
        let request: RefreshRequest = serde_json::from_slice(body)
            .map_err(|_| ApiError::from(ErrorCode::RequestMalformedJson))?;
        if let Some(token) = request
            .refresh_token
            .filter(|token| !token.trim().is_empty())
        {
            return Ok(Some(token));
        }
    }
    Ok(headers
        .get(COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|header| read_cookie(header, REFRESH_COOKIE))
        .map(str::to_string))
}

pub async fn refresh(
    State(state): State<AppState>,
    BearerToken(token): BearerToken,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    let refresh_token = presented_refresh_token(&headers, &body)?;
    let session = state
        .services
        .auth
        .refresh(&token, refresh_token.as_deref())
        .await?;
    session_response(&state, session)
}

pub async fn logout(
    State(state): State<AppState>,
    BearerToken(token): BearerToken,
) -> Result<Response, ApiError> {
    state.services.auth.logout(&token).await?;
    let cookie = cookie_header(refresh_cookie(
        "",
        0,
        state.refresh_cookie_secure,
        AUTH_COOKIE_PATH,
    ))?;
    Ok((
        StatusCode::NO_CONTENT,
        AppendHeaders([(SET_COOKIE, cookie)]),
    )
        .into_response())
}

pub async fn me(CurrentUser(user): CurrentUser) -> Json<UserDto> {
    Json(user.into())
}
