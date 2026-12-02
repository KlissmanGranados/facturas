use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::domain::user::UserInput;
use crate::infrastructure::http::dto::{SetupAdminRequest, SetupStatusDto, UserDto};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ClientInfo};
use crate::infrastructure::http::state::AppState;

pub async fn status(State(state): State<AppState>) -> Result<Json<SetupStatusDto>, ApiError> {
    let needs_setup = state.services.setup.needs_setup().await?;
    Ok(Json(SetupStatusDto { needs_setup }))
}

/// Creates the first admin; the web app signs it in afterwards with the
/// regular login.
pub async fn create_admin(
    State(state): State<AppState>,
    ClientInfo(client): ClientInfo,
    ApiJson(request): ApiJson<SetupAdminRequest>,
) -> Result<(StatusCode, Json<UserDto>), ApiError> {
    let input = UserInput {
        username: request.username,
        display_name: request.display_name,
        password: request.password,
        ..UserInput::default()
    };
    let user = state
        .services
        .setup
        .create_admin(client.ip.as_deref(), &request.token, &input)
        .await?;
    Ok((StatusCode::CREATED, Json(user.into())))
}
