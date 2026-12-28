use std::sync::Arc;

use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::pocket::{
    DEFAULT_POCKET_MOVEMENT_LIMIT, MAX_POCKET_MOVEMENT_LIMIT, Pocket, PocketInput, PocketMovement,
    PocketMovementInput,
};
use crate::domain::user::User;

use super::access::AccessService;
use super::ports::{FileStorage, PocketRepository};

pub struct PocketService {
    access: Arc<AccessService>,
    pockets: Arc<dyn PocketRepository>,
    storage: Arc<dyn FileStorage>,
}

impl PocketService {
    pub fn new(
        access: Arc<AccessService>,
        pockets: Arc<dyn PocketRepository>,
        storage: Arc<dyn FileStorage>,
    ) -> Self {
        Self {
            access,
            pockets,
            storage,
        }
    }

    pub async fn list(&self, actor: &User, account_id: i64) -> DomainResult<Vec<Pocket>> {
        self.access.require_read(actor, account_id).await?;
        self.pockets.list(account_id).await
    }

    pub async fn get(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<Pocket> {
        self.access.require_read(actor, account_id).await?;
        self.find(account_id, id).await
    }

    pub async fn create(
        &self,
        actor: &User,
        account_id: i64,
        input: &PocketInput,
    ) -> DomainResult<Pocket> {
        self.access.require_write(actor, account_id).await?;
        self.pockets.create(account_id, &input.prepare()?).await
    }

    pub async fn update(
        &self,
        actor: &User,
        account_id: i64,
        id: i64,
        input: &PocketInput,
    ) -> DomainResult<Pocket> {
        self.access.require_write(actor, account_id).await?;
        self.pockets.update(account_id, id, &input.prepare()?).await
    }

    pub async fn delete(&self, actor: &User, account_id: i64, id: i64) -> DomainResult<()> {
        self.access.require_write(actor, account_id).await?;
        if self.pockets.delete(account_id, id).await? {
            Ok(())
        } else {
            Err(ErrorCode::PocketNotFound.into())
        }
    }

    /// Movements of the pocket, newest first.
    pub async fn list_movements(
        &self,
        actor: &User,
        account_id: i64,
        pocket_id: i64,
        limit: Option<i64>,
        offset: Option<i64>,
    ) -> DomainResult<Vec<PocketMovement>> {
        self.access.require_read(actor, account_id).await?;
        self.find(account_id, pocket_id).await?;
        let limit = limit
            .unwrap_or(DEFAULT_POCKET_MOVEMENT_LIMIT)
            .clamp(1, MAX_POCKET_MOVEMENT_LIMIT);
        self.pockets
            .list_movements(account_id, pocket_id, limit, offset.unwrap_or(0).max(0))
            .await
    }

    pub async fn create_movement(
        &self,
        actor: &User,
        account_id: i64,
        pocket_id: i64,
        input: &PocketMovementInput,
    ) -> DomainResult<PocketMovement> {
        self.access.require_write(actor, account_id).await?;
        self.pockets
            .create_movement(account_id, actor.id, pocket_id, &input.prepare()?)
            .await
    }

    pub async fn update_movement(
        &self,
        actor: &User,
        account_id: i64,
        pocket_id: i64,
        id: i64,
        input: &PocketMovementInput,
    ) -> DomainResult<PocketMovement> {
        self.access.require_write(actor, account_id).await?;
        self.pockets
            .update_movement(account_id, pocket_id, id, &input.prepare()?)
            .await
    }

    /// Deletes the movement with its files and frees its bank movement.
    pub async fn delete_movement(
        &self,
        actor: &User,
        account_id: i64,
        pocket_id: i64,
        id: i64,
    ) -> DomainResult<()> {
        self.access.require_write(actor, account_id).await?;
        let files = self
            .pockets
            .delete_movement(account_id, pocket_id, id)
            .await?;
        for stored_name in files {
            if let Err(failure) = self.storage.delete(&stored_name).await {
                tracing::warn!(code = %failure.code, detail = ?failure.detail, "pocket file left behind");
            }
        }
        Ok(())
    }

    async fn find(&self, account_id: i64, id: i64) -> DomainResult<Pocket> {
        self.pockets
            .find(account_id, id)
            .await?
            .ok_or(Failure::new(ErrorCode::PocketNotFound))
    }
}
