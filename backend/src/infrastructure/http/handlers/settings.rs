use axum::Json;
use axum::extract::State;

use crate::infrastructure::http::dto::{AccountPath, SettingsDto};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, CurrentUser};
use crate::infrastructure::http::state::AppState;

pub async fn get(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<SettingsDto>, ApiError> {
    let settings = state.services.settings.get(&actor, path.account_id).await?;
    Ok(Json(settings.into()))
}

pub async fn save(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<SettingsDto>,
) -> Result<Json<SettingsDto>, ApiError> {
    let settings = state
        .services
        .settings
        .save(&actor, path.account_id, &request.into())
        .await?;
    Ok(Json(settings.into()))
}
