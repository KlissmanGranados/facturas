use axum::Json;
use axum::extract::State;
use axum::http::header::ACCEPT_LANGUAGE;
use axum::http::{HeaderMap, StatusCode};
use chrono::Utc;

use crate::domain::error::{ErrorCode, Failure};
use crate::domain::settings::Language;
use crate::infrastructure::http::bank_sync_dto::{
    BankSyncCycleDto, BankSyncSettingsDto, BankSyncSettingsRequest, ConfigDto, ConfigRequest,
    ConfigSummaryDto, CycleDetailDto, CyclePath, PageDto, PageQuery, ProviderOfferDto, RunDto,
};
use crate::infrastructure::http::dto::{AccountPath, ResourcePath};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, ApiQuery, CurrentUser};
use crate::infrastructure::http::state::AppState;

fn language(state: &AppState, headers: &HeaderMap) -> Language {
    state.catalog.resolve(
        headers
            .get(ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    )
}

// ---- admin ----

pub async fn get_settings(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
) -> Result<Json<BankSyncSettingsDto>, ApiError> {
    let admin = &state.services.bank_sync_admin;
    let settings = admin.get_settings(&actor).await?;
    Ok(Json(BankSyncSettingsDto::new(settings, admin.available())))
}

pub async fn save_settings(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiJson(request): ApiJson<BankSyncSettingsRequest>,
) -> Result<Json<BankSyncSettingsDto>, ApiError> {
    let admin = &state.services.bank_sync_admin;
    let settings = admin
        .update_settings(&actor, &request.into(), Utc::now())
        .await?;
    Ok(Json(BankSyncSettingsDto::new(settings, admin.available())))
}

/// Queues a manual cycle and answers at once.
pub async fn trigger(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
) -> Result<(StatusCode, Json<BankSyncCycleDto>), ApiError> {
    let cycle = state
        .services
        .bank_sync_admin
        .trigger_manual(&actor, Utc::now())
        .await?;
    Ok((StatusCode::ACCEPTED, Json(cycle.into())))
}

pub async fn list_cycles(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiQuery(page): ApiQuery<PageQuery>,
) -> Result<Json<PageDto<BankSyncCycleDto>>, ApiError> {
    let (limit, offset) = (page.limit(), page.offset());
    let (cycles, total) = state
        .services
        .bank_sync_admin
        .list_cycles(&actor, limit, offset)
        .await?;
    Ok(Json(PageDto {
        items: cycles.into_iter().map(BankSyncCycleDto::from).collect(),
        total,
        limit,
        offset,
    }))
}

/// The queued or running cycle; `null` when there is none.
pub async fn active_cycle(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
) -> Result<Json<Option<BankSyncCycleDto>>, ApiError> {
    let cycle = state.services.bank_sync_admin.active_cycle(&actor).await?;
    Ok(Json(cycle.map(BankSyncCycleDto::from)))
}

pub async fn get_cycle(
    State(state): State<AppState>,
    headers: HeaderMap,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<CyclePath>,
) -> Result<Json<CycleDetailDto>, ApiError> {
    let (cycle, runs) = state
        .services
        .bank_sync_admin
        .cycle_runs(&actor, path.id)
        .await?;
    Ok(Json(CycleDetailDto::new(
        cycle,
        runs,
        &state.catalog,
        language(&state, &headers),
    )))
}

// ---- client ----

pub async fn providers(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Json<ProviderOfferDto>, ApiError> {
    let offer = state
        .services
        .bank_sync
        .providers(&actor, path.account_id, path.id)
        .await?;
    Ok(Json(offer.into()))
}

/// The configuration without secrets; `null` when none is saved.
pub async fn get_config(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Json<Option<ConfigDto>>, ApiError> {
    let view = state
        .services
        .bank_sync
        .get_config(&actor, path.account_id, path.id)
        .await?;
    Ok(Json(view.map(ConfigDto::from)))
}

pub async fn save_config(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<ConfigRequest>,
) -> Result<Json<ConfigDto>, ApiError> {
    let view = state
        .services
        .bank_sync
        .save_config(&actor, path.account_id, path.id, request.into())
        .await?;
    Ok(Json(view.into()))
}

pub async fn enable(
    state: State<AppState>,
    actor: CurrentUser,
    path: ApiPath<ResourcePath>,
) -> Result<Json<ConfigDto>, ApiError> {
    toggle(state, actor, path, true).await
}

pub async fn disable(
    state: State<AppState>,
    actor: CurrentUser,
    path: ApiPath<ResourcePath>,
) -> Result<Json<ConfigDto>, ApiError> {
    toggle(state, actor, path, false).await
}

async fn toggle(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    enabled: bool,
) -> Result<Json<ConfigDto>, ApiError> {
    let service = &state.services.bank_sync;
    service
        .set_enabled(&actor, path.account_id, path.id, enabled)
        .await?;
    let view = service
        .get_config(&actor, path.account_id, path.id)
        .await?
        .ok_or(Failure::new(ErrorCode::BankSyncConfigNotFound))?;
    Ok(Json(view.into()))
}

pub async fn list_configs(
    State(state): State<AppState>,
    headers: HeaderMap,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<Vec<ConfigSummaryDto>>, ApiError> {
    let language = language(&state, &headers);
    let summaries = state
        .services
        .bank_sync
        .list_configs(&actor, path.account_id)
        .await?;
    Ok(Json(
        summaries
            .into_iter()
            .map(|summary| ConfigSummaryDto::new(summary, &state.catalog, language))
            .collect(),
    ))
}

pub async fn list_runs(
    State(state): State<AppState>,
    headers: HeaderMap,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiQuery(page): ApiQuery<PageQuery>,
) -> Result<Json<PageDto<RunDto>>, ApiError> {
    let language = language(&state, &headers);
    let (limit, offset) = (page.limit(), page.offset());
    let (runs, total) = state
        .services
        .bank_sync
        .list_runs(&actor, path.account_id, path.id, limit, offset)
        .await?;
    Ok(Json(PageDto {
        items: runs
            .into_iter()
            .map(|view| RunDto::new(view, &state.catalog, language))
            .collect(),
        total,
        limit,
        offset,
    }))
}
