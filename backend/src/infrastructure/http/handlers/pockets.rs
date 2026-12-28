use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;

use crate::infrastructure::http::dto::{AccountPath, ResourcePath};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{
    ApiJson, ApiMultipart, ApiPath, ApiQuery, CurrentUser,
};
use crate::infrastructure::http::pocket_dto::{
    PocketAttachmentDto, PocketAttachmentPath, PocketDto, PocketMovementDto, PocketMovementPath,
    PocketMovementQuery, PocketMovementRequest, PocketRequest,
};
use crate::infrastructure::http::state::AppState;
use crate::infrastructure::http::upload::MultipartUpload;

use super::attachments::file_response;

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<Vec<PocketDto>>, ApiError> {
    let pockets = state.services.pockets.list(&actor, path.account_id).await?;
    Ok(Json(pockets.into_iter().map(PocketDto::from).collect()))
}

pub async fn get(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Json<PocketDto>, ApiError> {
    let pocket = state
        .services
        .pockets
        .get(&actor, path.account_id, path.id)
        .await?;
    Ok(Json(pocket.into()))
}

pub async fn create(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<PocketRequest>,
) -> Result<(StatusCode, Json<PocketDto>), ApiError> {
    let pocket = state
        .services
        .pockets
        .create(&actor, path.account_id, &request.into())
        .await?;
    Ok((StatusCode::CREATED, Json(pocket.into())))
}

pub async fn update(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<PocketRequest>,
) -> Result<Json<PocketDto>, ApiError> {
    let pocket = state
        .services
        .pockets
        .update(&actor, path.account_id, path.id, &request.into())
        .await?;
    Ok(Json(pocket.into()))
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .pockets
        .delete(&actor, path.account_id, path.id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_movements(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiQuery(query): ApiQuery<PocketMovementQuery>,
) -> Result<Json<Vec<PocketMovementDto>>, ApiError> {
    let movements = state
        .services
        .pockets
        .list_movements(&actor, path.account_id, path.id, query.limit, query.offset)
        .await?;
    Ok(Json(
        movements.into_iter().map(PocketMovementDto::from).collect(),
    ))
}

pub async fn create_movement(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<PocketMovementRequest>,
) -> Result<(StatusCode, Json<PocketMovementDto>), ApiError> {
    let movement = state
        .services
        .pockets
        .create_movement(&actor, path.account_id, path.id, &request.into())
        .await?;
    Ok((StatusCode::CREATED, Json(movement.into())))
}

pub async fn update_movement(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<PocketMovementPath>,
    ApiJson(request): ApiJson<PocketMovementRequest>,
) -> Result<Json<PocketMovementDto>, ApiError> {
    let movement = state
        .services
        .pockets
        .update_movement(
            &actor,
            path.account_id,
            path.id,
            path.movement_id,
            &request.into(),
        )
        .await?;
    Ok(Json(movement.into()))
}

pub async fn delete_movement(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<PocketMovementPath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .pockets
        .delete_movement(&actor, path.account_id, path.id, path.movement_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_attachments(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<PocketMovementPath>,
) -> Result<Json<Vec<PocketAttachmentDto>>, ApiError> {
    let attachments = state
        .services
        .pocket_attachments
        .list(&actor, path.account_id, (path.id, path.movement_id))
        .await?;
    Ok(Json(attachments.into_iter().map(Into::into).collect()))
}

pub async fn upload_attachments(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<PocketMovementPath>,
    ApiMultipart(multipart): ApiMultipart,
) -> Result<(StatusCode, Json<Vec<PocketAttachmentDto>>), ApiError> {
    let mut source = MultipartUpload::new(multipart, state.max_upload_bytes);
    let attachments = state
        .services
        .pocket_attachments
        .upload(
            &actor,
            path.account_id,
            (path.id, path.movement_id),
            &mut source,
        )
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(attachments.into_iter().map(Into::into).collect()),
    ))
}

pub async fn download_attachment(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<PocketAttachmentPath>,
) -> Result<Response, ApiError> {
    let (attachment, bytes) = state
        .services
        .pocket_attachments
        .download(
            &actor,
            path.account_id,
            (path.id, path.movement_id),
            path.attachment_id,
        )
        .await?;
    file_response(&attachment.file_name, &attachment.content_type, bytes)
}

pub async fn delete_attachment(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<PocketAttachmentPath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .pocket_attachments
        .delete(
            &actor,
            path.account_id,
            (path.id, path.movement_id),
            path.attachment_id,
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
