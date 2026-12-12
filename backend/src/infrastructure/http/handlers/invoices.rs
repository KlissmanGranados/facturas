use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::application::invoice_mail::SendChoice;
use crate::domain::error::{ErrorCode, Failure};
use crate::infrastructure::http::dto::{
    AccountPath, InvoiceDto, InvoiceEmailRequest, InvoicePageDto, InvoicePageQuery, InvoiceQuery,
    InvoiceRequest, InvoiceStatusRequest, InvoiceSummaryDto, InvoiceSummaryQuery, LastRateDto,
    LastRateQuery, NextNumberDto, NextNumberQuery, ResourcePath,
};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, ApiQuery, CurrentUser};
use crate::infrastructure::http::headers::content_disposition;
use crate::infrastructure::http::state::AppState;

const NOSNIFF: &str = "nosniff";
const NO_STORE: &str = "no-store";

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiQuery(query): ApiQuery<InvoiceQuery>,
) -> Result<Json<Vec<InvoiceDto>>, ApiError> {
    let invoices = state
        .services
        .invoices
        .list(&actor, path.account_id, &query.into())
        .await?;
    Ok(Json(invoices.into_iter().map(InvoiceDto::from).collect()))
}

/// One page of the list, with the count, totals and ids of the whole
/// filtered set.
pub async fn page(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiQuery(query): ApiQuery<InvoicePageQuery>,
) -> Result<Json<InvoicePageDto>, ApiError> {
    let page = state
        .services
        .invoices
        .page(&actor, path.account_id, &query.into())
        .await?;
    Ok(Json(page.into()))
}

/// The dashboard figures of the account for the caller's `today`.
pub async fn summary(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiQuery(query): ApiQuery<InvoiceSummaryQuery>,
) -> Result<Json<InvoiceSummaryDto>, ApiError> {
    let summary = state
        .services
        .invoices
        .summary(
            &actor,
            path.account_id,
            &query.display_currency,
            &query.today,
        )
        .await?;
    Ok(Json(summary.into()))
}

pub async fn next_number(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiQuery(query): ApiQuery<NextNumberQuery>,
) -> Result<Json<NextNumberDto>, ApiError> {
    let invoice_number = state
        .services
        .invoices
        .next_number(
            &actor,
            path.account_id,
            query.direction,
            query.fiscal.unwrap_or(true),
        )
        .await?;
    Ok(Json(NextNumberDto { invoice_number }))
}

pub async fn last_rate(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiQuery(query): ApiQuery<LastRateQuery>,
) -> Result<Json<LastRateDto>, ApiError> {
    let exchange_rate = state
        .services
        .invoices
        .last_exchange_rate(
            &actor,
            path.account_id,
            query.direction,
            &query.currency_code,
            &query.rate_currency_code,
        )
        .await?;
    Ok(Json(LastRateDto { exchange_rate }))
}

pub async fn get(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Json<InvoiceDto>, ApiError> {
    let invoice = state
        .services
        .invoices
        .get(&actor, path.account_id, path.id)
        .await?;
    Ok(Json(invoice.into()))
}

/// Invoice rendered as a PDF file, served as a download.
pub async fn pdf(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Response, ApiError> {
    let rendered = state
        .services
        .invoices
        .render_pdf(&actor, path.account_id, path.id)
        .await?;
    let disposition = HeaderValue::from_str(&content_disposition(&rendered.file_name))
        .map_err(Failure::internal)?;
    let content_type = HeaderValue::from_str(&rendered.content_type).map_err(Failure::internal)?;
    Ok((
        [
            (CONTENT_TYPE, content_type),
            (CONTENT_DISPOSITION, disposition),
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static(NOSNIFF)),
            (CACHE_CONTROL, HeaderValue::from_static(NO_STORE)),
        ],
        rendered.bytes,
    )
        .into_response())
}

/// Emails the invoice PDF to the client's billing address (once). The body
/// is optional: `{ "sender_id": n, "mail_template_id": n }` picks the mail
/// sender and the email template.
pub async fn send_email(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    body: Bytes,
) -> Result<Json<InvoiceDto>, ApiError> {
    let request = if body.iter().all(u8::is_ascii_whitespace) {
        InvoiceEmailRequest::default()
    } else {
        serde_json::from_slice(&body)
            .map_err(|_| ApiError::from(ErrorCode::RequestMalformedJson))?
    };
    let invoice = state
        .services
        .invoice_mail
        .send(
            &actor,
            path.account_id,
            path.id,
            SendChoice {
                sender_id: request.sender_id,
                mail_template_id: request.mail_template_id,
                confirm_resend: request.confirm_resend.unwrap_or(false),
            },
        )
        .await?;
    Ok(Json(invoice.into()))
}

pub async fn set_status(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<InvoiceStatusRequest>,
) -> Result<Json<InvoiceDto>, ApiError> {
    let invoice = state
        .services
        .invoices
        .set_status(&actor, path.account_id, path.id, &request.status)
        .await?;
    Ok(Json(invoice.into()))
}

pub async fn create(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<InvoiceRequest>,
) -> Result<(StatusCode, Json<InvoiceDto>), ApiError> {
    let invoice = state
        .services
        .invoices
        .create(&actor, path.account_id, request.into())
        .await?;
    Ok((StatusCode::CREATED, Json(invoice.into())))
}

pub async fn update(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<InvoiceRequest>,
) -> Result<Json<InvoiceDto>, ApiError> {
    let invoice = state
        .services
        .invoices
        .update(&actor, path.account_id, path.id, request.into())
        .await?;
    Ok(Json(invoice.into()))
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .invoices
        .delete(&actor, path.account_id, path.id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
