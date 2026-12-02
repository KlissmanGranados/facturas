use std::sync::Arc;

use crate::domain::client::{Client, ClientInput, has_invoices_failure};
use crate::domain::error::{DomainResult, ErrorCode};
use crate::domain::user::User;

use super::access::AccessService;
use super::ports::ClientRepository;

pub struct ClientService {
    access: Arc<AccessService>,
    clients: Arc<dyn ClientRepository>,
}

impl ClientService {
    pub fn new(access: Arc<AccessService>, clients: Arc<dyn ClientRepository>) -> Self {
        Self { access, clients }
    }

    pub async fn list(&self, actor: &User, account_id: i64) -> DomainResult<Vec<Client>> {
        self.access.require_read(actor, account_id).await?;
        self.clients.list(account_id).await
    }

    pub async fn create(
        &self,
        actor: &User,
        account_id: i64,
        input: &ClientInput,
    ) -> DomainResult<Client> {
        self.access.require_write(actor, account_id).await?;
        let draft = input.prepare()?;
        if self
            .clients
            .document_exists(
                account_id,
                &draft.document_type,
                &draft.document_number,
                None,
            )
            .await?
        {
            return Err(draft.duplicated_failure());
        }
        self.clients.create(account_id, &draft).await
    }

    pub async fn update(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
        input: &ClientInput,
    ) -> DomainResult<Client> {
        self.access.require_write(actor, account_id).await?;
        if self.clients.find(account_id, id).await?.is_none() {
            return Err(ErrorCode::ClientNotFound.into());
        }
        let draft = input.prepare()?;
        if self
            .clients
            .document_exists(
                account_id,
                &draft.document_type,
                &draft.document_number,
                Some(id),
            )
            .await?
        {
            return Err(draft.duplicated_failure());
        }
        self.clients
            .update(account_id, id, &draft)
            .await?
            .ok_or(ErrorCode::ClientNotFound.into())
    }

    pub async fn delete(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<()> {
        self.access.require_write(actor, account_id).await?;
        if self.clients.find(account_id, id).await?.is_none() {
            return Err(ErrorCode::ClientNotFound.into());
        }
        let count = self.clients.invoice_count(account_id, id).await?;
        if count > 0 {
            return Err(has_invoices_failure(count));
        }
        match self.clients.delete(account_id, id).await {
            Ok(true) => Ok(()),
            Ok(false) => Err(ErrorCode::ClientNotFound.into()),
            Err(failure) if failure.code == ErrorCode::ClientHasInvoices => {
                let count = self.clients.invoice_count(account_id, id).await?;
                Err(has_invoices_failure(count))
            }
            Err(failure) => Err(failure),
        }
    }
}
