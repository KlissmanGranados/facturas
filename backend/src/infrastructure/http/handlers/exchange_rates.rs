use axum::Json;
use axum::extract::State;

use crate::infrastructure::http::dto::{RateSuggestionDto, RateSuggestionQuery};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiQuery, CurrentUser};
use crate::infrastructure::http::state::AppState;

/// A suggested rate (units of `to` per 1 `from`) for any signed-in user. A
/// source that cannot answer is not an error: the client enters the rate by
/// hand.
pub async fn suggestion(
    State(state): State<AppState>,
    CurrentUser(_actor): CurrentUser,
    ApiQuery(query): ApiQuery<RateSuggestionQuery>,
) -> Result<Json<RateSuggestionDto>, ApiError> {
    let (pair, outcome) = state
        .services
        .exchange_rates
        .suggest(&query.from, &query.to)
        .await?;
    Ok(Json(match outcome {
        Ok(quote) => {
            let (age_seconds, stale) = state.services.exchange_rates.freshness(&quote);
            RateSuggestionDto::available(quote, age_seconds, stale)
        }
        Err(error) => RateSuggestionDto::unavailable(&pair, error),
    }))
}
