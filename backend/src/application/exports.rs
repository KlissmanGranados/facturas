//! Queued invoice exports: requests and management for users, and the
//! worker that turns queued jobs into archives on disk.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use chrono::Utc;

use crate::domain::export::retention;

use crate::domain::client::Client;
use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::export::{Export, ExportStatus, NewExport, distinct, export_stamp};
use crate::domain::invoice::InvoiceDirection;
use crate::domain::user::User;

use super::access::AccessService;
use super::invoices::InvoiceDocument;
use super::ports::{
    AttachmentRepository, ClientRepository, ExportArchiver, ExportBundle, ExportQueue,
    ExportRepository, ExportedInvoice, InvoiceRepository, InvoiceView, SettingsRepository,
};

/// Upper bound of invoices in one export.
pub const MAX_EXPORT_INVOICES: usize = 500;
/// How long a claimed job may run before another worker may take it over.
pub const EXPORT_LEASE_SECONDS: i64 = 600;

pub struct ExportService {
    access: Arc<AccessService>,
    invoices: Arc<dyn InvoiceRepository>,
    exports: Arc<dyn ExportRepository>,
    settings: Arc<dyn SettingsRepository>,
    archiver: Arc<dyn ExportArchiver>,
    queue: Arc<dyn ExportQueue>,
}

impl ExportService {
    pub fn new(
        access: Arc<AccessService>,
        invoices: Arc<dyn InvoiceRepository>,
        exports: Arc<dyn ExportRepository>,
        settings: Arc<dyn SettingsRepository>,
        archiver: Arc<dyn ExportArchiver>,
        queue: Arc<dyn ExportQueue>,
    ) -> Self {
        Self {
            access,
            invoices,
            exports,
            settings,
            archiver,
            queue,
        }
    }

    /// Validates the selection and queues it. Readers may export. Asking
    /// again for the same selection while it is processing returns the same
    /// job.
    pub async fn request(
        &self,
        actor: &User,
        account_id: i64,
        invoice_ids: &[i64],
        direction: InvoiceDirection,
        local_timestamp: Option<&str>,
    ) -> DomainResult<Export> {
        self.access.require_read(actor, account_id).await?;
        let ids = distinct(invoice_ids);
        if ids.is_empty() {
            return Err(ErrorCode::InvoiceExportEmpty.into());
        }
        if ids.len() > MAX_EXPORT_INVOICES {
            return Err(Failure::new(ErrorCode::InvoiceExportTooMany)
                .with(ErrorParam::Max, MAX_EXPORT_INVOICES));
        }
        let stamp = export_stamp(local_timestamp, Utc::now().naive_utc())?;
        let found = self.invoices.find_many(account_id, &ids).await?;
        if found.len() != ids.len() || found.iter().any(|view| view.invoice.direction != direction)
        {
            return Err(ErrorCode::InvoiceNotFound.into());
        }
        let language = self
            .settings
            .find(account_id)
            .await?
            .unwrap_or_default()
            .locale;
        let export = self
            .exports
            .enqueue(&NewExport::new(
                account_id, actor.id, direction, &ids, language, stamp,
            ))
            .await?;
        self.queue.wake();
        Ok(export)
    }

    /// The actor's own exports of the account, newest first.
    pub async fn list(&self, actor: &User, account_id: i64) -> DomainResult<Vec<Export>> {
        self.access.require_read(actor, account_id).await?;
        self.exports.list(account_id, actor.id).await
    }

    pub async fn get(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<Export> {
        self.access.require_read(actor, account_id).await?;
        self.exports
            .find(account_id, actor.id, id)
            .await?
            .ok_or(Failure::new(ErrorCode::ExportNotFound))
    }

    /// The export, only once its file is ready.
    pub async fn download(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<Export> {
        let export = self.get(actor, account_id, id).await?;
        match export.status() {
            ExportStatus::Finished => Ok(export),
            ExportStatus::Processing => Err(ErrorCode::ExportNotReady.into()),
            ExportStatus::Failed => Err(ErrorCode::ExportFailed.into()),
            ExportStatus::Expired => Err(ErrorCode::ExportExpired.into()),
        }
    }

    /// Removes the job and its file; a job still running is cancelled.
    pub async fn delete(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<()> {
        self.access.require_read(actor, account_id).await?;
        if !self.exports.delete(account_id, actor.id, id).await? {
            return Err(ErrorCode::ExportNotFound.into());
        }
        if let Err(failure) = self.archiver.remove(id).await {
            tracing::warn!(code = %failure.code, detail = ?failure.detail, "export file left behind");
        }
        Ok(())
    }
}

pub struct ExportWorker {
    exports: Arc<dyn ExportRepository>,
    invoices: Arc<dyn InvoiceRepository>,
    clients: Arc<dyn ClientRepository>,
    settings: Arc<dyn SettingsRepository>,
    attachments: Arc<dyn AttachmentRepository>,
    archiver: Arc<dyn ExportArchiver>,
}

impl ExportWorker {
    pub fn new(
        exports: Arc<dyn ExportRepository>,
        invoices: Arc<dyn InvoiceRepository>,
        clients: Arc<dyn ClientRepository>,
        settings: Arc<dyn SettingsRepository>,
        attachments: Arc<dyn AttachmentRepository>,
        archiver: Arc<dyn ExportArchiver>,
    ) -> Self {
        Self {
            exports,
            invoices,
            clients,
            settings,
            attachments,
            archiver,
        }
    }

    /// Processes at most one job; `false` when the queue was empty. Running
    /// a job again (after a crash or an expired lease) rewrites the same
    /// file, and a job deleted meanwhile leaves nothing behind.
    pub async fn run_once(&self) -> DomainResult<bool> {
        let Some(job) = self.exports.claim(EXPORT_LEASE_SECONDS).await? else {
            return Ok(false);
        };
        let attempt = job.attempts;
        let outcome = match self.bundle(&job).await {
            Ok(Some(bundle)) => self.archiver.write(bundle).await,
            Ok(None) => Err(ErrorCode::ExportInvoicesMissing.into()),
            Err(failure) => Err(failure),
        };
        match outcome {
            Ok(size) => {
                // False when this attempt lost the job (deleted meanwhile, or
                // taken over after its lease expired): its file is useless.
                if !self.exports.complete(job.id, attempt, size).await?
                    && let Err(failure) = self.archiver.remove_attempt(job.id, attempt).await
                {
                    tracing::warn!(code = %failure.code, "file of a lost export attempt left behind");
                }
            }
            Err(failure) => {
                tracing::warn!(export_id = job.id, attempt, code = %failure.code, detail = ?failure.detail, "export attempt failed");
                let retry = failure.code == ErrorCode::InternalUnexpected;
                self.exports
                    .fail(job.id, attempt, failure.code, retry)
                    .await?;
            }
        }
        Ok(true)
    }

    /// Expires every export finished more than the retention period ago and
    /// deletes its files, then removes files of attempts that died. Returns
    /// how many exports expired.
    pub async fn expire_due(&self) -> DomainResult<usize> {
        let expired = self.exports.expire(Utc::now() - retention()).await?;
        for id in &expired {
            if let Err(failure) = self.archiver.remove(*id).await {
                tracing::warn!(export_id = id, code = %failure.code, "file of an expired export left behind");
            }
        }
        let partials = self.archiver.sweep_partials().await?;
        if !expired.is_empty() || partials > 0 {
            tracing::info!(expired = expired.len(), partials, "export files cleaned up");
        }
        Ok(expired.len())
    }

    /// The invoices that still exist, in request order; `None` if none do.
    async fn bundle(&self, job: &Export) -> DomainResult<Option<ExportBundle>> {
        let owner = job.owner_id;
        let mut views: HashMap<i64, InvoiceView> = self
            .invoices
            .find_many(owner, &job.invoice_ids)
            .await?
            .into_iter()
            .map(|view| (view.invoice.id, view))
            .collect();
        let settings = self.settings.find(owner).await?.unwrap_or_default();
        let mut clients: HashMap<i64, Option<Client>> = HashMap::new();
        let mut invoices = Vec::new();
        for id in &job.invoice_ids {
            let Some(view) = views.remove(id) else {
                continue;
            };
            let client_id = view.invoice.client_id;
            if let Entry::Vacant(slot) = clients.entry(client_id) {
                slot.insert(self.clients.find(owner, client_id).await?);
            }
            invoices.push(ExportedInvoice {
                attachments: self.attachments.list_stored(owner, *id).await?,
                document: InvoiceDocument {
                    view,
                    client: clients.get(&client_id).cloned().flatten(),
                    settings: settings.clone(),
                },
            });
        }
        if invoices.is_empty() {
            return Ok(None);
        }
        Ok(Some(ExportBundle {
            export_id: job.id,
            attempt: job.attempts,
            direction: job.direction,
            settings,
            stamp: job.stamp,
            invoices,
        }))
    }
}
