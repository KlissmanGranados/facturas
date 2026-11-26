use std::sync::Arc;

use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::invoice::{EmailMode, InvoiceDirection, InvoiceEmail, InvoiceStatus};
use crate::domain::settings::Language;
use crate::domain::user::User;

use super::access::AccessService;
use super::invoices::{InvoiceDocument, InvoiceService};
use super::ports::{
    Clock, EmailAttachment, EmailMessage, InvoiceRenderer, InvoiceRepository, InvoiceView,
};
use super::smtp::SmtpService;

const MAX_ERROR_LEN: usize = 500;
/// How long a send holds its claim on the invoice before another may take it.
const CLAIM_LEASE: chrono::Duration = chrono::Duration::minutes(2);
const DATE_FORMAT: &str = "%Y-%m-%d";

/// Emails an issued invoice, as a PDF, to the client's billing address
/// through the account's mailer.
pub struct InvoiceMailService {
    access: Arc<AccessService>,
    invoices: Arc<InvoiceService>,
    repository: Arc<dyn InvoiceRepository>,
    smtp: Arc<SmtpService>,
    renderer: Arc<dyn InvoiceRenderer>,
    clock: Arc<dyn Clock>,
}

impl InvoiceMailService {
    pub fn new(
        access: Arc<AccessService>,
        invoices: Arc<InvoiceService>,
        repository: Arc<dyn InvoiceRepository>,
        smtp: Arc<SmtpService>,
        renderer: Arc<dyn InvoiceRenderer>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            access,
            invoices,
            repository,
            smtp,
            renderer,
            clock,
        }
    }

    /// Manual send: allowed once per invoice; a failed attempt may be retried.
    pub async fn send(
        &self,
        actor: &User,
        account_id: i64,
        invoice_id: i64,
    ) -> DomainResult<InvoiceView> {
        self.access.require_owner(actor, account_id).await?;
        self.dispatch(account_id, invoice_id, EmailMode::Manual)
            .await
    }

    /// Automatic send for the scheduled generator (no actor). An invoice
    /// that was already emailed is returned untouched, never sent twice.
    pub async fn send_automatic(
        &self,
        account_id: i64,
        invoice_id: i64,
    ) -> DomainResult<InvoiceView> {
        self.dispatch(account_id, invoice_id, EmailMode::Automatic)
            .await
    }

    async fn dispatch(
        &self,
        account_id: i64,
        invoice_id: i64,
        mode: EmailMode,
    ) -> DomainResult<InvoiceView> {
        let document = self.invoices.load_document(account_id, invoice_id).await?;
        let invoice = &document.view.invoice;
        if invoice.direction != InvoiceDirection::Issued {
            return Err(ErrorCode::InvoiceEmailNotIssued.into());
        }
        if invoice.status == InvoiceStatus::Voided {
            return Err(ErrorCode::InvoiceEmailVoided.into());
        }
        if let Some(at) = document.view.email.emailed_at {
            return match mode {
                EmailMode::Manual => Err(Failure::new(ErrorCode::InvoiceAlreadyEmailed)
                    .with(ErrorParam::Date, at.format(DATE_FORMAT))),
                EmailMode::Automatic => Ok(document.view),
            };
        }
        let recipient = document
            .client
            .as_ref()
            .map(|client| client.billing_email.trim().to_string())
            .filter(|email| !email.is_empty())
            .ok_or_else(|| {
                Failure::new(ErrorCode::InvoiceBillingEmailMissing)
                    .with(ErrorParam::Name, &document.view.client_name)
            })?;
        let now = self.clock.now();
        let claimed = self
            .repository
            .claim_email(account_id, invoice_id, now, now + CLAIM_LEASE)
            .await?;
        if !claimed {
            // Either someone finished in between, or a send is under way.
            let at = self
                .invoices
                .load_document(account_id, invoice_id)
                .await?
                .view
                .email
                .emailed_at;
            return match (at, mode) {
                (Some(at), EmailMode::Manual) => {
                    Err(Failure::new(ErrorCode::InvoiceAlreadyEmailed)
                        .with(ErrorParam::Date, at.format(DATE_FORMAT)))
                }
                (Some(_), EmailMode::Automatic) => {
                    self.invoices.get_unchecked(account_id, invoice_id).await
                }
                (None, _) => Err(ErrorCode::InvoiceEmailInProgress.into()),
            };
        }
        let outcome = self
            .send_claimed(account_id, invoice_id, mode, &document, recipient)
            .await;
        if outcome.is_err() {
            // `record_email` frees the claim when it stores an outcome; this
            // covers every path that did not get that far.
            let _ = self
                .repository
                .release_email_claim(account_id, invoice_id)
                .await;
        }
        outcome
    }

    async fn send_claimed(
        &self,
        account_id: i64,
        invoice_id: i64,
        mode: EmailMode,
        document: &InvoiceDocument,
        recipient: String,
    ) -> DomainResult<InvoiceView> {
        let message = self.compose(document, &recipient);
        match self.smtp.deliver(account_id, message).await {
            Ok(()) => {
                self.record(
                    account_id,
                    invoice_id,
                    InvoiceEmail {
                        emailed_at: Some(self.clock.now()),
                        emailed_to: Some(recipient),
                        mode: Some(mode),
                        error: None,
                    },
                )
                .await?;
                self.invoices.get_unchecked(account_id, invoice_id).await
            }
            Err(failure) => {
                if failure.code != ErrorCode::SmtpNotConfigured {
                    self.record(
                        account_id,
                        invoice_id,
                        InvoiceEmail {
                            emailed_at: None,
                            emailed_to: None,
                            mode: None,
                            error: Some(describe(&failure)),
                        },
                    )
                    .await?;
                }
                Err(failure)
            }
        }
    }

    async fn record(&self, account_id: i64, id: i64, email: InvoiceEmail) -> DomainResult<()> {
        self.repository.record_email(account_id, id, &email).await?;
        Ok(())
    }

    fn compose(&self, document: &InvoiceDocument, to: &str) -> EmailMessage {
        let rendered = self.renderer.render(document);
        let number = document.view.invoice.invoice_number.trim();
        let issuer = document.settings.issuer_name.trim();
        let (word, greeting, closing) = match document.settings.locale {
            Language::Es => ("Factura", "Adjuntamos la factura", "Gracias."),
            Language::En => ("Invoice", "Please find attached invoice", "Thank you."),
        };
        let subject = if issuer.is_empty() {
            format!("{word} {number}")
        } else {
            format!("{word} {number} — {issuer}")
        };
        let body = format!("{greeting} {number}.\n\n{closing}\n");
        EmailMessage {
            to: to.to_string(),
            subject,
            body,
            attachment: Some(EmailAttachment {
                file_name: rendered.file_name,
                content_type: rendered.content_type,
                bytes: rendered.bytes,
            }),
        }
    }
}

/// What is stored (and shown) about a failed attempt: the already redacted
/// delivery reason, or the error code when there is none.
fn describe(failure: &Failure) -> String {
    let text = failure
        .param(ErrorParam::Reason)
        .filter(|reason| !reason.is_empty())
        .map_or_else(|| failure.code.as_str().to_string(), str::to_string);
    text.chars().take(MAX_ERROR_LEN).collect()
}
