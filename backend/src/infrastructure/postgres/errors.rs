use crate::domain::error::{ErrorCode, Failure};

pub const USERS_USERNAME_KEY: &str = "users_username_key";
pub const USERS_EMAIL_KEY: &str = "users_email_key";
pub const ACCOUNT_GRANTS_PAIR_KEY: &str = "account_grants_pair_key";
pub const CLIENTS_DOCUMENT_KEY: &str = "clients_document_key";
pub const TAXES_NAME_KEY: &str = "taxes_name_key";
pub const WITHHOLDINGS_NAME_KEY: &str = "withholdings_name_key";
pub const INVOICES_NUMBER_KEY: &str = "invoices_number_key";
pub const INVOICES_RECEIVED_NUMBER_KEY: &str = "invoices_received_number_key";
pub const INVOICES_RECEIVED_REFERENCE_KEY: &str = "invoices_received_reference_key";
pub const INVOICES_CLIENT_FKEY: &str = "invoices_client_fkey";
pub const BACKUPS_ACTIVE_KEY: &str = "backups_active_key";
pub const STATEMENT_IMPORTS_FILE_KEY: &str = "statement_imports_file_key";
pub const STATEMENT_IMPORTS_ACCOUNT_FKEY: &str = "statement_imports_bank_account_fkey";
pub const BANK_MOVEMENTS_ACCOUNT_FKEY: &str = "bank_movements_account_fkey";
pub const BANK_SYNC_CYCLES_ACTIVE_KEY: &str = "bank_sync_cycles_active_key";
pub const BANK_SYNC_CONFIGS_ACCOUNT_FKEY: &str = "bank_sync_configs_account_fkey";
pub const BANK_SYNC_RUNS_CONFIG_FKEY: &str = "bank_sync_runs_config_fkey";
pub const BANK_SYNC_RUNS_ACCOUNT_FKEY: &str = "bank_sync_runs_account_fkey";
pub const TAX_UNITS_VALID_FROM_KEY: &str = "tax_units_valid_from_key";
pub const USER_PASSKEYS_CREDENTIAL_KEY: &str = "user_passkeys_credential_key";
pub const INVOICE_BANK_LINKS_MOVEMENT_KEY: &str = "invoice_bank_links_movement_key";
pub const POCKET_MOVEMENTS_POCKET_FKEY: &str = "pocket_movements_pocket_fkey";
pub const POCKET_MOVEMENTS_BANK_MOVEMENT_KEY: &str = "pocket_movements_bank_movement_key";

fn constraint_code(constraint: &str) -> Option<ErrorCode> {
    match constraint {
        USERS_USERNAME_KEY => Some(ErrorCode::UserUsernameTaken),
        USERS_EMAIL_KEY => Some(ErrorCode::EmailTaken),
        ACCOUNT_GRANTS_PAIR_KEY => Some(ErrorCode::GrantDuplicated),
        CLIENTS_DOCUMENT_KEY => Some(ErrorCode::ClientDocumentDuplicated),
        TAXES_NAME_KEY => Some(ErrorCode::TaxNameDuplicated),
        WITHHOLDINGS_NAME_KEY => Some(ErrorCode::WithholdingNameDuplicated),
        INVOICES_NUMBER_KEY | INVOICES_RECEIVED_NUMBER_KEY => {
            Some(ErrorCode::InvoiceNumberDuplicated)
        }
        INVOICES_RECEIVED_REFERENCE_KEY => Some(ErrorCode::SupplierReferenceDuplicated),
        INVOICES_CLIENT_FKEY => Some(ErrorCode::ClientHasInvoices),
        BACKUPS_ACTIVE_KEY => Some(ErrorCode::BackupAlreadyRunning),
        STATEMENT_IMPORTS_FILE_KEY => Some(ErrorCode::StatementAlreadyImported),
        STATEMENT_IMPORTS_ACCOUNT_FKEY
        | BANK_MOVEMENTS_ACCOUNT_FKEY
        | BANK_SYNC_RUNS_CONFIG_FKEY
        | BANK_SYNC_RUNS_ACCOUNT_FKEY => Some(ErrorCode::BankAccountInUse),
        BANK_SYNC_CYCLES_ACTIVE_KEY => Some(ErrorCode::BankSyncAlreadyRunning),
        BANK_SYNC_CONFIGS_ACCOUNT_FKEY => Some(ErrorCode::BankAccountNotFound),
        TAX_UNITS_VALID_FROM_KEY => Some(ErrorCode::TaxUnitDateDuplicated),
        INVOICE_BANK_LINKS_MOVEMENT_KEY | POCKET_MOVEMENTS_BANK_MOVEMENT_KEY => {
            Some(ErrorCode::ReconciliationMovementAlreadyLinked)
        }
        POCKET_MOVEMENTS_POCKET_FKEY => Some(ErrorCode::PocketInUse),
        USER_PASSKEYS_CREDENTIAL_KEY => Some(ErrorCode::PasskeyAlreadyRegistered),
        _ => None,
    }
}

pub fn failure(error: sqlx::Error) -> Failure {
    if let sqlx::Error::Database(database) = &error
        && (database.is_unique_violation() || database.is_foreign_key_violation())
        && let Some(code) = database.constraint().and_then(constraint_code)
    {
        return Failure::new(code);
    }
    Failure::internal(error)
}

pub fn with_conflict_detail(
    error: sqlx::Error,
    conflict: impl FnOnce(Failure) -> Failure,
) -> Failure {
    let mapped = failure(error);
    if mapped.code == ErrorCode::InternalUnexpected {
        mapped
    } else {
        conflict(mapped)
    }
}
