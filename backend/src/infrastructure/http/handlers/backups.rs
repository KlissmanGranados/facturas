use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::Utc;
use tokio::io::AsyncReadExt;

use crate::domain::error::{ErrorCode, Failure};
use crate::infrastructure::http::dto::{
    BackupDto, BackupPath, BackupSettingsDto, BackupSettingsRequest,
};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, CurrentUser};
use crate::infrastructure::http::headers::content_disposition;
use crate::infrastructure::http::state::AppState;

const GZIP: &str = "application/gzip";
const NOSNIFF: &str = "nosniff";
const NO_STORE: &str = "no-store";
const DOWNLOAD_CHUNK_BYTES: usize = 64 * 1024;

pub async fn get_settings(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
) -> Result<Json<BackupSettingsDto>, ApiError> {
    let settings = state.services.backups.get_settings(&actor).await?;
    Ok(Json(settings.into()))
}

pub async fn save_settings(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiJson(request): ApiJson<BackupSettingsRequest>,
) -> Result<Json<BackupSettingsDto>, ApiError> {
    let settings = state
        .services
        .backups
        .update_settings(&actor, &request.into(), Utc::now())
        .await?;
    Ok(Json(settings.into()))
}

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
) -> Result<Json<Vec<BackupDto>>, ApiError> {
    let backups = state.services.backups.list(&actor).await?;
    Ok(Json(backups.into_iter().map(BackupDto::from).collect()))
}

/// Queues a manual backup and answers at once.
pub async fn trigger(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
) -> Result<(StatusCode, Json<BackupDto>), ApiError> {
    let backup = state.services.backups.trigger_manual(&actor).await?;
    Ok((StatusCode::ACCEPTED, Json(backup.into())))
}

/// The finished archive, streamed from disk in fixed-size chunks.
pub async fn download(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<BackupPath>,
) -> Result<Response, ApiError> {
    let (backup, file) = state.services.backups.download(&actor, path.id).await?;
    let file_name = backup
        .file_name
        .ok_or(Failure::new(ErrorCode::BackupNotFound))?;
    let size = file.metadata().await.map_err(Failure::internal)?.len();
    let disposition =
        HeaderValue::from_str(&content_disposition(&file_name)).map_err(Failure::internal)?;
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
            (CONTENT_TYPE, HeaderValue::from_static(GZIP)),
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
    ApiPath(path): ApiPath<BackupPath>,
) -> Result<StatusCode, ApiError> {
    state.services.backups.delete(&actor, path.id).await?;
    Ok(StatusCode::NO_CONTENT)
}
