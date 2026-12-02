use std::collections::HashSet;
use std::sync::Arc;

use crate::domain::client::Client;
use crate::domain::error::{DomainResult, ErrorCode};
use crate::domain::recurring::{
    RecurringDraft, RecurringInput, RecurringInvoice, RecurringRun, ensure_can_auto_send,
};
use crate::domain::user::User;

use super::access::AccessService;
use super::ports::{
    ClientRepository, Clock, MailSenderRepository, MailTemplateRepository,
    RecurringInvoiceRepository, TaxRepository, WithholdingRepository,
};

/// How many runs of a template the history returns.
pub const RUN_HISTORY_LIMIT: i64 = 100;

pub struct RecurringInvoiceService {
    access: Arc<AccessService>,
    recurring: Arc<dyn RecurringInvoiceRepository>,
    clients: Arc<dyn ClientRepository>,
    senders: Arc<dyn MailSenderRepository>,
    templates: Arc<dyn MailTemplateRepository>,
    taxes: Arc<dyn TaxRepository>,
    withholdings: Arc<dyn WithholdingRepository>,
    clock: Arc<dyn Clock>,
}

impl RecurringInvoiceService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        access: Arc<AccessService>,
        recurring: Arc<dyn RecurringInvoiceRepository>,
        clients: Arc<dyn ClientRepository>,
        senders: Arc<dyn MailSenderRepository>,
        templates: Arc<dyn MailTemplateRepository>,
        taxes: Arc<dyn TaxRepository>,
        withholdings: Arc<dyn WithholdingRepository>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            access,
            recurring,
            clients,
            senders,
            templates,
            taxes,
            withholdings,
            clock,
        }
    }

    pub async fn list(
        &self,
        actor: &User,
        account_id: i64,
        client_id: Option<i64>,
    ) -> DomainResult<Vec<RecurringInvoice>> {
        self.access.require_read(actor, account_id).await?;
        self.recurring.list(account_id, client_id).await
    }

    pub async fn get(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
    ) -> DomainResult<RecurringInvoice> {
        self.access.require_read(actor, account_id).await?;
        self.find(account_id, id).await
    }

    pub async fn create(
        &self,
        actor: &User,
        account_id: i64,
        input: RecurringInput,
    ) -> DomainResult<RecurringInvoice> {
        self.access.require_write(actor, account_id).await?;
        let draft = self.prepare(account_id, input).await?;
        let next_run_at = draft
            .schedule
            .next_run_when_saved(draft.active, None, self.clock.now());
        self.recurring.create(account_id, &draft, next_run_at).await
    }

    pub async fn update(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
        input: RecurringInput,
    ) -> DomainResult<RecurringInvoice> {
        self.access.require_write(actor, account_id).await?;
        let current = self.find(account_id, id).await?;
        let draft = self.prepare(account_id, input).await?;
        let next_run_at =
            draft
                .schedule
                .next_run_when_saved(draft.active, Some(&current), self.clock.now());
        self.recurring
            .update(account_id, id, &draft, next_run_at)
            .await?
            .ok_or(ErrorCode::RecurringNotFound.into())
    }

    pub async fn delete(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<()> {
        self.access.require_write(actor, account_id).await?;
        if self.recurring.delete(account_id, id).await? {
            Ok(())
        } else {
            Err(ErrorCode::RecurringNotFound.into())
        }
    }

    /// Pauses (`false`) or resumes (`true`) generation. Resuming schedules
    /// from now: the periods missed while paused are not generated.
    pub async fn set_active(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
        active: bool,
    ) -> DomainResult<RecurringInvoice> {
        self.access.require_write(actor, account_id).await?;
        let current = self.find(account_id, id).await?;
        let next_run_at =
            current
                .schedule
                .next_run_when_saved(active, Some(&current), self.clock.now());
        self.recurring
            .set_active(account_id, id, active, next_run_at)
            .await?
            .ok_or(ErrorCode::RecurringNotFound.into())
    }

    pub async fn set_auto_send(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
        auto_send: bool,
    ) -> DomainResult<RecurringInvoice> {
        self.access.require_write(actor, account_id).await?;
        let current = self.find(account_id, id).await?;
        if auto_send {
            let client = self.client(account_id, current.client_id).await?;
            ensure_can_auto_send(true, &client)?;
        }
        self.recurring
            .set_auto_send(account_id, id, auto_send)
            .await?
            .ok_or(ErrorCode::RecurringNotFound.into())
    }

    pub async fn list_runs(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
    ) -> DomainResult<Vec<RecurringRun>> {
        self.access.require_read(actor, account_id).await?;
        self.find(account_id, id).await?;
        self.recurring
            .list_runs(account_id, id, RUN_HISTORY_LIMIT)
            .await
    }

    async fn find(&self, account_id: i64, id: i64) -> DomainResult<RecurringInvoice> {
        self.recurring
            .find(account_id, id)
            .await?
            .ok_or(ErrorCode::RecurringNotFound.into())
    }

    async fn client(&self, account_id: i64, client_id: i64) -> DomainResult<Client> {
        self.clients
            .find(account_id, client_id)
            .await?
            .ok_or(ErrorCode::ClientNotFound.into())
    }

    async fn prepare(
        &self,
        account_id: i64,
        input: RecurringInput,
    ) -> DomainResult<RecurringDraft> {
        let client = if input.client_id > 0 {
            self.clients.find(account_id, input.client_id).await?
        } else {
            None
        };
        let mut draft = input.prepare(client.is_some())?;
        if let Some(sender_id) = draft.sender_id
            && self.senders.find(account_id, sender_id).await?.is_none()
        {
            return Err(ErrorCode::MailSenderNotFound.into());
        }
        if let Some(template_id) = draft.mail_template_id
            && self
                .templates
                .find(account_id, template_id)
                .await?
                .is_none()
        {
            return Err(ErrorCode::MailTemplateNotFound.into());
        }
        if let Some(client) = &client {
            ensure_can_auto_send(draft.auto_send, client)?;
        }
        let taxes: HashSet<i64> = self
            .taxes
            .list(account_id)
            .await?
            .into_iter()
            .map(|tax| tax.id)
            .collect();
        let withholdings: HashSet<i64> = self
            .withholdings
            .list(account_id)
            .await?
            .into_iter()
            .map(|withholding| withholding.id)
            .collect();
        draft.template.retain_catalog_refs(&taxes, &withholdings);
        Ok(draft)
    }
}
