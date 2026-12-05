//! Queued invoice exports: requests and management for users, and the
//! worker that turns queued jobs into archives on disk.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use chrono::Utc;

use crate::domain::export::retention;

use crate::domain::client::Client;
use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::export::{Export, ExportKind, ExportStatus, NewExport, distinct, export_stamp};
use crate::domain::invoice::InvoiceDirection;
use crate::domain::statement::{BankMovement, MAX_MOVEMENT_LIMIT, MovementFilterInput};
use crate::domain::user::User;

use super::access::AccessService;
use super::invoices::InvoiceDocument;
use super::ports::{
    AttachmentRepository, BankAccountRepository, ClientRepository, ExportArchiver, ExportBundle,
    ExportQueue, ExportRepository, ExportedInvoice, InvoiceRepository, InvoiceView,
    SettingsRepository, StatementRepository,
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
    statements: Arc<dyn StatementRepository>,
    archiver: Arc<dyn ExportArchiver>,
    queue: Arc<dyn ExportQueue>,
}

impl ExportService {
    pub fn new(
        access: Arc<AccessService>,
        invoices: Arc<dyn InvoiceRepository>,
        exports: Arc<dyn ExportRepository>,
        settings: Arc<dyn SettingsRepository>,
        statements: Arc<dyn StatementRepository>,
        archiver: Arc<dyn ExportArchiver>,
        queue: Arc<dyn ExportQueue>,
    ) -> Self {
        Self {
            access,
            invoices,
            exports,
            settings,
            statements,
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
        self.request_with_kind(
            actor,
            account_id,
            invoice_ids,
            direction,
            local_timestamp,
            ExportKind::InvoiceZip,
            None,
        )
        .await
    }

    pub async fn request_with_kind(
        &self,
        actor: &User,
        account_id: i64,
        invoice_ids: &[i64],
        direction: InvoiceDirection,
        local_timestamp: Option<&str>,
        kind: ExportKind,
        requested_file_name: Option<&str>,
    ) -> DomainResult<Export> {
        self.access.require_read(actor, account_id).await?;
        if kind == ExportKind::MovementCsv {
            return Err(ErrorCode::RequestMalformedJson.into());
        }
        let ids = distinct(invoice_ids);
        if ids.is_empty() {
            return Err(ErrorCode::InvoiceExportEmpty.into());
        }
        if ids.len() > MAX_EXPORT_INVOICES {
            return Err(Failure::new(ErrorCode::InvoiceExportTooMany)
                .with(ErrorParam::Max, MAX_EXPORT_INVOICES));
        }
        if kind == ExportKind::InvoicePdf && ids.len() != 1 {
            return Err(ErrorCode::RequestMalformedJson.into());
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
            .enqueue(&NewExport::for_invoices(
                account_id,
                actor.id,
                kind,
                direction,
                &ids,
                language,
                stamp,
                requested_file_name,
            ))
            .await?;
        self.queue.wake();
        Ok(export)
    }

    pub async fn request_movements(
        &self,
        actor: &User,
        account_id: i64,
        movement_ids: Option<&[i64]>,
        filter_input: Option<&MovementFilterInput>,
        file_name: &str,
    ) -> DomainResult<Export> {
        self.access.require_read(actor, account_id).await?;
        if movement_ids.is_some() == filter_input.is_some() || file_name.trim().is_empty() {
            return Err(ErrorCode::RequestMalformedJson.into());
        }
        let stamp = export_stamp(None, Utc::now().naive_utc())?;
        let request = if let Some(movement_ids) = movement_ids {
            let ids = distinct(movement_ids);
            if ids.is_empty() {
                return Err(ErrorCode::RequestMalformedJson.into());
            }
            for id in &ids {
                if self
                    .statements
                    .find_movement(account_id, *id)
                    .await?
                    .is_none()
                {
                    return Err(ErrorCode::BankMovementNotFound.into());
                }
            }
            NewExport::for_movements(account_id, actor.id, &ids, file_name, stamp)
        } else {
            let mut query = filter_input.unwrap().clone();
            query.limit = Some(MAX_MOVEMENT_LIMIT);
            query.offset = Some(0);
            let mut filter = query.prepare()?;
            filter.limit = MAX_MOVEMENT_LIMIT;
            filter.offset = 0;
            NewExport::for_movement_filter(account_id, actor.id, filter, file_name, stamp)
        };
        let export = self.exports.enqueue(&request).await?;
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
    bank_accounts: Arc<dyn BankAccountRepository>,
    statements: Arc<dyn StatementRepository>,
    archiver: Arc<dyn ExportArchiver>,
}

impl ExportWorker {
    pub fn new(
        exports: Arc<dyn ExportRepository>,
        invoices: Arc<dyn InvoiceRepository>,
        clients: Arc<dyn ClientRepository>,
        settings: Arc<dyn SettingsRepository>,
        attachments: Arc<dyn AttachmentRepository>,
        bank_accounts: Arc<dyn BankAccountRepository>,
        statements: Arc<dyn StatementRepository>,
        archiver: Arc<dyn ExportArchiver>,
    ) -> Self {
        Self {
            exports,
            invoices,
            clients,
            settings,
            attachments,
            bank_accounts,
            statements,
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
        let outcome = if job.kind == ExportKind::MovementCsv && job.movement_filter.is_some() {
            self.write_filtered_movements(&job).await
        } else {
            match self.bundle(&job).await {
                Ok(Some(bundle)) => self
                    .archiver
                    .write(bundle)
                    .await
                    .map(|size| (size, job.record_count)),
                Ok(None) => Err(match job.kind {
                    ExportKind::MovementCsv => ErrorCode::BankMovementNotFound.into(),
                    _ => ErrorCode::ExportInvoicesMissing.into(),
                }),
                Err(failure) => Err(failure),
            }
        };
        match outcome {
            Ok((size, record_count)) => {
                // False when this attempt lost the job (deleted meanwhile, or
                // taken over after its lease expired): its file is useless.
                if !self
                    .exports
                    .complete(job.id, attempt, size, record_count)
                    .await?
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

    async fn write_filtered_movements(&self, job: &Export) -> DomainResult<(i64, i64)> {
        let settings = self.settings.find(job.owner_id).await?.unwrap_or_default();
        let bundle = ExportBundle {
            export_id: job.id,
            attempt: job.attempts,
            kind: job.kind,
            direction: job.direction,
            settings,
            stamp: job.stamp,
            invoices: Vec::new(),
            movements: Vec::new(),
            bank_accounts: Vec::new(),
        };
        let mut filter = job
            .movement_filter
            .clone()
            .ok_or_else(|| Failure::internal("filtered movement export has no filter"))?;
        filter.limit = MAX_MOVEMENT_LIMIT;
        filter.offset = 0;
        let page_size = usize::try_from(filter.limit).map_err(Failure::internal)?;
        let mut writer = self.archiver.begin_movement_csv(bundle).await?;
        let mut record_count = 0i64;

        loop {
            let movements = match self.statements.list_movements(job.owner_id, &filter).await {
                Ok(movements) => movements,
                Err(failure) => {
                    if let Err(cleanup) = writer.abort().await {
                        tracing::warn!(export_id = job.id, code = %cleanup.code, "failed to discard movement export part");
                    }
                    return Err(failure);
                }
            };
            if movements.is_empty() {
                break;
            }

            let mut accounts = HashMap::with_capacity(movements.len());
            for movement in &movements {
                if let Entry::Vacant(slot) = accounts.entry(movement.bank_account_id) {
                    match self
                        .bank_accounts
                        .find(job.owner_id, movement.bank_account_id)
                        .await
                    {
                        Ok(Some(account)) => {
                            slot.insert(account);
                        }
                        Ok(None) => {
                            if let Err(cleanup) = writer.abort().await {
                                tracing::warn!(export_id = job.id, code = %cleanup.code, "failed to discard movement export part");
                            }
                            return Err(ErrorCode::BankAccountNotFound.into());
                        }
                        Err(failure) => {
                            if let Err(cleanup) = writer.abort().await {
                                tracing::warn!(export_id = job.id, code = %cleanup.code, "failed to discard movement export part");
                            }
                            return Err(failure);
                        }
                    }
                }
            }
            let accounts = accounts.into_values().collect::<Vec<_>>();
            let page_count = match i64::try_from(movements.len()) {
                Ok(page_count) => page_count,
                Err(error) => {
                    if let Err(cleanup) = writer.abort().await {
                        tracing::warn!(export_id = job.id, code = %cleanup.code, "failed to discard movement export part");
                    }
                    return Err(Failure::internal(error));
                }
            };
            let Some(next_record_count) = record_count.checked_add(page_count) else {
                if let Err(cleanup) = writer.abort().await {
                    tracing::warn!(export_id = job.id, code = %cleanup.code, "failed to discard movement export part");
                }
                return Err(Failure::internal("movement export record count overflow"));
            };
            if let Err(failure) = writer.write_page(&movements, &accounts).await {
                if let Err(cleanup) = writer.abort().await {
                    tracing::warn!(export_id = job.id, code = %cleanup.code, "failed to discard movement export part");
                }
                return Err(failure);
            }
            record_count = next_record_count;
            if movements.len() < page_size {
                break;
            }
            filter.offset = filter.offset.saturating_add(filter.limit);
        }

        if record_count == 0 {
            if let Err(cleanup) = writer.abort().await {
                tracing::warn!(export_id = job.id, code = %cleanup.code, "failed to discard empty movement export part");
            }
            return Err(ErrorCode::BankMovementNotFound.into());
        }
        writer.finish().await.map(|size| (size, record_count))
    }

    /// The invoices that still exist, in request order; `None` if none do.
    async fn bundle(&self, job: &Export) -> DomainResult<Option<ExportBundle>> {
        let owner = job.owner_id;
        let settings = self.settings.find(owner).await?.unwrap_or_default();
        if job.kind == ExportKind::MovementCsv {
            let mut movements = Vec::<BankMovement>::with_capacity(job.movement_ids.len());
            for id in &job.movement_ids {
                match self.statements.find_movement(owner, *id).await? {
                    Some(movement) => movements.push(movement),
                    None => return Err(ErrorCode::BankMovementNotFound.into()),
                }
            }
            if movements.is_empty() {
                return Ok(None);
            }
            let mut accounts = HashMap::with_capacity(movements.len());
            for movement in &movements {
                if let Entry::Vacant(slot) = accounts.entry(movement.bank_account_id) {
                    let account = self
                        .bank_accounts
                        .find(owner, movement.bank_account_id)
                        .await?
                        .ok_or(ErrorCode::BankAccountNotFound)?;
                    slot.insert(account);
                }
            }
            return Ok(Some(ExportBundle {
                export_id: job.id,
                attempt: job.attempts,
                kind: job.kind,
                direction: job.direction,
                settings,
                stamp: job.stamp,
                invoices: Vec::new(),
                movements,
                bank_accounts: accounts.into_values().collect(),
            }));
        }
        let mut views: HashMap<i64, InvoiceView> = self
            .invoices
            .find_many(owner, &job.invoice_ids)
            .await?
            .into_iter()
            .map(|view| (view.invoice.id, view))
            .collect();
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
                attachments: if job.kind == ExportKind::InvoiceZip {
                    self.attachments.list_stored(owner, *id).await?
                } else {
                    Vec::new()
                },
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
            kind: job.kind,
            direction: job.direction,
            settings,
            stamp: job.stamp,
            invoices,
            movements: Vec::new(),
            bank_accounts: Vec::new(),
        }))
    }
}
