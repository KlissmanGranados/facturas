use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use tokio::io::AsyncReadExt;

use crate::domain::error::Failure;
use crate::infrastructure::export::archive;
use crate::infrastructure::http::dto::{
    AccountPath, ExportDto, InvoiceExportRequest, ResourcePath,
};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, CurrentUser};
use crate::infrastructure::http::headers::content_disposition;
use crate::infrastructure::http::state::AppState;

const NOSNIFF: &str = "nosniff";
const NO_STORE: &str = "no-store";
const DOWNLOAD_CHUNK_BYTES: usize = 64 * 1024;

/// Queues the selected invoices for a ZIP export and answers at once.
pub async fn request(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<InvoiceExportRequest>,
) -> Result<(StatusCode, Json<ExportDto>), ApiError> {
    let export = state
        .services
        .exports
        .request(
            &actor,
            path.account_id,
            &request.invoice_ids,
            request.direction,
            request.local_timestamp.as_deref(),
        )
        .await?;
    Ok((StatusCode::ACCEPTED, Json(export.into())))
}

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<Vec<ExportDto>>, ApiError> {
    let exports = state.services.exports.list(&actor, path.account_id).await?;
    Ok(Json(exports.into_iter().map(ExportDto::from).collect()))
}

pub async fn get(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Json<ExportDto>, ApiError> {
    let export = state
        .services
        .exports
        .get(&actor, path.account_id, path.id)
        .await?;
    Ok(Json(export.into()))
}

/// The finished archive, streamed from disk in fixed-size chunks.
pub async fn download(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Response, ApiError> {
    let export = state
        .services
        .exports
        .download(&actor, path.account_id, path.id)
        .await?;
    let (file, size) = state.exports.open(export.id, export.attempts).await?;
    let disposition = HeaderValue::from_str(&content_disposition(&export.file_name))
        .map_err(Failure::internal)?;
    let chunks = futures_util::stream::try_unfold(file, |mut file| async move {
        let mut buffer = vec![0u8; DOWNLOAD_CHUNK_BYTES];
        let read = file.read(&mut buffer).await?;
        if read == 0 {
            return Ok::<_, std::io::Error>(None);
        }
        buffer.truncate(read);
        Ok(Some((Bytes::from(buffer), file)))
    });
    Ok((
        [
            (
                CONTENT_TYPE,
                HeaderValue::from_static(archive::CONTENT_TYPE),
            ),
            (CONTENT_DISPOSITION, disposition),
            (CONTENT_LENGTH, HeaderValue::from(size)),
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static(NOSNIFF)),
            (CACHE_CONTROL, HeaderValue::from_static(NO_STORE)),
        ],
        Body::from_stream(chunks),
    )
        .into_response())
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .exports
        .delete(&actor, path.account_id, path.id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
