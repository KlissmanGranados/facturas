use std::sync::Arc;

use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::invoice::{EmailMode, InvoiceDirection, InvoiceEmail, InvoiceStatus};
use crate::domain::recipients::normalize_recipients;
use crate::domain::settings::Language;
use crate::domain::user::User;

use super::access::AccessService;
use super::invoices::{InvoiceDocument, InvoiceService};
use super::ports::{
    AttachmentRepository, Clock, EmailAttachment, EmailMessage, FileStorage, InvoiceRenderer,
    InvoiceRepository, InvoiceView,
};
use super::smtp::SmtpService;

const MAX_ERROR_LEN: usize = 500;
/// How long a send holds its claim on the invoice before another may take it.
const CLAIM_LEASE: chrono::Duration = chrono::Duration::minutes(2);
/// Largest total (invoice PDF plus flagged files) one email may carry.
pub const MAX_EMAIL_ATTACHMENT_BYTES: u64 = 20 * 1024 * 1024;
const BYTES_PER_MB: f64 = 1024.0 * 1024.0;
const DATE_FORMAT: &str = "%Y-%m-%d";

/// Emails an issued invoice, as a PDF, to the client's billing address
/// through the account's mailer.
pub struct InvoiceMailService {
    access: Arc<AccessService>,
    invoices: Arc<InvoiceService>,
    repository: Arc<dyn InvoiceRepository>,
    smtp: Arc<SmtpService>,
    renderer: Arc<dyn InvoiceRenderer>,
    attachments: Arc<dyn AttachmentRepository>,
    storage: Arc<dyn FileStorage>,
    clock: Arc<dyn Clock>,
}

impl InvoiceMailService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        access: Arc<AccessService>,
        invoices: Arc<InvoiceService>,
        repository: Arc<dyn InvoiceRepository>,
        smtp: Arc<SmtpService>,
        renderer: Arc<dyn InvoiceRenderer>,
        attachments: Arc<dyn AttachmentRepository>,
        storage: Arc<dyn FileStorage>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            access,
            invoices,
            repository,
            smtp,
            renderer,
            attachments,
            storage,
            clock,
        }
    }

    /// Manual send: allowed once per invoice; a failed attempt may be retried.
    /// `sender_id` picks the mail sender (it must be the account's); without
    /// it the template's sender, else the account's default, else the
    /// server's SMTP is used.
    pub async fn send(
        &self,
        actor: &User,
        account_id: i64,
        invoice_id: i64,
        sender_id: Option<i64>,
    ) -> DomainResult<InvoiceView> {
        self.access.require_owner(actor, account_id).await?;
        if let Some(sender_id) = sender_id {
            self.smtp.ensure_sender(account_id, sender_id).await?;
        }
        self.dispatch(account_id, invoice_id, EmailMode::Manual, sender_id)
            .await
    }

    /// Automatic send for the scheduled generator (no actor). An invoice
    /// that was already emailed is returned untouched, never sent twice.
    pub async fn send_automatic(
        &self,
        account_id: i64,
        invoice_id: i64,
    ) -> DomainResult<InvoiceView> {
        self.dispatch(account_id, invoice_id, EmailMode::Automatic, None)
            .await
    }

    async fn dispatch(
        &self,
        account_id: i64,
        invoice_id: i64,
        mode: EmailMode,
        explicit_sender: Option<i64>,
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
        // Explicit choice, else the generating template's sender; `None`
        // leaves the account's default (then the server's SMTP) to resolve.
        let sender_id = explicit_sender.or(document.view.email_sender_id);
        let recipient = document
            .client
            .as_ref()
            .map(|client| client.billing_email.trim().to_string())
            .filter(|email| !email.is_empty())
            .ok_or_else(|| {
                Failure::new(ErrorCode::InvoiceBillingEmailMissing)
                    .with(ErrorParam::Name, &document.view.client_name)
            })?;
        // Built before claiming: an oversized or unreadable set fails fast
        // and leaves the invoice untouched.
        let message = self
            .compose(account_id, invoice_id, &document, &recipient)
            .await?;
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
            .send_claimed(account_id, invoice_id, mode, sender_id, message)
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
        sender_id: Option<i64>,
        message: EmailMessage,
    ) -> DomainResult<InvoiceView> {
        let recipient = message.to.clone();
        match self.smtp.deliver(account_id, sender_id, message).await {
            Ok(used_sender) => {
                self.record(
                    account_id,
                    invoice_id,
                    InvoiceEmail {
                        emailed_at: Some(self.clock.now()),
                        emailed_to: Some(recipient),
                        mode: Some(mode),
                        error: None,
                        sender_id: used_sender,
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
                            sender_id: None,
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

    async fn compose(
        &self,
        account_id: i64,
        invoice_id: i64,
        document: &InvoiceDocument,
        to: &str,
    ) -> DomainResult<EmailMessage> {
        let rendered = self.renderer.render(document);
        let flagged: Vec<_> = self
            .attachments
            .list_stored(account_id, invoice_id)
            .await?
            .into_iter()
            .filter(|stored| stored.attachment.send_by_email)
            .collect();
        let pdf_bytes = u64::try_from(rendered.bytes.len()).map_err(Failure::internal)?;
        let total = flagged.iter().fold(pdf_bytes, |sum, stored| {
            sum.saturating_add(u64::try_from(stored.attachment.size_bytes).unwrap_or_default())
        });
        if total > MAX_EMAIL_ATTACHMENT_BYTES {
            return Err(Failure::new(ErrorCode::InvoiceEmailAttachmentsTooLarge)
                .with(ErrorParam::Actual, megabytes(total))
                .with(ErrorParam::Max, megabytes(MAX_EMAIL_ATTACHMENT_BYTES)));
        }
        let mut attachments = vec![EmailAttachment {
            file_name: rendered.file_name,
            content_type: rendered.content_type,
            bytes: rendered.bytes,
        }];
        for stored in flagged {
            attachments.push(EmailAttachment {
                file_name: stored.attachment.file_name,
                content_type: stored.attachment.content_type,
                bytes: self.storage.read(&stored.stored_name).await?,
            });
        }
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
        Ok(EmailMessage {
            to: to.to_string(),
            cc: normalize_recipients(&document.view.email_cc, &[to])?,
            bcc: normalize_recipients(&document.view.email_bcc, &[to])?,
            subject,
            body,
            attachments,
        })
    }
}

/// Human-readable size, e.g. `20.0 MB`.
#[allow(clippy::cast_precision_loss)]
fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / BYTES_PER_MB)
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
