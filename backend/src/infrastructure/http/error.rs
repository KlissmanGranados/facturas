use axum::Json;
use axum::extract::{Request, State};
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header::{ACCEPT_LANGUAGE, RETRY_AFTER};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::domain::error::{ErrorCategory, ErrorCode, ErrorParam, Failure};

use super::dto::{ErrorBodyDto, ErrorEnvelopeDto};
use super::state::AppState;

#[derive(Debug)]
pub struct ApiError(pub Failure);

impl From<Failure> for ApiError {
    fn from(failure: Failure) -> Self {
        Self(failure)
    }
}

impl From<ErrorCode> for ApiError {
    fn from(code: ErrorCode) -> Self {
        Self(Failure::new(code))
    }
}

pub fn status_of(category: ErrorCategory) -> StatusCode {
    match category {
        ErrorCategory::BadRequest => StatusCode::BAD_REQUEST,
        ErrorCategory::Unauthorized => StatusCode::UNAUTHORIZED,
        ErrorCategory::Forbidden => StatusCode::FORBIDDEN,
        ErrorCategory::NotFound => StatusCode::NOT_FOUND,
        ErrorCategory::Conflict => StatusCode::CONFLICT,
        ErrorCategory::Gone => StatusCode::GONE,
        ErrorCategory::Validation => StatusCode::UNPROCESSABLE_ENTITY,
        ErrorCategory::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        ErrorCategory::TooManyRequests => StatusCode::TOO_MANY_REQUESTS,
        ErrorCategory::ServiceUnavailable => StatusCode::SERVICE_UNAVAILABLE,
        ErrorCategory::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let failure = self.0;
        if failure.category() == ErrorCategory::Internal {
            tracing::error!(code = %failure.code, detail = ?failure.detail, "request failed");
        }
        let mut response = status_of(failure.category()).into_response();
        response.extensions_mut().insert(failure);
        response
    }
}

pub async fn route_not_found() -> ApiError {
    ErrorCode::RouteNotFound.into()
}

pub async fn localize_errors(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let language = state.catalog.resolve(
        request
            .headers()
            .get(ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    );
    let mut response = next.run(request).await;
    let failure = match response.extensions_mut().remove::<Failure>() {
        Some(failure) => failure,
        None if response.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            Failure::new(ErrorCode::RequestBodyTooLarge)
        }
        None => return response,
    };
    let envelope = ErrorEnvelopeDto {
        error: ErrorBodyDto {
            code: failure.code.as_str(),
            message: state
                .catalog
                .message(language, failure.code, &failure.params),
            params: failure
                .params
                .iter()
                .map(|(param, value)| (param.as_str(), value.clone()))
                .collect(),
        },
    };
    let mut rebuilt = (status_of(failure.category()), Json(envelope)).into_response();
    if let Some(seconds) = failure
        .param(ErrorParam::Seconds)
        .and_then(|value| HeaderValue::from_str(value).ok())
        .filter(|_| failure.code == ErrorCode::AuthRateLimited)
    {
        rebuilt.headers_mut().insert(RETRY_AFTER, seconds);
    }
    rebuilt
}
