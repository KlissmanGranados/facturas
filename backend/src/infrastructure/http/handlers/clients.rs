use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::infrastructure::http::dto::{AccountPath, ClientDto, ClientRequest, ResourcePath};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, CurrentUser};
use crate::infrastructure::http::state::AppState;

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<Vec<ClientDto>>, ApiError> {
    let clients = state.services.clients.list(&actor, path.account_id).await?;
    Ok(Json(clients.into_iter().map(ClientDto::from).collect()))
}

pub async fn create(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<ClientRequest>,
) -> Result<(StatusCode, Json<ClientDto>), ApiError> {
    let client = state
        .services
        .clients
        .create(&actor, path.account_id, &request.into())
        .await?;
    Ok((StatusCode::CREATED, Json(client.into())))
}

pub async fn update(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<ClientRequest>,
) -> Result<Json<ClientDto>, ApiError> {
    let client = state
        .services
        .clients
        .update(&actor, path.account_id, path.id, &request.into())
        .await?;
    Ok(Json(client.into()))
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .clients
        .delete(&actor, path.account_id, path.id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
