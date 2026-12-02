use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::infrastructure::http::dto::{
    AccountDto, AccountPath, AccountReaderPath, GrantDto, GrantLevelRequest, GrantRequest,
    ReaderPath,
};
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

/// `/me/grants`: the actor's own account.
pub async fn grants(
    state: State<AppState>,
    actor: CurrentUser,
) -> Result<Json<Vec<GrantDto>>, ApiError> {
    let account_id = actor.0.id;
    list_grants(state, actor, account_id).await
}

pub async fn grant(
    state: State<AppState>,
    actor: CurrentUser,
    request: ApiJson<GrantRequest>,
) -> Result<(StatusCode, Json<GrantDto>), ApiError> {
    let account_id = actor.0.id;
    create_grant(state, actor, account_id, request).await
}

pub async fn set_my_level(
    state: State<AppState>,
    actor: CurrentUser,
    ApiPath(path): ApiPath<ReaderPath>,
    request: ApiJson<GrantLevelRequest>,
) -> Result<Json<GrantDto>, ApiError> {
    let account_id = actor.0.id;
    change_level(state, actor, account_id, path.reader_id, request).await
}

pub async fn revoke_mine(
    state: State<AppState>,
    actor: CurrentUser,
    ApiPath(path): ApiPath<ReaderPath>,
) -> Result<StatusCode, ApiError> {
    let account_id = actor.0.id;
    revoke_grant(state, actor, account_id, path.reader_id).await
}

/// `/accounts/{account_id}/grants`: any account the actor may write to.
pub async fn account_grants(
    state: State<AppState>,
    actor: CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<Vec<GrantDto>>, ApiError> {
    list_grants(state, actor, path.account_id).await
}

pub async fn account_grant(
    state: State<AppState>,
    actor: CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    request: ApiJson<GrantRequest>,
) -> Result<(StatusCode, Json<GrantDto>), ApiError> {
    create_grant(state, actor, path.account_id, request).await
}

pub async fn set_level(
    state: State<AppState>,
    actor: CurrentUser,
    ApiPath(path): ApiPath<AccountReaderPath>,
    request: ApiJson<GrantLevelRequest>,
) -> Result<Json<GrantDto>, ApiError> {
    change_level(state, actor, path.account_id, path.reader_id, request).await
}

pub async fn revoke(
    state: State<AppState>,
    actor: CurrentUser,
    ApiPath(path): ApiPath<AccountReaderPath>,
) -> Result<StatusCode, ApiError> {
    revoke_grant(state, actor, path.account_id, path.reader_id).await
}

async fn list_grants(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    account_id: i64,
) -> Result<Json<Vec<GrantDto>>, ApiError> {
    let grants = state.services.grants.readers(&actor, account_id).await?;
    Ok(Json(grants.into_iter().map(GrantDto::from).collect()))
}

async fn create_grant(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    account_id: i64,
    ApiJson(request): ApiJson<GrantRequest>,
) -> Result<(StatusCode, Json<GrantDto>), ApiError> {
    let grant = state
        .services
        .grants
        .grant(
            &actor,
            account_id,
            &request.username,
            request.level.as_deref(),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(grant.into())))
}

async fn change_level(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    account_id: i64,
    reader_id: i64,
    ApiJson(request): ApiJson<GrantLevelRequest>,
) -> Result<Json<GrantDto>, ApiError> {
    let grant = state
        .services
        .grants
        .set_level(&actor, account_id, reader_id, &request.level)
        .await?;
    Ok(Json(grant.into()))
}

async fn revoke_grant(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    account_id: i64,
    reader_id: i64,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .grants
        .revoke(&actor, account_id, reader_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
