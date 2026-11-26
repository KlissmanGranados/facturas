use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::infrastructure::http::dto::{AccountPath, ResourcePath};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, ApiQuery, CurrentUser};
use crate::infrastructure::http::recurring_dto::{
    GeneratedRunDto, RecurringActiveRequest, RecurringAutoSendRequest, RecurringDto,
    RecurringQuery, RecurringRequest, RecurringRunDto,
};
use crate::infrastructure::http::state::AppState;

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiQuery(query): ApiQuery<RecurringQuery>,
) -> Result<Json<Vec<RecurringDto>>, ApiError> {
    let templates = state
        .services
        .recurring
        .list(&actor, path.account_id, query.client_id)
        .await?;
    Ok(Json(
        templates.into_iter().map(RecurringDto::from).collect(),
    ))
}

pub async fn get(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Json<RecurringDto>, ApiError> {
    let template = state
        .services
        .recurring
        .get(&actor, path.account_id, path.id)
        .await?;
    Ok(Json(template.into()))
}

pub async fn create(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<RecurringRequest>,
) -> Result<(StatusCode, Json<RecurringDto>), ApiError> {
    let template = state
        .services
        .recurring
        .create(&actor, path.account_id, request.into())
        .await?;
    Ok((StatusCode::CREATED, Json(template.into())))
}

pub async fn update(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<RecurringRequest>,
) -> Result<Json<RecurringDto>, ApiError> {
    let template = state
        .services
        .recurring
        .update(&actor, path.account_id, path.id, request.into())
        .await?;
    Ok(Json(template.into()))
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .recurring
        .delete(&actor, path.account_id, path.id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn set_active(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<RecurringActiveRequest>,
) -> Result<Json<RecurringDto>, ApiError> {
    let template = state
        .services
        .recurring
        .set_active(&actor, path.account_id, path.id, request.active)
        .await?;
    Ok(Json(template.into()))
}

pub async fn set_auto_send(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<RecurringAutoSendRequest>,
) -> Result<Json<RecurringDto>, ApiError> {
    let template = state
        .services
        .recurring
        .set_auto_send(&actor, path.account_id, path.id, request.auto_send)
        .await?;
    Ok(Json(template.into()))
}

pub async fn runs(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Json<Vec<RecurringRunDto>>, ApiError> {
    let runs = state
        .services
        .recurring
        .list_runs(&actor, path.account_id, path.id)
        .await?;
    Ok(Json(runs.into_iter().map(RecurringRunDto::from).collect()))
}

pub async fn generate(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<(StatusCode, Json<GeneratedRunDto>), ApiError> {
    let generated = state
        .services
        .recurring_generator
        .generate_now(&actor, path.account_id, path.id)
        .await?;
    Ok((StatusCode::CREATED, Json(generated.into())))
}
