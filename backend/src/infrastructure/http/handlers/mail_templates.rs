use axum::Json;
use axum::extract::State;
use axum::http::header::ACCEPT_LANGUAGE;
use axum::http::{HeaderMap, StatusCode};

use crate::domain::mail_template::VARIABLES;
use crate::infrastructure::http::dto::{
    AccountPath, MailPreviewDto, MailPreviewRequest, MailTemplateDto, MailTemplatesDto,
    MailVariableDto, MailVariablesDto, ResourcePath,
};
use crate::infrastructure::http::error::ApiError;
use crate::infrastructure::http::extractors::{ApiJson, ApiPath, CurrentUser};
use crate::infrastructure::http::state::AppState;

pub async fn list(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<MailTemplatesDto>, ApiError> {
    let templates = state
        .services
        .mail_templates
        .list(&actor, path.account_id)
        .await?;
    Ok(Json(MailTemplatesDto {
        templates: templates.into_iter().map(MailTemplateDto::from).collect(),
    }))
}

/// The variables templates may use, described in the request's language.
pub async fn variables(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    headers: HeaderMap,
    ApiPath(path): ApiPath<AccountPath>,
) -> Result<Json<MailVariablesDto>, ApiError> {
    state
        .services
        .access
        .require_read(&actor, path.account_id)
        .await?;
    let language = state.catalog.resolve(
        headers
            .get(ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    );
    Ok(Json(MailVariablesDto {
        variables: VARIABLES
            .iter()
            .map(|variable| MailVariableDto {
                name: variable.name,
                description: variable.description(language),
                example: variable.example(language),
            })
            .collect(),
    }))
}

pub async fn create(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<MailTemplateDto>,
) -> Result<(StatusCode, Json<MailTemplateDto>), ApiError> {
    let template = state
        .services
        .mail_templates
        .create(&actor, path.account_id, &request.into())
        .await?;
    Ok((StatusCode::CREATED, Json(template.into())))
}

pub async fn update(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
    ApiJson(request): ApiJson<MailTemplateDto>,
) -> Result<Json<MailTemplateDto>, ApiError> {
    let template = state
        .services
        .mail_templates
        .update(&actor, path.account_id, path.id, &request.into())
        .await?;
    Ok(Json(template.into()))
}

pub async fn delete(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .mail_templates
        .delete(&actor, path.account_id, path.id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn set_default(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<ResourcePath>,
) -> Result<Json<MailTemplateDto>, ApiError> {
    let template = state
        .services
        .mail_templates
        .set_default(&actor, path.account_id, path.id)
        .await?;
    Ok(Json(template.into()))
}

pub async fn preview(
    State(state): State<AppState>,
    CurrentUser(actor): CurrentUser,
    ApiPath(path): ApiPath<AccountPath>,
    ApiJson(request): ApiJson<MailPreviewRequest>,
) -> Result<Json<MailPreviewDto>, ApiError> {
    let mail = state
        .services
        .mail_templates
        .preview(
            &actor,
            path.account_id,
            &request.subject,
            &request.body,
            request.invoice_id,
        )
        .await?;
    Ok(Json(MailPreviewDto {
        subject: mail.subject,
        body: mail.body,
    }))
}
