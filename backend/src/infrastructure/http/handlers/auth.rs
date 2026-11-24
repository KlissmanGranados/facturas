use axum::Json;
use axum::extract::State;

use crate::infrastructure::http::dto::{LoginRequest, LoginResponse, UserDto};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, CurrentUser};
use crate::infrastructure::http::state::AppState;

pub async fn login(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<LoginRequest>,
) -> Result<Json<LoginResponse>, ApiError> {
    let session = state
        .services
        .auth
        .login(&request.username, &request.password)
        .await?;
    Ok(Json(session.into()))
}

pub async fn me(CurrentUser(user): CurrentUser) -> Json<UserDto> {
    Json(user.into())
}
