use axum::Json;
use axum::extract::State;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::domain::attachment::DEFAULT_CONTENT_TYPE;
use crate::domain::error::Failure;
use crate::infrastructure::http::dto::{AttachmentDto, AttachmentPath, ResourcePath};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiMultipart, ApiPath, CurrentUser};
use crate::infrastructure::http::headers::content_disposition;
use crate::infrastructure::http::state::AppState;
use crate::infrastructure::http::upload::MultipartUpload;

const NOSNIFF: &str = "nosniff";

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Json<Vec<AttachmentDto>>, ApiError> {
    let attachments = state
        .services
        .attachments
        .list(&actor, path.account_id, path.id)
        .await?;
    Ok(Json(
        attachments.into_iter().map(AttachmentDto::from).collect(),
    ))
}

pub async fn upload(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiMultipart(multipart): ApiMultipart,
) -> Result<(StatusCode, Json<Vec<AttachmentDto>>), ApiError> {
    let mut source = MultipartUpload::new(multipart, state.max_upload_bytes);
    let attachments = state
        .services
        .attachments
        .upload(&actor, path.account_id, path.id, &mut source)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(attachments.into_iter().map(AttachmentDto::from).collect()),
    ))
}

pub async fn download(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AttachmentPath>,
) -> Result<Response, ApiError> {
    let download = state
        .services
        .attachments
        .download(&actor, path.account_id, path.id, path.attachment_id)
        .await?;
    let content_type = HeaderValue::from_str(&download.attachment.content_type)
        .unwrap_or(HeaderValue::from_static(DEFAULT_CONTENT_TYPE));
    let disposition = HeaderValue::from_str(&content_disposition(&download.attachment.file_name))
        .map_err(Failure::internal)?;
    Ok((
        [
            (CONTENT_TYPE, content_type),
            (CONTENT_DISPOSITION, disposition),
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static(NOSNIFF)),
        ],
        download.bytes,
    )
        .into_response())
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AttachmentPath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .attachments
        .delete(&actor, path.account_id, path.id, path.attachment_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
