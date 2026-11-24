use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::infrastructure::http::dto::{AccountDto, GrantDto, GrantRequest, ReaderPath};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, CurrentUser};
use crate::infrastructure::http::state::AppState;

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
) -> Result<Json<Vec<AccountDto>>, ApiError> {
    let accounts = state.services.grants.accounts(&actor).await?;
    Ok(Json(accounts.into_iter().map(AccountDto::from).collect()))
}

pub async fn grants(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
) -> Result<Json<Vec<GrantDto>>, ApiError> {
    let grants = state.services.grants.readers(&actor).await?;
    Ok(Json(grants.into_iter().map(GrantDto::from).collect()))
}

pub async fn grant(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiJson(request): ApiJson<GrantRequest>,
) -> Result<(StatusCode, Json<GrantDto>), ApiError> {
    let grant = state
        .services
        .grants
        .grant(&actor, &request.username)
        .await?;
    Ok((StatusCode::CREATED, Json(grant.into())))
}

pub async fn revoke(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ReaderPath>,
) -> Result<StatusCode, ApiError> {
    state.services.grants.revoke(&actor, path.reader_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
