use std::collections::HashSet;
use std::sync::Arc;

use crate::domain::client::Client;
use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::invoice::{
    InvoiceDirection, InvoiceDraft, InvoiceFilterInput, InvoiceInput, InvoiceStatus,
    format_invoice_number, parse_date,
};
use crate::domain::settings::Settings;
use crate::domain::user::User;
use crate::domain::withholding::SubtrahendKind;

use super::access::AccessService;
use super::blocking;
use super::ports::{
    ClientRepository, FileStorage, InvoiceRenderer, InvoiceRepository, InvoiceView,
    RenderedInvoice, SettingsRepository, TaxRepository, WithholdingRepository,
};
use super::tax_units::TaxUnitService;

/// Everything needed to render an invoice as a standalone document.
#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceDocument {
    pub view: InvoiceView,
    pub client: Option<Client>,
    pub settings: Settings,
}

pub struct InvoiceService {
    access: Arc<AccessService>,
    invoices: Arc<dyn InvoiceRepository>,
    clients: Arc<dyn ClientRepository>,
    taxes: Arc<dyn TaxRepository>,
    withholdings: Arc<dyn WithholdingRepository>,
    settings: Arc<dyn SettingsRepository>,
    storage: Arc<dyn FileStorage>,
    renderer: Arc<dyn InvoiceRenderer>,
    tax_units: TaxUnitService,
}

impl InvoiceService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        access: Arc<AccessService>,
        invoices: Arc<dyn InvoiceRepository>,
        clients: Arc<dyn ClientRepository>,
        taxes: Arc<dyn TaxRepository>,
        withholdings: Arc<dyn WithholdingRepository>,
        settings: Arc<dyn SettingsRepository>,
        storage: Arc<dyn FileStorage>,
        renderer: Arc<dyn InvoiceRenderer>,
        tax_units: TaxUnitService,
    ) -> Self {
        Self {
            access,
            invoices,
            clients,
            taxes,
            withholdings,
            settings,
            storage,
            renderer,
            tax_units,
        }
    }

    pub async fn list(
        &self,
        actor: &User,
        account_id: i64,
        filter: &InvoiceFilterInput,
    ) -> DomainResult<Vec<InvoiceView>> {
        self.access.require_read(actor, account_id).await?;
        let filter = filter.prepare()?;
        self.invoices.list(account_id, &filter).await
    }

    /// The number the next note of the given direction and kind would get; a
    /// preview that consumes nothing. Payment notes are always fiscal.
    pub async fn next_number(
        &self,
        actor: &User,
        account_id: i64,
        direction: InvoiceDirection,
        fiscal: bool,
    ) -> DomainResult<String> {
        self.access.require_read(actor, account_id).await?;
        let fiscal = fiscal || direction == InvoiceDirection::Received;
        let sequence = self
            .invoices
            .next_sequence_value(account_id, direction, fiscal)
            .await?;
        Ok(format_invoice_number(fiscal, sequence))
    }

    pub async fn last_exchange_rate(
        &self,
        actor: &User,
        account_id: i64,
        direction: InvoiceDirection,
        currency_code: &str,
        rate_currency_code: &str,
    ) -> DomainResult<Option<f64>> {
        self.access.require_read(actor, account_id).await?;
        self.invoices
            .last_exchange_rate(
                account_id,
                direction,
                currency_code.trim(),
                rate_currency_code.trim(),
            )
            .await
    }

    pub async fn get(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<InvoiceView> {
        self.access.require_read(actor, account_id).await?;
        self.find(account_id, id).await
    }

    /// Invoice with its client and the account settings (issuer, language),
    /// readable by the owner and by read-only grantees.
    pub async fn document(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
    ) -> DomainResult<InvoiceDocument> {
        self.access.require_read(actor, account_id).await?;
        self.load_document(account_id, id).await
    }

    /// The invoice rendered as a file (the PDF the download serves).
    pub async fn render_pdf(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
    ) -> DomainResult<RenderedInvoice> {
        let document = self.document(actor, account_id, id).await?;
        let renderer = self.renderer.clone();
        blocking::render(move || renderer.render(&document)).await
    }

    /// The same document without an actor: for work done on the account's
    /// behalf (emailing, the scheduled generator).
    pub async fn load_document(&self, account_id: i64, id: i64) -> DomainResult<InvoiceDocument> {
        let view = self.find(account_id, id).await?;
        let client = self
            .clients
            .find(account_id, view.invoice.client_id)
            .await?;
        let settings = self.settings.find(account_id).await?.unwrap_or_default();
        Ok(InvoiceDocument {
            view,
            client,
            settings,
        })
    }

    pub async fn create(
        &self,
        actor: &User,
        account_id: i64,
        input: InvoiceInput,
    ) -> DomainResult<InvoiceView> {
        self.access.require_write(actor, account_id).await?;
        let draft = self.prepare(account_id, input, None).await?;
        let id = self.invoices.create(account_id, &draft).await?;
        self.find(account_id, id).await
    }

    pub async fn update(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
        input: InvoiceInput,
    ) -> DomainResult<InvoiceView> {
        self.access.require_write(actor, account_id).await?;
        let stored = self.find(account_id, id).await?;
        let input = InvoiceInput {
            direction: stored.invoice.direction,
            ..input
        };
        // A client that does not know the flag must not reset it.
        let attach_pdf = input.attach_pdf.unwrap_or(stored.invoice.attach_pdf);
        let mut draft = self.prepare(account_id, input, Some(id)).await?;
        draft.attach_pdf = attach_pdf;
        // The server's number and the fiscal choice are fixed at creation.
        draft.invoice_number = stored.invoice.invoice_number.clone();
        draft.fiscal = stored.invoice.fiscal;
        if !self.invoices.update(account_id, id, &draft).await? {
            return Err(ErrorCode::InvoiceNotFound.into());
        }
        self.find(account_id, id).await
    }

    /// Changes the payment status; any status may follow any other.
    pub async fn set_status(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
        status: &str,
    ) -> DomainResult<InvoiceView> {
        self.access.require_write(actor, account_id).await?;
        let status = InvoiceStatus::parse(status)?;
        if !self.invoices.set_status(account_id, id, status).await? {
            return Err(ErrorCode::InvoiceNotFound.into());
        }
        self.find(account_id, id).await
    }

    pub async fn delete(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<()> {
        self.access.require_write(actor, account_id).await?;
        let stored = self
            .invoices
            .delete(account_id, id)
            .await?
            .ok_or(Failure::new(ErrorCode::InvoiceNotFound))?;
        for name in stored {
            if let Err(failure) = self.storage.delete(&name).await {
                tracing::warn!(code = %failure.code, detail = ?failure.detail, "attachment file left behind");
            }
        }
        Ok(())
    }

    /// Validates `input` with the rules of manual creation and links the
    /// resulting draft to the recurring template that generates it. The
    /// caller persists it; no actor is involved.
    pub(crate) async fn generated_draft(
        &self,
        account_id: i64,
        input: InvoiceInput,
        recurring_invoice_id: i64,
    ) -> DomainResult<InvoiceDraft> {
        let mut draft = self.prepare(account_id, input, None).await?;
        draft.recurring_invoice_id = Some(recurring_invoice_id);
        Ok(draft)
    }

    /// Fresh view of an invoice for work done on the account's behalf.
    pub(crate) async fn get_unchecked(
        &self,
        account_id: i64,
        id: i64,
    ) -> DomainResult<InvoiceView> {
        self.find(account_id, id).await
    }

    async fn find(&self, account_id: i64, id: i64) -> DomainResult<InvoiceView> {
        self.invoices
            .find(account_id, id)
            .await?
            .ok_or(ErrorCode::InvoiceNotFound.into())
    }

    /// Stamps every `tax_unit_factor` withholding with the U.T. in force on
    /// the issue date, whatever the client (or the stored template) sent; the
    /// other kinds carry none. An unparseable date is left for the invoice
    /// validation to reject.
    async fn resolve_tax_unit(&self, input: &mut InvoiceInput) -> DomainResult<()> {
        let uses_tax_unit =
            |kind: Option<SubtrahendKind>| kind == Some(SubtrahendKind::TaxUnitFactor);
        let needed = input
            .withholdings
            .iter()
            .any(|withholding| uses_tax_unit(withholding.subtrahend_kind));
        let value = match parse_date(&input.date) {
            Some(date) if needed => Some(self.tax_units.value_on(date).await?.value),
            _ => None,
        };
        for withholding in &mut input.withholdings {
            withholding.tax_unit_value =
                value.filter(|_| uses_tax_unit(withholding.subtrahend_kind));
        }
        Ok(())
    }

    async fn prepare(
        &self,
        account_id: i64,
        mut input: InvoiceInput,
        exclude_id: Option<i64>,
    ) -> DomainResult<InvoiceDraft> {
        self.resolve_tax_unit(&mut input).await?;
        let client_belongs = input.client_id > 0
            && self
                .clients
                .find(account_id, input.client_id)
                .await?
                .is_some();
        let mut draft = input.prepare(client_belongs)?;
        let catalog: HashSet<i64> = self
            .taxes
            .list(account_id)
            .await?
            .into_iter()
            .map(|tax| tax.id)
            .collect();
        for tax in &mut draft.taxes {
            tax.tax_id = tax.tax_id.filter(|id| catalog.contains(id));
        }
        let withholding_catalog: HashSet<i64> = self
            .withholdings
            .list(account_id)
            .await?
            .into_iter()
            .map(|withholding| withholding.id)
            .collect();
        for withholding in &mut draft.withholdings {
            withholding.withholding_id = withholding
                .withholding_id
                .filter(|id| withholding_catalog.contains(id));
        }
        // Numbers are assigned by the server on insert; payment notes also
        // carry the supplier's own reference, unique per supplier.
        if let Some(reference) = &draft.supplier_reference
            && self
                .invoices
                .supplier_reference_exists(account_id, draft.client_id, reference, exclude_id)
                .await?
        {
            return Err(Failure::new(ErrorCode::SupplierReferenceDuplicated)
                .with(ErrorParam::Number, reference));
        }
        Ok(draft)
    }
}
