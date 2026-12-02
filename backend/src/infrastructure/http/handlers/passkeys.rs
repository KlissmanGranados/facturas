use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use uuid::Uuid;

use crate::domain::error::ErrorCode;
use crate::infrastructure::http::dto::{
    FinishPasskeyRequest, PasskeyDto, PasskeyLoginDto, PasskeyLoginFinishRequest, PasskeyPath,
    PasskeyRegistrationDto, StartPasskeyRequest,
};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, ClientInfo, CurrentUser};
use crate::infrastructure::http::handlers::auth::session_response;
use crate::infrastructure::http::state::AppState;

pub async fn start_registration(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiJson(request): ApiJson<StartPasskeyRequest>,
) -> Result<Json<PasskeyRegistrationDto>, ApiError> {
    let offer = state
        .services
        .passkeys
        .start_registration(&actor, &request.password)
        .await?;
    Ok(Json(offer.into()))
}

pub async fn finish_registration(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiJson(request): ApiJson<FinishPasskeyRequest>,
) -> Result<(StatusCode, Json<PasskeyDto>), ApiError> {
    let challenge_id = Uuid::parse_str(request.challenge_id.trim())
        .map_err(|_| ApiError::from(ErrorCode::PasskeyChallengeInvalid))?;
    let passkey = state
        .services
        .passkeys
        .finish_registration(&actor, challenge_id, &request.name, &request.credential)
        .await?;
    Ok((StatusCode::CREATED, Json(passkey.into())))
}

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
) -> Result<Json<Vec<PasskeyDto>>, ApiError> {
    let passkeys = state.services.passkeys.list(&actor).await?;
    Ok(Json(passkeys.into_iter().map(Into::into).collect()))
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<PasskeyPath>,
) -> Result<StatusCode, ApiError> {
    state.services.passkeys.delete(&actor, path.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn start_login(
    State(state): State<AppState>,
    ClientInfo(client): ClientInfo,
) -> Result<Json<PasskeyLoginDto>, ApiError> {
    let offer = state.services.passkeys.start_login(&client).await?;
    Ok(Json(offer.into()))
}

pub async fn finish_login(
    State(state): State<AppState>,
    ClientInfo(client): ClientInfo,
    ApiJson(request): ApiJson<PasskeyLoginFinishRequest>,
) -> Result<Response, ApiError> {
    let challenge_id = Uuid::parse_str(request.challenge_id.trim())
        .map_err(|_| ApiError::from(ErrorCode::PasskeyChallengeInvalid))?;
    let session = state
        .services
        .passkeys
        .finish_login(challenge_id, &request.credential, &client)
        .await?;
    session_response(&state, session)
}
