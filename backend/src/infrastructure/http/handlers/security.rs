use axum::Json;
use axum::extract::State;

use crate::infrastructure::http::dto::{
    CodeRequest, DisableMfaRequest, EnableMfaRequest, MfaSetupDto, RecoveryNoticeDto,
    SetEmailRequest, UserDto,
};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, BearerToken, CurrentUser};
use crate::infrastructure::http::state::AppState;

pub async fn set_email(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiJson(request): ApiJson<SetEmailRequest>,
) -> Result<Json<UserDto>, ApiError> {
    let user = state.services.mfa.set_email(&actor, &request.email).await?;
    Ok(Json(user.into()))
}

pub async fn verify_email(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiJson(request): ApiJson<CodeRequest>,
) -> Result<Json<UserDto>, ApiError> {
    let user = state
        .services
        .mfa
        .verify_email(&actor, &request.code)
        .await?;
    Ok(Json(user.into()))
}

pub async fn setup(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
) -> Result<Json<MfaSetupDto>, ApiError> {
    let setup = state.services.mfa.setup(&actor).await?;
    Ok(Json(setup.into()))
}

pub async fn enable(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiJson(request): ApiJson<EnableMfaRequest>,
) -> Result<Json<UserDto>, ApiError> {
    let user = state
        .services
        .mfa
        .enable(&actor, &request.password, &request.code)
        .await?;
    Ok(Json(user.into()))
}

pub async fn disable(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    BearerToken(token): BearerToken,
    ApiJson(request): ApiJson<DisableMfaRequest>,
) -> Result<Json<UserDto>, ApiError> {
    let session_id = state.services.auth.session_id_of(&token)?;
    let user = state
        .services
        .mfa
        .disable(&actor, session_id, &request.password, &request.email_code)
        .await?;
    Ok(Json(user.into()))
}

pub async fn disable_email(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
) -> Result<Json<RecoveryNoticeDto>, ApiError> {
    let notice = state.services.mfa.send_disable_code(&actor).await?;
    Ok(Json(notice.into()))
}
