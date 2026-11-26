use axum::Json;
use axum::extract::State;
use axum::http::header::ACCEPT_LANGUAGE;
use axum::http::{HeaderMap, StatusCode};

use crate::application::smtp::TestEmailRequest;
use crate::application::smtp_microsoft::PollOutcome;

use crate::infrastructure::http::dto::{
    AccountPath, MailSenderDto, MailSendersDto, MicrosoftConnectDto, MicrosoftPollDto,
    MicrosoftPollResponseDto, SenderPath, SmtpTestDto, timestamp,
};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, CurrentUser};
use crate::infrastructure::http::state::AppState;

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<MailSendersDto>, ApiError> {
    let senders = state.services.smtp.list(&actor, path.account_id).await?;
    Ok(Json(MailSendersDto {
        senders: senders.into_iter().map(MailSenderDto::from).collect(),
        microsoft_available: state.services.smtp.microsoft_available(),
    }))
}

pub async fn create(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<MailSenderDto>,
) -> Result<(StatusCode, Json<MailSenderDto>), ApiError> {
    let sender = state
        .services
        .smtp
        .create(&actor, path.account_id, &request.into())
        .await?;
    Ok((StatusCode::CREATED, Json(sender.into())))
}

pub async fn update(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<SenderPath>,
    ApiJson(request): ApiJson<MailSenderDto>,
) -> Result<Json<MailSenderDto>, ApiError> {
    let sender = state
        .services
        .smtp
        .update(&actor, path.account_id, path.sender_id, &request.into())
        .await?;
    Ok(Json(sender.into()))
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<SenderPath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .smtp
        .delete(&actor, path.account_id, path.sender_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn set_default(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<SenderPath>,
) -> Result<Json<MailSenderDto>, ApiError> {
    let sender = state
        .services
        .smtp
        .set_default(&actor, path.account_id, path.sender_id)
        .await?;
    Ok(Json(sender.into()))
}

pub async fn test(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<SenderPath>,
    ApiJson(request): ApiJson<SmtpTestDto>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .smtp
        .send_test(
            &actor,
            path.account_id,
            path.sender_id,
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

pub async fn microsoft_connect(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<SenderPath>,
) -> Result<Json<MicrosoftConnectDto>, ApiError> {
    let session = state
        .services
        .microsoft_smtp
        .connect(&actor, path.account_id, path.sender_id)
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
    ApiPath(path): ApiPath<SenderPath>,
    ApiJson(request): ApiJson<MicrosoftPollDto>,
) -> Result<Json<MicrosoftPollResponseDto>, ApiError> {
    let outcome = state
        .services
        .microsoft_smtp
        .poll(&actor, path.account_id, path.sender_id, &request.session_id)
        .await?;
    let response = match outcome {
        PollOutcome::Pending => answer("pending", None, None),
        PollOutcome::Expired => answer("expired", None, None),
        PollOutcome::Declined => answer("declined", None, None),
        PollOutcome::Connected(sender) => answer("connected", Some(sender.into()), None),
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
    sender: Option<MailSenderDto>,
    message: Option<String>,
) -> MicrosoftPollResponseDto {
    MicrosoftPollResponseDto {
        status,
        sender,
        message,
    }
}

pub async fn microsoft_disconnect(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<SenderPath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .microsoft_smtp
        .disconnect(&actor, path.account_id, path.sender_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
