use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::infrastructure::http::dto::{AccountPath, ResourcePath, TaxDto, TaxRequest};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, CurrentUser};
use crate::infrastructure::http::state::AppState;

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<Vec<TaxDto>>, ApiError> {
    let taxes = state.services.taxes.list(&actor, path.account_id).await?;
    Ok(Json(taxes.into_iter().map(TaxDto::from).collect()))
}

pub async fn create(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<TaxRequest>,
) -> Result<(StatusCode, Json<TaxDto>), ApiError> {
    let tax = state
        .services
        .taxes
        .create(&actor, path.account_id, &request.into())
        .await?;
    Ok((StatusCode::CREATED, Json(tax.into())))
}

pub async fn update(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<TaxRequest>,
) -> Result<Json<TaxDto>, ApiError> {
    let tax = state
        .services
        .taxes
        .update(&actor, path.account_id, path.id, &request.into())
        .await?;
    Ok(Json(tax.into()))
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .taxes
        .delete(&actor, path.account_id, path.id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
