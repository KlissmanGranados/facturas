use std::sync::Arc;

use crate::domain::error::DomainResult;
use crate::domain::settings::{Settings, SettingsInput};
use crate::domain::user::User;

use super::access::AccessService;
use super::ports::SettingsRepository;

pub struct SettingsService {
    access: Arc<AccessService>,
    settings: Arc<dyn SettingsRepository>,
}

impl SettingsService {
    pub fn new(access: Arc<AccessService>, settings: Arc<dyn SettingsRepository>) -> Self {
        Self { access, settings }
    }

    pub async fn get(&self, actor: &User, account_id: i64) -> DomainResult<Settings> {
        self.access.require_read(actor, account_id).await?;
        Ok(self.settings.find(account_id).await?.unwrap_or_default())
    }

    pub async fn save(
        &self,
        actor: &User,
        account_id: i64,
        input: &SettingsInput,
    ) -> DomainResult<Settings> {
        self.access.require_owner(actor, account_id).await?;
        let settings = input.prepare()?;
        self.settings.save(account_id, &settings).await
    }
}
