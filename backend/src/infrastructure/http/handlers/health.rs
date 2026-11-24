use axum::Json;

use crate::infrastructure::http::dto::{HEALTH_OK, HealthDto};

pub async fn health() -> Json<HealthDto> {
    Json(HealthDto { status: HEALTH_OK })
}
