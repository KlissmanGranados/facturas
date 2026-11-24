use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::infrastructure::http::dto::{CreateUserRequest, UserDto};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, CurrentUser};
use crate::infrastructure::http::state::AppState;

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
) -> Result<Json<Vec<UserDto>>, ApiError> {
    let users = state.services.users.list(&actor).await?;
    Ok(Json(users.into_iter().map(UserDto::from).collect()))
}

pub async fn create(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiJson(request): ApiJson<CreateUserRequest>,
) -> Result<(StatusCode, Json<UserDto>), ApiError> {
    let user = state.services.users.create(&actor, &request.into()).await?;
    Ok((StatusCode::CREATED, Json(user.into())))
}
