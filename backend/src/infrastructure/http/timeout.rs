//! The upper bound on how long one request may take.
//!
//! Every route has one: the ordinary routes share a default and the routes
//! that can legitimately take longer have their own, listed in
//! [`RequestBounds::production`] and nowhere else. When the bound is reached
//! the handler's future is dropped and the client gets the
//! `request.timeout` error (503, the status the mapping already gives to
//! "the service could not finish this": mail, bank and provider failures).
//!
//! What dropping the future leaves behind is no worse than the client
//! disconnecting at that moment, which drops it today:
//!
//! * a database transaction is rolled back when its connection returns to the
//!   pool, so nothing half done is committed;
//! * an invoice email whose delivery was in flight keeps its claim and its
//!   attempt marker, and the invoice reads as "unconfirmed" once the claim
//!   lapses (see `invoice_mail.rs`);
//! * a multi-file attachment upload keeps the files already stored (the
//!   service rolls back only when it returns an error, not when its future is
//!   dropped; a client that disconnects between two files leaves the same
//!   state), and the file being written is not yet attached to the invoice;
//! * a response that already started streaming is not covered: the bound
//!   applies until the handler returns the response, not to the time the
//!   client takes to read a body that is being streamed.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};

use crate::domain::error::ErrorCode;

use super::error::ApiError;
use super::routes::{
    ADMIN_MAIL_TEST, API_PREFIX, ATTACHMENTS, BANK_ACCOUNT_STATEMENTS, BANK_ACCOUNT_SYNC,
    BANK_ACCOUNT_SYNC_ENABLE, EXCHANGE_RATE_SUGGESTION, INVOICE_EMAIL, INVOICE_PDF,
    LOGIN_MFA_EMAIL, MAIL_SENDER_MICROSOFT_CONNECT, MAIL_SENDER_MICROSOFT_POLL, MAIL_SENDER_TEST,
    MY_EMAIL, MY_MFA_DISABLE_EMAIL, RECURRING_INVOICE_GENERATE,
};

/// What every route without an entry in the table may take.
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The longest one invoice delivery may take (`DELIVERY_DEADLINE` in
/// `application/invoice_mail.rs`, which this must stay above).
const INVOICE_DELIVERY: Duration = Duration::from_secs(300);
/// Rendering the PDF, loading the attachments, claiming the invoice and
/// storing the outcome around a delivery.
const DELIVERY_MARGIN: Duration = Duration::from_secs(60);
/// A test send. The SMTP timeout bounds only the connection attempt, so this
/// is the bound of the whole send, plus the host check and the credentials.
const SMTP_TEST: Duration = Duration::from_secs(180);
/// A code email the user types next: the code is stored, then one delivery,
/// bounded only by this (the SMTP timeout covers the connection attempt).
const CODE_EMAIL: Duration = Duration::from_secs(60);
/// One or two calls to Microsoft (15 second client timeout each).
const MICROSOFT_CALLS: Duration = Duration::from_secs(60);
/// Checking a Binance key (20 second client timeout per call).
const PROVIDER_CALLS: Duration = Duration::from_secs(60);
/// Rendering one invoice PDF.
const PDF_RENDER: Duration = Duration::from_secs(60);
/// Receiving up to `MAX_FILES_PER_UPLOAD` files from a slow connection, then
/// storing (and, for a statement, reading it with `pdftotext`, 20 seconds).
const UPLOAD: Duration = Duration::from_secs(600);
/// Added to the exchange-rate source timeout for the stored rate and the
/// answer.
const RATE_MARGIN: Duration = Duration::from_secs(15);

/// The bound of every route: one default and the routes with their own.
#[derive(Debug, Clone)]
pub struct RequestBounds {
    default: Duration,
    routes: Vec<(String, Duration)>,
}

impl RequestBounds {
    /// Every route gets `default`.
    pub fn new(default: Duration) -> Self {
        Self {
            default,
            routes: Vec::new(),
        }
    }

    /// Gives the route whose matched pattern is `pattern` its own `bound`.
    pub fn route(mut self, pattern: &str, bound: Duration) -> Self {
        self.routes.push((pattern.to_string(), bound));
        self
    }

    /// The bounds of the API. `default` is the operator's choice for the
    /// ordinary routes; no long route is ever shorter than it. `rate_timeout`
    /// is the timeout of one exchange-rate source request.
    pub fn production(default: Duration, rate_timeout: Duration) -> Self {
        let table: [(&str, Duration); 14] = [
            // Delivery deadline plus a margin: the deadline fires first and
            // its outcome is recorded; the request bound is the backstop.
            (INVOICE_EMAIL, INVOICE_DELIVERY + DELIVERY_MARGIN),
            // May send the invoice it generates (auto-send).
            (
                RECURRING_INVOICE_GENERATE,
                INVOICE_DELIVERY + DELIVERY_MARGIN,
            ),
            (MAIL_SENDER_TEST, SMTP_TEST),
            (ADMIN_MAIL_TEST, SMTP_TEST),
            (MY_EMAIL, CODE_EMAIL),
            (MY_MFA_DISABLE_EMAIL, CODE_EMAIL),
            (LOGIN_MFA_EMAIL, CODE_EMAIL),
            (MAIL_SENDER_MICROSOFT_CONNECT, MICROSOFT_CALLS),
            (MAIL_SENDER_MICROSOFT_POLL, MICROSOFT_CALLS),
            (BANK_ACCOUNT_SYNC, PROVIDER_CALLS),
            (BANK_ACCOUNT_SYNC_ENABLE, PROVIDER_CALLS),
            (INVOICE_PDF, PDF_RENDER),
            (ATTACHMENTS, UPLOAD),
            (BANK_ACCOUNT_STATEMENTS, UPLOAD),
        ];
        let mut bounds = Self::new(default);
        for (route, bound) in table {
            bounds = bounds.route(&format!("{API_PREFIX}{route}"), bound.max(default));
        }
        bounds.route(
            &format!("{API_PREFIX}{EXCHANGE_RATE_SUGGESTION}"),
            (rate_timeout + RATE_MARGIN).max(default),
        )
    }

    /// The routes with a bound of their own: matched pattern and bound.
    pub fn overrides(&self) -> impl Iterator<Item = (&str, Duration)> {
        self.routes
            .iter()
            .map(|(pattern, bound)| (pattern.as_str(), *bound))
    }

    /// The bound of the route that matched `pattern` (`None`: no route
    /// matched, the fallback answers).
    pub fn bound_for(&self, pattern: Option<&str>) -> Duration {
        pattern
            .and_then(|pattern| {
                self.routes
                    .iter()
                    .find(|(route, _)| route == pattern)
                    .map(|(_, bound)| *bound)
            })
            .unwrap_or(self.default)
    }
}

/// Wraps every route of `router` (and its fallback) in its bound. It must be
/// applied inside the layer that localizes error answers.
pub fn bounded<S>(router: Router<S>, bounds: RequestBounds) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    router.layer(from_fn_with_state(Arc::new(bounds), enforce))
}

async fn enforce(
    State(bounds): State<Arc<RequestBounds>>,
    request: Request,
    next: Next,
) -> Response {
    let pattern = request
        .extensions()
        .get::<MatchedPath>()
        .map(|matched| matched.as_str().to_string());
    let bound = bounds.bound_for(pattern.as_deref());
    let method = request.method().clone();
    match tokio::time::timeout(bound, next.run(request)).await {
        Ok(response) => response,
        Err(_) => {
            // Route and bound only: never the body, the query or the headers.
            tracing::warn!(
                %method,
                route = pattern.as_deref().unwrap_or("unmatched"),
                bound_ms = u64::try_from(bound.as_millis()).unwrap_or(u64::MAX),
                "request timed out"
            );
            ApiError::from(ErrorCode::RequestTimeout).into_response()
        }
    }
}
