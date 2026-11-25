use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::infrastructure::http::dto::{
    AccountPath, ResourcePath, WithholdingDto, WithholdingRequest,
};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, CurrentUser};
use crate::infrastructure::http::state::AppState;

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<Vec<WithholdingDto>>, ApiError> {
    let withholdings = state
        .services
        .withholdings
        .list(&actor, path.account_id)
        .await?;
    Ok(Json(
        withholdings.into_iter().map(WithholdingDto::from).collect(),
    ))
}

pub async fn create(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<WithholdingRequest>,
) -> Result<(StatusCode, Json<WithholdingDto>), ApiError> {
    let withholding = state
        .services
        .withholdings
        .create(&actor, path.account_id, &request.into())
        .await?;
    Ok((StatusCode::CREATED, Json(withholding.into())))
}

pub async fn update(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<WithholdingRequest>,
) -> Result<Json<WithholdingDto>, ApiError> {
    let withholding = state
        .services
        .withholdings
        .update(&actor, path.account_id, path.id, &request.into())
        .await?;
    Ok(Json(withholding.into()))
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .withholdings
        .delete(&actor, path.account_id, path.id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
