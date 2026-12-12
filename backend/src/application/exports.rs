//! Queued invoice exports: requests and management for users, and the
//! worker that turns queued jobs into archives on disk.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::Utc;

use crate::domain::export::retention;

use crate::domain::bank::BankAccount;
use crate::domain::client::Client;
use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::export::{Export, ExportKind, ExportStatus, NewExport, distinct, export_stamp};
use crate::domain::invoice::InvoiceDirection;
use crate::domain::statement::{
    BankMovement, MAX_MOVEMENT_LIMIT, MovementCursor, MovementFilter, MovementFilterInput,
};
use crate::domain::user::User;

use super::access::AccessService;
use super::invoices::InvoiceDocument;
use super::ports::{
    AttachmentRepository, BankAccountRepository, ClientRepository, ExportArchiver, ExportBundle,
    ExportQueue, ExportRepository, ExportedInvoice, InvoiceRepository, InvoiceView,
    MovementExportWriter, SettingsRepository, StatementRepository,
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
        // Only the direction is needed here: not the full views.
        let directions = self.invoices.directions_of(account_id, &ids).await?;
        if directions.len() != ids.len() || directions.values().any(|found| *found != direction) {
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
    /// Movements read per page by a filtered movement export.
    page_size: i64,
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
            page_size: MAX_MOVEMENT_LIMIT,
        }
    }

    /// Reads `page_size` movements per page instead of the maximum (at least
    /// one); lets tests walk several pages with little data.
    pub fn with_page_size(mut self, page_size: i64) -> Self {
        self.page_size = page_size.clamp(1, MAX_MOVEMENT_LIMIT);
        self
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
        // The stored filter's own limit and offset (set when the job was
        // queued) are not used: pages are keyset pages of `page_size`.
        let filter = job
            .movement_filter
            .clone()
            .ok_or_else(|| Failure::internal("filtered movement export has no filter"))?;
        let mut writer = self.archiver.begin_movement_csv(bundle).await?;
        let outcome = self
            .write_movement_pages(job, &filter, writer.as_mut())
            .await;
        match outcome {
            Ok(record_count) if record_count > 0 => {
                writer.finish().await.map(|size| (size, record_count))
            }
            other => {
                if let Err(cleanup) = writer.abort().await {
                    tracing::warn!(export_id = job.id, code = %cleanup.code, "failed to discard movement export part");
                }
                match other {
                    Ok(_) => Err(ErrorCode::BankMovementNotFound.into()),
                    Err(failure) => Err(failure),
                }
            }
        }
    }

    /// Appends every movement the filter matches, page by page, and returns
    /// how many were written. Pages are keyset pages on the full list order,
    /// so rows inserted meanwhile (an import, a bank sync) never make a page
    /// skip or repeat a row that matched when the export started.
    async fn write_movement_pages(
        &self,
        job: &Export,
        filter: &MovementFilter,
        writer: &mut dyn MovementExportWriter,
    ) -> DomainResult<i64> {
        let page_size = usize::try_from(self.page_size).map_err(Failure::internal)?;
        let mut accounts = HashMap::<i64, BankAccount>::new();
        let mut cursor: Option<MovementCursor> = None;
        let mut record_count = 0i64;
        loop {
            let movements = self
                .statements
                .list_movements_after(job.owner_id, filter, cursor.as_ref(), self.page_size)
                .await?;
            let Some(last) = movements.last() else {
                break;
            };
            cursor = Some(MovementCursor::from(last));
            let page_accounts = self
                .page_accounts(job.owner_id, &mut accounts, &movements)
                .await?;
            let page_count = i64::try_from(movements.len()).map_err(Failure::internal)?;
            record_count = record_count
                .checked_add(page_count)
                .ok_or_else(|| Failure::internal("movement export record count overflow"))?;
            writer.write_page(&movements, &page_accounts).await?;
            if movements.len() < page_size {
                break;
            }
        }
        Ok(record_count)
    }

    /// The bank accounts of `movements`, one query for the ones `known` does
    /// not hold yet (later pages usually reuse the first page's accounts).
    async fn page_accounts(
        &self,
        owner: i64,
        known: &mut HashMap<i64, BankAccount>,
        movements: &[BankMovement],
    ) -> DomainResult<Vec<BankAccount>> {
        let mut wanted = movements
            .iter()
            .map(|movement| movement.bank_account_id)
            .collect::<Vec<_>>();
        wanted.sort_unstable();
        wanted.dedup();
        let missing = wanted
            .iter()
            .copied()
            .filter(|id| !known.contains_key(id))
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            for account in self.bank_accounts.find_many(owner, &missing).await? {
                known.insert(account.id, account);
            }
        }
        wanted
            .iter()
            .map(|id| {
                known
                    .get(id)
                    .cloned()
                    .ok_or_else(|| ErrorCode::BankAccountNotFound.into())
            })
            .collect()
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
            let accounts = self
                .page_accounts(owner, &mut HashMap::new(), &movements)
                .await?;
            return Ok(Some(ExportBundle {
                export_id: job.id,
                attempt: job.attempts,
                kind: job.kind,
                direction: job.direction,
                settings,
                stamp: job.stamp,
                invoices: Vec::new(),
                movements,
                bank_accounts: accounts,
            }));
        }
        let mut views: HashMap<i64, InvoiceView> = self
            .invoices
            .find_many(owner, &job.invoice_ids)
            .await?
            .into_iter()
            .map(|view| (view.invoice.id, view))
            .collect();
        // One query for the clients and one for the attachments of all the
        // invoices, whatever their number.
        let mut client_ids = views
            .values()
            .map(|view| view.invoice.client_id)
            .collect::<Vec<_>>();
        client_ids.sort_unstable();
        client_ids.dedup();
        let clients: HashMap<i64, Client> = self
            .clients
            .find_many(owner, &client_ids)
            .await?
            .into_iter()
            .map(|client| (client.id, client))
            .collect();
        let mut attachments = if job.kind == ExportKind::InvoiceZip && !views.is_empty() {
            let present = views.keys().copied().collect::<Vec<_>>();
            self.attachments.list_stored_many(owner, &present).await?
        } else {
            HashMap::new()
        };
        let mut invoices = Vec::new();
        for id in &job.invoice_ids {
            let Some(view) = views.remove(id) else {
                continue;
            };
            let client = clients.get(&view.invoice.client_id).cloned();
            invoices.push(ExportedInvoice {
                // `remove`: a repeated id does not occur (the ids are distinct).
                attachments: attachments.remove(id).unwrap_or_default(),
                document: InvoiceDocument {
                    view,
                    client,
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
