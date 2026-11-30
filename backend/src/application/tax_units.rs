use std::sync::Arc;

use chrono::NaiveDate;

use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::tax_unit::{TaxUnit, TaxUnitInput};
use crate::domain::user::User;

use super::ports::TaxUnitRepository;

/// The U.T. registry: readable by any signed-in user, edited by admins.
pub struct TaxUnitService {
    units: Arc<dyn TaxUnitRepository>,
}

impl TaxUnitService {
    pub fn new(units: Arc<dyn TaxUnitRepository>) -> Self {
        Self { units }
    }

    /// Newest `valid_from` first.
    pub async fn list(&self) -> DomainResult<Vec<TaxUnit>> {
        self.units.list().await
    }

    /// The value in force on `date`. `tax_unit.unavailable` when the date is
    /// earlier than the first entry: a missing value is never 0.
    pub async fn value_on(&self, date: NaiveDate) -> DomainResult<TaxUnit> {
        self.units
            .value_on(date)
            .await?
            .ok_or_else(|| Failure::new(ErrorCode::TaxUnitUnavailable).with(ErrorParam::Date, date))
    }

    pub async fn create(&self, actor: &User, input: &TaxUnitInput) -> DomainResult<TaxUnit> {
        require_admin(actor)?;
        self.units.insert(&input.prepare()?).await
    }

    pub async fn delete(&self, actor: &User, id: i64) -> DomainResult<()> {
        require_admin(actor)?;
        if self.units.delete(id).await? {
            Ok(())
        } else {
            Err(ErrorCode::TaxUnitNotFound.into())
        }
    }
}

fn require_admin(actor: &User) -> DomainResult<()> {
    if actor.is_admin() {
        Ok(())
    } else {
        Err(ErrorCode::AccessAdminRequired.into())
    }
}
