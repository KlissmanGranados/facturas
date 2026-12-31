use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::domain::pocket::{
    BackingBankMovement, Pocket, PocketAttachment, PocketInput, PocketMovement,
    PocketMovementInput, PocketMovementKind,
};

use super::bank_dto::decimal;
use super::dto::timestamp;

#[derive(Serialize)]
pub struct PocketDto {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub currency_code: String,
    pub movement_count: i64,
    pub balance: f64,
    pub balance_cents: i64,
    pub deposited: f64,
    pub deposited_cents: i64,
    pub withdrawn: f64,
    pub withdrawn_cents: i64,
    pub fees: f64,
    pub fees_cents: i64,
    pub created_at: String,
}

impl From<Pocket> for PocketDto {
    fn from(pocket: Pocket) -> Self {
        let balance_cents = pocket.balance_cents();
        Self {
            id: pocket.id,
            name: pocket.name,
            description: pocket.description,
            currency_code: pocket.currency_code,
            movement_count: pocket.movement_count,
            balance: decimal(balance_cents),
            balance_cents,
            deposited: decimal(pocket.deposited_cents),
            deposited_cents: pocket.deposited_cents,
            withdrawn: decimal(pocket.withdrawn_cents),
            withdrawn_cents: pocket.withdrawn_cents,
            fees: decimal(pocket.fees_cents),
            fees_cents: pocket.fees_cents,
            created_at: timestamp(pocket.created_at),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PocketRequest {
    pub name: String,
    pub description: String,
    pub currency_code: String,
}

impl From<PocketRequest> for PocketInput {
    fn from(request: PocketRequest) -> Self {
        Self {
            name: request.name,
            description: request.description,
            currency_code: request.currency_code,
        }
    }
}

#[derive(Serialize)]
pub struct BackingBankMovementDto {
    pub id: i64,
    pub booked_on: NaiveDate,
    pub reference: String,
    pub description: String,
    pub amount: f64,
    pub amount_cents: i64,
    pub account_alias: String,
    pub currency_code: String,
}

impl From<BackingBankMovement> for BackingBankMovementDto {
    fn from(movement: BackingBankMovement) -> Self {
        Self {
            id: movement.id,
            booked_on: movement.booked_on,
            reference: movement.reference,
            description: movement.description,
            amount: decimal(movement.amount_cents),
            amount_cents: movement.amount_cents,
            account_alias: movement.account_alias,
            currency_code: movement.account_currency,
        }
    }
}

/// `amount` is what left the origin, signed: deposits are positive,
/// withdrawals negative. `balance_change_cents` is what the pocket gains.
#[derive(Serialize)]
pub struct PocketMovementDto {
    pub id: i64,
    pub pocket_id: i64,
    pub kind: &'static str,
    pub booked_on: NaiveDate,
    pub description: String,
    pub amount: f64,
    pub amount_cents: i64,
    pub fee: f64,
    pub fee_cents: i64,
    pub received_cents: i64,
    pub balance_change_cents: i64,
    pub bank_movement: Option<BackingBankMovementDto>,
    pub attachment_count: i64,
    pub created_by: Option<i64>,
    pub created_at: String,
}

impl From<PocketMovement> for PocketMovementDto {
    fn from(movement: PocketMovement) -> Self {
        let received_cents = movement.received_cents();
        Self {
            id: movement.id,
            pocket_id: movement.pocket_id,
            kind: PocketMovementKind::of(movement.amount_cents).as_str(),
            booked_on: movement.booked_on,
            description: movement.description,
            amount: decimal(movement.amount_cents),
            amount_cents: movement.amount_cents,
            fee: decimal(movement.fee_cents),
            fee_cents: movement.fee_cents,
            received_cents,
            balance_change_cents: movement.balance_change_cents,
            bank_movement: movement.bank_movement.map(Into::into),
            attachment_count: movement.attachment_count,
            created_by: movement.created_by,
            created_at: timestamp(movement.created_at),
        }
    }
}

/// `amount` is positive and includes the optional `fee`; `kind` (`deposit` or
/// `withdrawal`) gives the sign.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PocketMovementRequest {
    pub kind: String,
    pub booked_on: String,
    pub amount: f64,
    pub fee: f64,
    pub description: String,
    pub bank_movement_id: Option<i64>,
    pub confirm_amount_mismatch: bool,
}

impl From<PocketMovementRequest> for PocketMovementInput {
    fn from(request: PocketMovementRequest) -> Self {
        Self {
            kind: request.kind,
            booked_on: request.booked_on,
            amount: request.amount,
            fee: request.fee,
            description: request.description,
            bank_movement_id: request.bank_movement_id,
            confirm_amount_mismatch: request.confirm_amount_mismatch,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PocketMovementQuery {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Deserialize)]
pub struct PocketMovementPath {
    pub account_id: i64,
    pub id: i64,
    pub movement_id: i64,
}

#[derive(Deserialize)]
pub struct PocketAttachmentPath {
    pub account_id: i64,
    pub id: i64,
    pub movement_id: i64,
    pub attachment_id: i64,
}

#[derive(Serialize)]
pub struct PocketAttachmentDto {
    pub id: i64,
    pub movement_id: i64,
    pub file_name: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub created_at: String,
}

impl From<PocketAttachment> for PocketAttachmentDto {
    fn from(attachment: PocketAttachment) -> Self {
        Self {
            id: attachment.id,
            movement_id: attachment.movement_id,
            file_name: attachment.file_name,
            content_type: attachment.content_type,
            size_bytes: attachment.size_bytes,
            created_at: timestamp(attachment.created_at),
        }
    }
}
