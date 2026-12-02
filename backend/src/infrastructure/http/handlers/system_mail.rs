use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::infrastructure::http::dto::{SystemMailDto, SystemMailRequest, SystemMailTestRequest};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{AdminUser, ApiJson};
use crate::infrastructure::http::state::AppState;

pub async fn get_settings(
    State(state): State<AppState>,
    AdminUser(_actor): AdminUser,
) -> Result<Json<SystemMailDto>, ApiError> {
    let row = state.services.system_mail.get().await?;
    Ok(Json(row.into()))
}

pub async fn save_settings(
    State(state): State<AppState>,
    AdminUser(actor): AdminUser,
    ApiJson(request): ApiJson<SystemMailRequest>,
) -> Result<Json<SystemMailDto>, ApiError> {
    let saved = state
        .services
        .system_mail
        .update(&actor, &request.into())
        .await?;
    Ok(Json(Some(saved).into()))
}

pub async fn test(
    State(state): State<AppState>,
    AdminUser(actor): AdminUser,
    ApiJson(request): ApiJson<SystemMailTestRequest>,
) -> Result<StatusCode, ApiError> {
    let submitted = request.settings.map(Into::into);
    state
        .services
        .system_mail
        .send_test(&actor, &request.to, submitted.as_ref())
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
