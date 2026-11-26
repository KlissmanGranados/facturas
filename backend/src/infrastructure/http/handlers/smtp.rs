use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::application::smtp::TestEmailRequest;

use crate::infrastructure::http::dto::{AccountPath, SmtpDto, SmtpTestDto};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, CurrentUser};
use crate::infrastructure::http::state::AppState;

pub async fn get(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<SmtpDto>, ApiError> {
    let smtp = state.services.smtp.get(&actor, path.account_id).await?;
    Ok(Json(smtp.into()))
}

pub async fn save(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<SmtpDto>,
) -> Result<Json<SmtpDto>, ApiError> {
    let smtp = state
        .services
        .smtp
        .save(&actor, path.account_id, &request.into())
        .await?;
    Ok(Json(smtp.into()))
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<StatusCode, ApiError> {
    state.services.smtp.delete(&actor, path.account_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn test(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<SmtpTestDto>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .smtp
        .send_test(
            &actor,
            path.account_id,
            &TestEmailRequest {
                to: request.to.as_deref(),
                subject: request.subject.as_deref(),
                body: request.body.as_deref(),
            },
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
