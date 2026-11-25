use std::sync::Arc;

use crate::domain::bank::DEFAULT_ACCOUNT_CURRENCY;
use crate::domain::error::{DomainResult, ErrorCode};
use crate::domain::reconciliation::{InvoiceAmounts, InvoiceLinks, check_link};
use crate::domain::user::User;

use super::access::AccessService;
use super::ports::{InvoiceRepository, ReconciliationRepository};

/// What the caller asks of a new link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LinkRequest {
    pub movement_id: i64,
    /// Accept an amount outside the tolerance (or a currency that cannot be
    /// compared) after the user has seen the difference.
    pub confirm_amount_mismatch: bool,
    /// Also move a PENDIENTE invoice to PAGADA.
    pub mark_paid: bool,
}

pub struct ReconciliationService {
    access: Arc<AccessService>,
    invoices: Arc<dyn InvoiceRepository>,
    links: Arc<dyn ReconciliationRepository>,
}

impl ReconciliationService {
    pub fn new(
        access: Arc<AccessService>,
        invoices: Arc<dyn InvoiceRepository>,
        links: Arc<dyn ReconciliationRepository>,
    ) -> Self {
        Self {
            access,
            invoices,
            links,
        }
    }

    pub async fn list_links(
        &self,
        actor: &User,
        account_id: i64,
        invoice_id: i64,
    ) -> DomainResult<InvoiceLinks> {
        self.access.require_read(actor, account_id).await?;
        let amounts = self.amounts(account_id, invoice_id).await?;
        self.summary(account_id, invoice_id, &amounts).await
    }

    /// Links a movement to the invoice and returns the invoice's links.
    pub async fn link(
        &self,
        actor: &User,
        account_id: i64,
        invoice_id: i64,
        request: LinkRequest,
    ) -> DomainResult<InvoiceLinks> {
        self.access.require_owner(actor, account_id).await?;
        let amounts = self.amounts(account_id, invoice_id).await?;
        let confirm = request.confirm_amount_mismatch;
        self.links
            .link(
                account_id,
                actor.id,
                invoice_id,
                request.movement_id,
                request.mark_paid,
                &move |context| check_link(context, &amounts, confirm),
            )
            .await?;
        let amounts = self.amounts(account_id, invoice_id).await?;
        self.summary(account_id, invoice_id, &amounts).await
    }

    /// Removes the link; the movement can be linked again. The invoice
    /// status is left as it is.
    pub async fn unlink(
        &self,
        actor: &User,
        account_id: i64,
        invoice_id: i64,
        movement_id: i64,
    ) -> DomainResult<()> {
        self.access.require_owner(actor, account_id).await?;
        if !self.invoices.exists(account_id, invoice_id).await? {
            return Err(ErrorCode::InvoiceNotFound.into());
        }
        self.links.unlink(account_id, invoice_id, movement_id).await
    }

    async fn amounts(&self, account_id: i64, invoice_id: i64) -> DomainResult<InvoiceAmounts> {
        let view = self
            .invoices
            .find(account_id, invoice_id)
            .await?
            .ok_or(ErrorCode::InvoiceNotFound)?;
        Ok(InvoiceAmounts::of(&view.invoice))
    }

    async fn summary(
        &self,
        account_id: i64,
        invoice_id: i64,
        amounts: &InvoiceAmounts,
    ) -> DomainResult<InvoiceLinks> {
        let links = self.links.list_links(account_id, invoice_id).await?;
        Ok(InvoiceLinks::summarize(
            links,
            amounts,
            DEFAULT_ACCOUNT_CURRENCY,
        ))
    }
}
