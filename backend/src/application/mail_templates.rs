use std::sync::Arc;

use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::mail_template::{
    InvoiceFacts, MailTemplate, MailTemplateInput, MailValues, RenderedMail, render_mail, validate,
};
use crate::domain::user::User;

use super::access::AccessService;
use super::invoices::InvoiceService;
use super::ports::{MailTemplateRepository, SettingsRepository, TemplateDeletion};
use super::smtp::SmtpService;

/// An account's email templates. Readers of the account may list and preview
/// them; only the owner writes.
pub struct MailTemplateService {
    access: Arc<AccessService>,
    repository: Arc<dyn MailTemplateRepository>,
    invoices: Arc<InvoiceService>,
    smtp: Arc<SmtpService>,
    settings: Arc<dyn SettingsRepository>,
}

impl MailTemplateService {
    pub fn new(
        access: Arc<AccessService>,
        repository: Arc<dyn MailTemplateRepository>,
        invoices: Arc<InvoiceService>,
        smtp: Arc<SmtpService>,
        settings: Arc<dyn SettingsRepository>,
    ) -> Self {
        Self {
            access,
            repository,
            invoices,
            smtp,
            settings,
        }
    }

    /// The account's templates, the default first, then by name.
    pub async fn list(&self, actor: &User, account_id: i64) -> DomainResult<Vec<MailTemplate>> {
        self.access.require_read(actor, account_id).await?;
        self.repository.list(account_id).await
    }

    /// Adds a template. The account's first one becomes its default.
    pub async fn create(
        &self,
        actor: &User,
        account_id: i64,
        input: &MailTemplateInput,
    ) -> DomainResult<MailTemplate> {
        self.access.require_write(actor, account_id).await?;
        let draft = input.prepare()?;
        self.repository.create(account_id, &draft).await
    }

    pub async fn update(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
        input: &MailTemplateInput,
    ) -> DomainResult<MailTemplate> {
        self.access.require_write(actor, account_id).await?;
        let draft = input.prepare()?;
        self.repository
            .update(account_id, id, &draft)
            .await?
            .ok_or_else(|| Failure::new(ErrorCode::MailTemplateNotFound))
    }

    /// Removes a template. Refused (`in_use`) while recurring templates use
    /// it; deleting the default promotes the oldest remaining one.
    pub async fn delete(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<()> {
        self.access.require_write(actor, account_id).await?;
        match self.repository.delete(account_id, id).await? {
            TemplateDeletion::Deleted => Ok(()),
            TemplateDeletion::NotFound => Err(ErrorCode::MailTemplateNotFound.into()),
            TemplateDeletion::InUse(names) => Err(Failure::new(ErrorCode::MailTemplateInUse)
                .with(ErrorParam::Names, names.join(", "))),
        }
    }

    pub async fn set_default(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
    ) -> DomainResult<MailTemplate> {
        self.access.require_write(actor, account_id).await?;
        self.repository
            .set_default(account_id, id)
            .await?
            .ok_or_else(|| Failure::new(ErrorCode::MailTemplateNotFound))
    }

    /// Renders `subject` and `body` with the data of the account's invoice
    /// `invoice_id`, or with the example values when there is none. A
    /// variable outside the catalog is refused like when saving.
    pub async fn preview(
        &self,
        actor: &User,
        account_id: i64,
        subject: &str,
        body: &str,
        invoice_id: Option<i64>,
    ) -> DomainResult<RenderedMail> {
        self.access.require_read(actor, account_id).await?;
        validate(subject, body)?;
        let values = match invoice_id {
            Some(id) => {
                let document = self.invoices.load_document(account_id, id).await?;
                let view = &document.view;
                let sender_name = self
                    .smtp
                    .sender_display_name(account_id, view.email_sender_id)
                    .await?;
                MailValues::of_invoice(&InvoiceFacts {
                    invoice: &view.invoice,
                    client_name: &view.client_name,
                    client_document_type: &view.client_document_type,
                    client_document_number: &view.client_document_number,
                    issuer_name: &document.settings.issuer_name,
                    sender_name: &sender_name,
                    language: document.settings.locale,
                })
            }
            None => {
                let settings = self.settings.find(account_id).await?.unwrap_or_default();
                MailValues::examples(settings.locale)
            }
        };
        Ok(render_mail(subject, body, &values))
    }
}
