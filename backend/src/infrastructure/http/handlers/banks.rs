use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use crate::application::ports::UploadSource;
use crate::application::statement_imports::ImportOutcome;
use crate::domain::error::{ErrorCode, Failure};
use crate::domain::statement::StatementFormat;
use crate::infrastructure::http::bank_dto::{
    BankAccountDto, BankAccountRequest, BankLinkRequest, BankLinksDto, BankMovementDto,
    ImportPreviewDto, ImportQuery, MovementQuery, MovementStatusRequest, StatementImportDto,
};
use crate::infrastructure::http::dto::{AccountPath, BankLinkPath, ResourcePath};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{
    ApiJson, ApiMultipart, ApiPath, ApiQuery, CurrentUser,
};
use crate::infrastructure::http::state::AppState;
use crate::infrastructure::http::upload::MultipartUpload;

pub async fn list_accounts(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<Vec<BankAccountDto>>, ApiError> {
    let accounts = state
        .services
        .bank_accounts
        .list(&actor, path.account_id)
        .await?;
    Ok(Json(
        accounts.into_iter().map(BankAccountDto::from).collect(),
    ))
}

pub async fn get_account(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Json<BankAccountDto>, ApiError> {
    let account = state
        .services
        .bank_accounts
        .get(&actor, path.account_id, path.id)
        .await?;
    Ok(Json(account.into()))
}

pub async fn create_account(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<BankAccountRequest>,
) -> Result<(StatusCode, Json<BankAccountDto>), ApiError> {
    let account = state
        .services
        .bank_accounts
        .create(&actor, path.account_id, &request.into())
        .await?;
    Ok((StatusCode::CREATED, Json(account.into())))
}

pub async fn update_account(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<BankAccountRequest>,
) -> Result<Json<BankAccountDto>, ApiError> {
    let account = state
        .services
        .bank_accounts
        .update(&actor, path.account_id, path.id, &request.into())
        .await?;
    Ok(Json(account.into()))
}

pub async fn delete_account(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .bank_accounts
        .delete(&actor, path.account_id, path.id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_statements(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Json<Vec<StatementImportDto>>, ApiError> {
    let imports = state
        .services
        .statement_imports
        .list(&actor, path.account_id, path.id)
        .await?;
    Ok(Json(
        imports.into_iter().map(StatementImportDto::from).collect(),
    ))
}

/// Imports the file of the multipart `file` field (201 with the import), or
/// with `?dry_run=true` previews it without writing anything (200).
pub async fn import_statement(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiQuery(query): ApiQuery<ImportQuery>,
    ApiMultipart(multipart): ApiMultipart,
) -> Result<Response, ApiError> {
    let format = match query.format.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(code) => Some(
            StatementFormat::from_code(code)
                .ok_or(Failure::new(ErrorCode::StatementUnsupportedFormat))?,
        ),
    };
    let mut source = MultipartUpload::new(multipart, state.max_upload_bytes);
    let file = source
        .next_file()
        .await?
        .ok_or(Failure::new(ErrorCode::AttachmentFileMissing))?;
    let outcome = state
        .services
        .statement_imports
        .import(
            &actor,
            path.account_id,
            path.id,
            file,
            format,
            query.dry_run,
        )
        .await?;
    Ok(match outcome {
        ImportOutcome::Imported(import) => {
            (StatusCode::CREATED, Json(StatementImportDto::from(import))).into_response()
        }
        ImportOutcome::Preview(preview) => Json(ImportPreviewDto::from(preview)).into_response(),
    })
}

pub async fn get_statement(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Json<StatementImportDto>, ApiError> {
    let import = state
        .services
        .statement_imports
        .get(&actor, path.account_id, path.id)
        .await?;
    Ok(Json(import.into()))
}

pub async fn delete_statement(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .statement_imports
        .delete(&actor, path.account_id, path.id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_movements(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiQuery(query): ApiQuery<MovementQuery>,
) -> Result<Json<Vec<BankMovementDto>>, ApiError> {
    let movements = state
        .services
        .bank_movements
        .list(&actor, path.account_id, &query.into())
        .await?;
    Ok(Json(
        movements.into_iter().map(BankMovementDto::from).collect(),
    ))
}

pub async fn set_movement_status(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<MovementStatusRequest>,
) -> Result<Json<BankMovementDto>, ApiError> {
    let movement = state
        .services
        .bank_movements
        .set_status(&actor, path.account_id, path.id, &request.status)
        .await?;
    Ok(Json(movement.into()))
}

pub async fn list_links(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Json<BankLinksDto>, ApiError> {
    let links = state
        .services
        .reconciliation
        .list_links(&actor, path.account_id, path.id)
        .await?;
    Ok(Json(links.into()))
}

pub async fn link_movement(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<BankLinkRequest>,
) -> Result<(StatusCode, Json<BankLinksDto>), ApiError> {
    let links = state
        .services
        .reconciliation
        .link(&actor, path.account_id, path.id, request.into())
        .await?;
    Ok((StatusCode::CREATED, Json(links.into())))
}

pub async fn unlink_movement(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<BankLinkPath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .reconciliation
        .unlink(&actor, path.account_id, path.id, path.movement_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
