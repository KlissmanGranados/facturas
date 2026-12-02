use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use chrono::NaiveDate;

use crate::domain::error::{ErrorCode, Failure};
use crate::infrastructure::http::dto::{TaxUnitDatePath, TaxUnitDto, TaxUnitPath, TaxUnitRequest};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{AdminUser, ApiJson, ApiPath, CurrentUser};
use crate::infrastructure::http::state::AppState;

/// Every value, newest `valid_from` first, for any signed-in user.
pub async fn list(
    State(state): State<AppState>,
    CurrentUser(_actor): CurrentUser,
) -> Result<Json<Vec<TaxUnitDto>>, ApiError> {
    let units = state.services.tax_units.list().await?;
    Ok(Json(units.into_iter().map(TaxUnitDto::from).collect()))
}

/// The value in force on `{date}` (`YYYY-MM-DD`).
pub async fn on(
    State(state): State<AppState>,
    CurrentUser(_actor): CurrentUser,
    ApiPath(path): ApiPath<TaxUnitDatePath>,
) -> Result<Json<TaxUnitDto>, ApiError> {
    let date = NaiveDate::parse_from_str(&path.date, "%Y-%m-%d")
        .map_err(|_| Failure::new(ErrorCode::TaxUnitDateInvalid))?;
    let unit = state.services.tax_units.value_on(date).await?;
    Ok(Json(unit.into()))
}

pub async fn create(
    State(state): State<AppState>,
    AdminUser(actor): AdminUser,
    ApiJson(request): ApiJson<TaxUnitRequest>,
) -> Result<(StatusCode, Json<TaxUnitDto>), ApiError> {
    let unit = state
        .services
        .tax_units
        .create(&actor, &request.into())
        .await?;
    Ok((StatusCode::CREATED, Json(unit.into())))
}

pub async fn delete(
    State(state): State<AppState>,
    AdminUser(actor): AdminUser,
    ApiPath(path): ApiPath<TaxUnitPath>,
) -> Result<StatusCode, ApiError> {
    state.services.tax_units.delete(&actor, path.id).await?;
    Ok(StatusCode::NO_CONTENT)
}
