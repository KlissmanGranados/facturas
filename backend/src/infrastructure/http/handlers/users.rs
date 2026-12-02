use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::infrastructure::http::dto::{
    ChangePasswordRequest, CreateUserRequest, ResetPasswordRequest, UserAdminRequest, UserDto,
    UserPath, UserStatusRequest,
};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{
    AdminUser, ApiJson, ApiPath, BearerToken, SessionUser,
};
use crate::infrastructure::http::state::AppState;

pub async fn list(
    State(state): State<AppState>,
    AdminUser(actor): AdminUser,
) -> Result<Json<Vec<UserDto>>, ApiError> {
    let users = state.services.users.list(&actor).await?;
    Ok(Json(users.into_iter().map(UserDto::from).collect()))
}

pub async fn create(
    State(state): State<AppState>,
    AdminUser(actor): AdminUser,
    ApiJson(request): ApiJson<CreateUserRequest>,
) -> Result<(StatusCode, Json<UserDto>), ApiError> {
    let user = state.services.users.create(&actor, &request.into()).await?;
    Ok((StatusCode::CREATED, Json(user.into())))
}

pub async fn set_status(
    State(state): State<AppState>,
    AdminUser(actor): AdminUser,
    ApiPath(path): ApiPath<UserPath>,
    ApiJson(request): ApiJson<UserStatusRequest>,
) -> Result<Json<UserDto>, ApiError> {
    let user = state
        .services
        .users
        .set_disabled(&actor, path.id, request.disabled)
        .await?;
    Ok(Json(user.into()))
}

pub async fn reset_password(
    State(state): State<AppState>,
    AdminUser(actor): AdminUser,
    ApiPath(path): ApiPath<UserPath>,
    ApiJson(request): ApiJson<ResetPasswordRequest>,
) -> Result<Json<UserDto>, ApiError> {
    let user = state
        .services
        .users
        .reset_password(&actor, path.id, &request.password)
        .await?;
    Ok(Json(user.into()))
}

pub async fn set_admin(
    State(state): State<AppState>,
    AdminUser(actor): AdminUser,
    ApiPath(path): ApiPath<UserPath>,
    ApiJson(request): ApiJson<UserAdminRequest>,
) -> Result<Json<UserDto>, ApiError> {
    let user = state
        .services
        .users
        .set_admin_granted(&actor, path.id, request.granted)
        .await?;
    Ok(Json(user.into()))
}

/// Reachable while a password change is pending: it is how the flag clears.
pub async fn change_own_password(
    State(state): State<AppState>,
    SessionUser(actor): SessionUser,
    BearerToken(token): BearerToken,
    ApiJson(request): ApiJson<ChangePasswordRequest>,
) -> Result<Json<UserDto>, ApiError> {
    let session_id = state.services.auth.session_id_of(&token)?;
    let user = state
        .services
        .users
        .change_own_password(
            &actor,
            session_id,
            &request.current_password,
            &request.new_password,
        )
        .await?;
    Ok(Json(user.into()))
}
