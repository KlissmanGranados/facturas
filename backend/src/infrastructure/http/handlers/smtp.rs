use axum::Json;
use axum::extract::State;
use axum::http::header::ACCEPT_LANGUAGE;
use axum::http::{HeaderMap, StatusCode};

use crate::application::smtp::TestEmailRequest;
use crate::application::smtp_microsoft::PollOutcome;

use crate::domain::smtp::AccountSmtp;
use crate::infrastructure::http::dto::{
    AccountPath, MicrosoftConnectDto, MicrosoftPollDto, MicrosoftPollResponseDto, SmtpDto,
    SmtpTestDto, timestamp,
};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, CurrentUser};
use crate::infrastructure::http::state::AppState;

pub async fn get(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<SmtpDto>, ApiError> {
    let smtp = state.services.smtp.get(&actor, path.account_id).await?;
    Ok(Json(with_availability(&state, smtp)))
}

pub async fn save(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<SmtpDto>,
) -> Result<Json<SmtpDto>, ApiError> {
    let smtp = state
        .services
        .smtp
        .save(&actor, path.account_id, &request.into())
        .await?;
    Ok(Json(with_availability(&state, smtp)))
}

fn with_availability(state: &AppState, smtp: AccountSmtp) -> SmtpDto {
    SmtpDto::from(smtp).with_microsoft_available(state.services.smtp.microsoft_available())
}

pub async fn microsoft_connect(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<MicrosoftConnectDto>, ApiError> {
    let session = state
        .services
        .microsoft_smtp
        .connect(&actor, path.account_id)
        .await?;
    Ok(Json(MicrosoftConnectDto {
        session_id: session.session_id,
        user_code: session.user_code,
        verification_uri: session.verification_uri,
        expires_at: timestamp(session.expires_at),
        interval: session.interval,
    }))
}

pub async fn microsoft_poll(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    headers: HeaderMap,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<MicrosoftPollDto>,
) -> Result<Json<MicrosoftPollResponseDto>, ApiError> {
    let outcome = state
        .services
        .microsoft_smtp
        .poll(&actor, path.account_id, &request.session_id)
        .await?;
    let response = match outcome {
        PollOutcome::Pending => answer("pending", None, None),
        PollOutcome::Expired => answer("expired", None, None),
        PollOutcome::Declined => answer("declined", None, None),
        PollOutcome::Connected(smtp) => {
            answer("connected", Some(with_availability(&state, smtp)), None)
        }
        PollOutcome::Failed(code) => {
            let language = state.catalog.resolve(
                headers
                    .get(ACCEPT_LANGUAGE)
                    .and_then(|value| value.to_str().ok()),
            );
            answer(
                "failed",
                None,
                Some(state.catalog.message(language, code, &[])),
            )
        }
    };
    Ok(Json(response))
}

fn answer(
    status: &'static str,
    smtp: Option<SmtpDto>,
    message: Option<String>,
) -> MicrosoftPollResponseDto {
    MicrosoftPollResponseDto {
        status,
        smtp,
        message,
    }
}

pub async fn microsoft_disconnect(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .microsoft_smtp
        .disconnect(&actor, path.account_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<StatusCode, ApiError> {
    state.services.smtp.delete(&actor, path.account_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn test(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<SmtpTestDto>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .smtp
        .send_test(
            &actor,
            path.account_id,
            &TestEmailRequest {
                to: request.to.as_deref(),
                subject: request.subject.as_deref(),
                body: request.body.as_deref(),
                cc: &request.cc,
                bcc: &request.bcc,
            },
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
