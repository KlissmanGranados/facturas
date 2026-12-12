use std::sync::Arc;

use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::invoice::{EmailMode, InvoiceDirection, InvoiceEmail, InvoiceStatus};
use crate::domain::mail_template::{InvoiceFacts, MailTemplate, MailValues, render_mail};
use crate::domain::recipients::normalize_recipients;
use crate::domain::settings::Language;
use crate::domain::user::User;

use super::access::AccessService;
use super::blocking;
use super::invoices::{InvoiceDocument, InvoiceService};
use super::ports::{
    AttachmentRepository, Clock, EmailAttachment, EmailMessage, FileStorage, InvoiceRenderer,
    InvoiceRepository, InvoiceView, MailTemplateRepository,
};
use super::smtp::SmtpService;

const MAX_ERROR_LEN: usize = 500;
/// How long a send holds its claim on the invoice before another may take it.
/// It must outlast [`DELIVERY_DEADLINE`] plus the time spent storing the
/// outcome, so a send that is still alive is never overtaken by another.
const CLAIM_LEASE: chrono::Duration = chrono::Duration::minutes(10);
/// The longest one delivery may take; past it the attempt is a failure.
const DELIVERY_DEADLINE: std::time::Duration = std::time::Duration::from_secs(300);
/// Pauses between the attempts to store a delivered email's outcome.
const RECORD_RETRY_PAUSES: [std::time::Duration; 2] = [
    std::time::Duration::from_millis(200),
    std::time::Duration::from_secs(1),
];
/// Largest total (invoice PDF plus flagged files) one email may carry.
pub const MAX_EMAIL_ATTACHMENT_BYTES: u64 = 20 * 1024 * 1024;
const BYTES_PER_MB: f64 = 1024.0 * 1024.0;
const DATE_FORMAT: &str = "%Y-%m-%d";

/// What a manual send picks; each omitted choice falls back to the recurring
/// template's, then the account's default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SendChoice {
    pub sender_id: Option<i64>,
    pub mail_template_id: Option<i64>,
    /// Sends although a previous attempt is unconfirmed (it may have reached
    /// the client). Only a manual send carries it; it never gets past an
    /// already emailed invoice nor a send under way.
    pub confirm_resend: bool,
}

/// A bare sender id is a choice of sender only.
impl From<Option<i64>> for SendChoice {
    fn from(sender_id: Option<i64>) -> Self {
        Self {
            sender_id,
            mail_template_id: None,
            confirm_resend: false,
        }
    }
}

/// Emails an issued invoice, as a PDF, to the client's billing address
/// through the account's mailer.
pub struct InvoiceMailService {
    access: Arc<AccessService>,
    invoices: Arc<InvoiceService>,
    repository: Arc<dyn InvoiceRepository>,
    smtp: Arc<SmtpService>,
    templates: Arc<dyn MailTemplateRepository>,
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
        templates: Arc<dyn MailTemplateRepository>,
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
            templates,
            renderer,
            attachments,
            storage,
            clock,
        }
    }

    /// Manual send: allowed once per invoice; a failed attempt the mail
    /// server answered may be retried. An invoice whose previous attempt is
    /// unconfirmed (it may have been delivered without being recorded) is
    /// refused with `invoice.email_unconfirmed` unless `choice.confirm_resend`.
    /// `choice.sender_id` picks the mail sender (it must be the account's);
    /// without it the recurring template's sender, else the account's
    /// default, else the server's SMTP is used. `choice.mail_template_id`
    /// picks the email template (it must be the account's); without it the
    /// recurring template's, else the account's default, else the built-in
    /// generic text.
    pub async fn send(
        &self,
        actor: &User,
        account_id: i64,
        invoice_id: i64,
        choice: impl Into<SendChoice>,
    ) -> DomainResult<InvoiceView> {
        let choice = choice.into();
        self.access.require_write(actor, account_id).await?;
        if let Some(sender_id) = choice.sender_id {
            self.smtp.ensure_sender(account_id, sender_id).await?;
        }
        if let Some(template_id) = choice.mail_template_id
            && self
                .templates
                .find(account_id, template_id)
                .await?
                .is_none()
        {
            return Err(ErrorCode::MailTemplateNotFound.into());
        }
        self.dispatch(account_id, invoice_id, EmailMode::Manual, choice)
            .await
    }

    /// Automatic send for the scheduled generator (no actor). An invoice
    /// that was already emailed is returned untouched, never sent twice; one
    /// whose previous attempt is unconfirmed is never sent (it fails with
    /// `invoice.email_unconfirmed`: a person decides).
    pub async fn send_automatic(
        &self,
        account_id: i64,
        invoice_id: i64,
    ) -> DomainResult<InvoiceView> {
        self.dispatch(
            account_id,
            invoice_id,
            EmailMode::Automatic,
            SendChoice::default(),
        )
        .await
    }

    async fn dispatch(
        &self,
        account_id: i64,
        invoice_id: i64,
        mode: EmailMode,
        choice: SendChoice,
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
        // A previous attempt may have been delivered without being recorded
        // and nothing is sending now: a person decides whether to send again.
        // Checked here to fail before composing, and again, atomically, by
        // the claim.
        if !choice.confirm_resend && document.view.email.is_unconfirmed(self.clock.now()) {
            return Err(ErrorCode::InvoiceEmailUnconfirmed.into());
        }
        // Explicit choice, else the generating template's sender; `None`
        // leaves the account's default (then the server's SMTP) to resolve.
        let sender_id = choice.sender_id.or(document.view.email_sender_id);
        let template = self
            .select_template(account_id, &document, choice.mail_template_id)
            .await?;
        let recipient = document
            .client
            .as_ref()
            .map(|client| client.billing_email.trim().to_string())
            .filter(|email| !email.is_empty())
            .ok_or_else(|| {
                Failure::new(ErrorCode::InvoiceBillingEmailMissing)
                    .with(ErrorParam::Name, &document.view.client_name)
            })?;
        // Nothing to send fails before anything is claimed or recorded.
        if !self
            .has_something_to_send(account_id, invoice_id, &document)
            .await?
        {
            return Err(ErrorCode::InvoiceEmailNothingToSend.into());
        }
        // Built before claiming: an oversized or unreadable set fails fast
        // and leaves the invoice untouched.
        let message = self
            .compose(
                account_id,
                invoice_id,
                &document,
                &recipient,
                template.as_ref(),
                sender_id,
            )
            .await?;
        let now = self.clock.now();
        let claimed = self
            .repository
            .claim_email(
                account_id,
                invoice_id,
                now,
                now + CLAIM_LEASE,
                choice.confirm_resend,
            )
            .await?;
        if !claimed {
            // Someone finished in between, a send is under way, or an earlier
            // attempt turned out unconfirmed in between.
            let email = self
                .invoices
                .load_document(account_id, invoice_id)
                .await?
                .view
                .email;
            return match (email.emailed_at, mode) {
                (Some(at), EmailMode::Manual) => {
                    Err(Failure::new(ErrorCode::InvoiceAlreadyEmailed)
                        .with(ErrorParam::Date, at.format(DATE_FORMAT)))
                }
                (Some(_), EmailMode::Automatic) => {
                    self.invoices.get_unchecked(account_id, invoice_id).await
                }
                (None, _) if email.is_unconfirmed(self.clock.now()) => {
                    Err(ErrorCode::InvoiceEmailUnconfirmed.into())
                }
                (None, _) => Err(ErrorCode::InvoiceEmailInProgress.into()),
            };
        }
        let (outcome, keep_claim) = self
            .send_claimed(
                account_id,
                invoice_id,
                mode,
                sender_id,
                template.as_ref().map(|template| template.id),
                message,
            )
            .await;
        // A delivered email whose outcome could not be stored, and one whose
        // delivery timed out (the message may have left), keep their claim
        // and their attempt marker: releasing them would let a retry deliver
        // the same email again. Whatever the claim's fate, the marker leaves
        // the invoice unconfirmed once the claim lapses.
        if outcome.is_err() && !keep_claim {
            // `record_email` frees the claim when it stores an outcome; this
            // covers every path that did not get that far (the message never
            // reached the mail server, so the marker goes too).
            let _ = self
                .repository
                .release_email_claim(account_id, invoice_id)
                .await;
        }
        outcome
    }

    /// Delivers the claimed email and stores the outcome. The flag tells
    /// whether the claim must be kept: the email was delivered (whatever came
    /// of storing it) or its delivery ended with an unknown outcome.
    async fn send_claimed(
        &self,
        account_id: i64,
        invoice_id: i64,
        mode: EmailMode,
        sender_id: Option<i64>,
        template_id: Option<i64>,
        message: EmailMessage,
    ) -> (DomainResult<InvoiceView>, bool) {
        let recipient = message.to.clone();
        let delivery = tokio::time::timeout(
            DELIVERY_DEADLINE,
            self.smtp.deliver(account_id, sender_id, message),
        )
        .await;
        // Past the deadline the message may have left: unknown outcome. The
        // transport reports the same for a connection lost after the body
        // or a reply it could not read (`Failure::outcome_unknown`).
        let timed_out = delivery.is_err();
        let delivery = delivery.unwrap_or_else(|_| Err(ErrorCode::EmailSendFailed.into()));
        match delivery {
            Ok(used_sender) => {
                let email = InvoiceEmail {
                    emailed_at: Some(self.clock.now()),
                    emailed_to: Some(recipient),
                    mode: Some(mode),
                    error: None,
                    sender_id: used_sender,
                    template_id,
                    ..InvoiceEmail::default()
                };
                if let Err(failure) = self.record_delivered(account_id, invoice_id, &email).await {
                    return (Err(failure), true);
                }
                (
                    self.invoices.get_unchecked(account_id, invoice_id).await,
                    true,
                )
            }
            Err(failure) => {
                // Only a failure that says so, or the deadline, leaves the
                // outcome unknown; any other failure is a refusal.
                let may_have_left = timed_out || failure.outcome_unknown;
                if failure.code != ErrorCode::SmtpNotConfigured {
                    // The failure and its text are stored either way. A refusal
                    // the server answered is definite, so the attempt marker
                    // goes with it. When the message may have left (the
                    // deadline, a connection lost after the body, a reply
                    // that could not be read) the marker stays, and with the
                    // claim freed by this very statement the invoice is
                    // unconfirmed at once (no second claim is needed to hold
                    // off a resend).
                    let recorded = self
                        .record(
                            account_id,
                            invoice_id,
                            InvoiceEmail {
                                error: Some(describe(&failure)),
                                ..InvoiceEmail::default()
                            },
                            may_have_left,
                        )
                        .await;
                    if let Err(record_failure) = recorded {
                        return (Err(record_failure), may_have_left);
                    }
                }
                (Err(failure), may_have_left)
            }
        }
    }

    /// Stores that the email went out, trying a few times: it is already
    /// delivered, so the outcome is worth a short wait.
    async fn record_delivered(
        &self,
        account_id: i64,
        id: i64,
        email: &InvoiceEmail,
    ) -> DomainResult<()> {
        let mut pauses = RECORD_RETRY_PAUSES.iter();
        loop {
            // Delivered and recorded: the outcome is definite, marker cleared.
            match self.record(account_id, id, email.clone(), false).await {
                Ok(()) => return Ok(()),
                Err(failure) => match pauses.next() {
                    Some(pause) => {
                        tracing::warn!(
                            invoice_id = id,
                            code = %failure.code,
                            "delivered email not recorded yet; retrying"
                        );
                        tokio::time::sleep(*pause).await;
                    }
                    None => {
                        tracing::error!(
                            invoice_id = id,
                            code = %failure.code,
                            "email delivered but its delivery could not be recorded"
                        );
                        return Err(failure);
                    }
                },
            }
        }
    }

    async fn record(
        &self,
        account_id: i64,
        id: i64,
        email: InvoiceEmail,
        message_may_have_left: bool,
    ) -> DomainResult<()> {
        self.repository
            .record_email(account_id, id, &email, message_may_have_left)
            .await?;
        Ok(())
    }

    /// The template an email goes out with: the explicit one, else the
    /// recurring template's, else the account's default; `None` is the
    /// built-in generic text.
    async fn select_template(
        &self,
        account_id: i64,
        document: &InvoiceDocument,
        explicit: Option<i64>,
    ) -> DomainResult<Option<MailTemplate>> {
        if let Some(id) = explicit.or(document.view.email_template_id)
            && let Some(template) = self.templates.find(account_id, id).await?
        {
            return Ok(Some(template));
        }
        self.templates.find_default(account_id).await
    }

    /// The PDF (when the note includes it) or at least one attachment marked
    /// to be emailed.
    async fn has_something_to_send(
        &self,
        account_id: i64,
        invoice_id: i64,
        document: &InvoiceDocument,
    ) -> DomainResult<bool> {
        if document.view.invoice.attach_pdf {
            return Ok(true);
        }
        Ok(self
            .attachments
            .list_stored(account_id, invoice_id)
            .await?
            .iter()
            .any(|stored| stored.attachment.send_by_email))
    }

    async fn compose(
        &self,
        account_id: i64,
        invoice_id: i64,
        document: &InvoiceDocument,
        to: &str,
        template: Option<&MailTemplate>,
        sender_id: Option<i64>,
    ) -> DomainResult<EmailMessage> {
        let flagged: Vec<_> = self
            .attachments
            .list_stored(account_id, invoice_id)
            .await?
            .into_iter()
            .filter(|stored| stored.attachment.send_by_email)
            .collect();
        let attach_pdf = document.view.invoice.attach_pdf;
        // Rendering is costly: only done when the PDF goes with the email.
        let rendered = if attach_pdf {
            let renderer = self.renderer.clone();
            let document = document.clone();
            Some(blocking::render(move || renderer.render(&document)).await?)
        } else {
            None
        };
        let pdf_bytes = match &rendered {
            Some(rendered) => u64::try_from(rendered.bytes.len()).map_err(Failure::internal)?,
            None => 0,
        };
        let total = flagged.iter().fold(pdf_bytes, |sum, stored| {
            sum.saturating_add(u64::try_from(stored.attachment.size_bytes).unwrap_or_default())
        });
        if total > MAX_EMAIL_ATTACHMENT_BYTES {
            return Err(Failure::new(ErrorCode::InvoiceEmailAttachmentsTooLarge)
                .with(ErrorParam::Actual, megabytes(total))
                .with(ErrorParam::Max, megabytes(MAX_EMAIL_ATTACHMENT_BYTES)));
        }
        let mut attachments = Vec::new();
        if let Some(rendered) = rendered {
            attachments.push(EmailAttachment {
                file_name: rendered.file_name,
                content_type: rendered.content_type,
                bytes: rendered.bytes,
            });
        }
        for stored in flagged {
            attachments.push(EmailAttachment {
                file_name: stored.attachment.file_name,
                content_type: stored.attachment.content_type,
                bytes: self.storage.read(&stored.stored_name).await?,
            });
        }
        let (subject, body) = match template {
            Some(template) => {
                let sender_name = self.smtp.sender_display_name(account_id, sender_id).await?;
                let view = &document.view;
                let values = MailValues::of_invoice(&InvoiceFacts {
                    invoice: &view.invoice,
                    client_name: &view.client_name,
                    client_document_type: &view.client_document_type,
                    client_document_number: &view.client_document_number,
                    issuer_name: &document.settings.issuer_name,
                    sender_name: &sender_name,
                    language: document.settings.locale,
                });
                let mail = render_mail(&template.subject, &template.body, &values);
                (mail.subject, mail.body)
            }
            None => generic_text(document),
        };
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

/// The built-in subject and body, used when the account has no template.
fn generic_text(document: &InvoiceDocument) -> (String, String) {
    let number = document.view.invoice.invoice_number.trim();
    let issuer = document.settings.issuer_name.trim();
    let (word, greeting, closing) = match document.settings.locale {
        Language::Es => ("Nota de cobro", "Adjuntamos la nota de cobro", "Gracias."),
        Language::En => (
            "Collection note",
            "Please find attached collection note",
            "Thank you.",
        ),
    };
    let subject = if issuer.is_empty() {
        format!("{word} {number}")
    } else {
        format!("{word} {number} — {issuer}")
    };
    let body = format!("{greeting} {number}.\n\n{closing}\n");
    (subject, body)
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
