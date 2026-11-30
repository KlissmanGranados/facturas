use crate::domain::InvoiceDirection;

pub const API_PREFIX: &str = "/api/v1";
pub const AUTH_LOGIN: &str = "/auth/login";
pub const AUTH_REFRESH: &str = "/auth/refresh";
pub const AUTH_LOGOUT: &str = "/auth/logout";
pub const AUTH_LOGIN_MFA: &str = "/auth/login/mfa";
pub const AUTH_LOGIN_MFA_EMAIL: &str = "/auth/login/mfa/email";
pub const AUTH_LOGIN_MFA_RECOVER: &str = "/auth/login/mfa/recover";
pub const ME: &str = "/me";
pub const ME_EMAIL: &str = "/me/email";
pub const ME_EMAIL_VERIFY: &str = "/me/email/verify";
pub const ME_MFA_SETUP: &str = "/me/mfa/setup";
pub const ME_MFA_ENABLE: &str = "/me/mfa/enable";
pub const ME_MFA_DISABLE_EMAIL: &str = "/me/mfa/disable/email";
pub const ME_MFA_DISABLE: &str = "/me/mfa/disable";
pub const USERS: &str = "/users";
pub const ACCOUNTS: &str = "/accounts";
pub const ME_GRANTS: &str = "/me/grants";
pub const SETTINGS: &str = "/settings";
pub const CLIENTS: &str = "/clients";
pub const TAXES: &str = "/taxes";
pub const WITHHOLDINGS: &str = "/withholdings";
pub const INVOICES: &str = "/invoices";
pub const NEXT_NUMBER: &str = "/next-number";
pub const EXCHANGE_RATE_SUGGESTION: &str = "/exchange-rates/suggestion";
pub const TAX_UNIT_ON: &str = "/tax-units/on";
pub const QUERY_FISCAL: &str = "fiscal";
pub const QUERY_FROM: &str = "from";
pub const QUERY_TO: &str = "to";
pub const ATTACHMENTS: &str = "/attachments";
pub const EXPORT: &str = "/export";
pub const STATUS: &str = "/status";
pub const EXPORTS: &str = "/exports";
pub const DOWNLOAD: &str = "/download";
pub const BANK_ACCOUNTS: &str = "/bank-accounts";
pub const BANK_MOVEMENTS: &str = "/bank-movements";
pub const BANK_LINKS: &str = "/bank-links";
pub const STATEMENTS: &str = "/statements";
pub const QUERY_DRY_RUN: &str = "dry_run";
pub const ADMIN_BACKUPS: &str = "/admin/backups";
pub const ADMIN_BACKUPS_SETTINGS: &str = "/admin/backups/settings";

pub const QUERY_DIRECTION: &str = "direction";
pub const QUERY_NUMBER: &str = "number";
pub const QUERY_CLIENT_DOCUMENT: &str = "client_document";
pub const QUERY_DATE_FROM: &str = "date_from";
pub const QUERY_DATE_TO: &str = "date_to";

pub const MULTIPART_FILE_FIELD: &str = "file";
pub const BEARER_PREFIX: &str = "Bearer ";

pub fn grant(reader_id: i64) -> String {
    format!("{ME_GRANTS}/{reader_id}")
}

pub fn backup(backup_id: i64) -> String {
    format!("{ADMIN_BACKUPS}/{backup_id}")
}

pub fn backup_download(backup_id: i64) -> String {
    format!("{}{DOWNLOAD}", backup(backup_id))
}

pub fn account(account_id: i64, resource: &str) -> String {
    format!("{ACCOUNTS}/{account_id}{resource}")
}

pub fn account_item(account_id: i64, resource: &str, id: i64) -> String {
    format!("{}/{id}", account(account_id, resource))
}

pub fn invoice_action(account_id: i64, action: &str) -> String {
    account(account_id, &format!("{INVOICES}{action}"))
}

pub fn attachments(account_id: i64, invoice_id: i64) -> String {
    format!(
        "{}{ATTACHMENTS}",
        account_item(account_id, INVOICES, invoice_id)
    )
}

pub fn attachment(account_id: i64, invoice_id: i64, attachment_id: i64) -> String {
    format!("{}/{attachment_id}", attachments(account_id, invoice_id))
}

pub fn statements(account_id: i64, bank_account_id: i64) -> String {
    format!(
        "{}{STATEMENTS}",
        account_item(account_id, BANK_ACCOUNTS, bank_account_id)
    )
}

pub fn bank_links(account_id: i64, invoice_id: i64) -> String {
    format!(
        "{}{BANK_LINKS}",
        account_item(account_id, INVOICES, invoice_id)
    )
}

pub fn bank_link(account_id: i64, invoice_id: i64, movement_id: i64) -> String {
    format!("{}/{movement_id}", bank_links(account_id, invoice_id))
}

pub fn base_url(server: &str) -> String {
    let trimmed = server.trim().trim_end_matches('/');
    if trimmed.ends_with(API_PREFIX) {
        trimmed.to_string()
    } else {
        format!("{trimmed}{API_PREFIX}")
    }
}

pub fn invoice_pdf(account_id: i64, invoice_id: i64) -> String {
    format!("{}/pdf", account_item(account_id, INVOICES, invoice_id))
}

pub fn invoice_status(account_id: i64, invoice_id: i64) -> String {
    format!("{}{STATUS}", account_item(account_id, INVOICES, invoice_id))
}

pub fn export_download(account_id: i64, export_id: i64) -> String {
    format!("{}{DOWNLOAD}", account_item(account_id, EXPORTS, export_id))
}

/// Query value of the `fiscal` flag of the next-number preview.
pub fn fiscal_value(fiscal: bool) -> &'static str {
    if fiscal { "true" } else { "false" }
}

/// Query of the next-number preview: the sequence is chosen by direction,
/// and the fiscal flag only applies to collection notes (issued).
pub fn next_number_query(
    direction: InvoiceDirection,
    fiscal: bool,
) -> Vec<(&'static str, &'static str)> {
    let mut query = vec![(QUERY_DIRECTION, direction.as_str())];
    if direction.has_fiscal_choice() {
        query.push((QUERY_FISCAL, fiscal_value(fiscal)));
    }
    query
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_follow_the_contract() {
        assert_eq!(grant(4), "/me/grants/4");
        assert_eq!(account(2, CLIENTS), "/accounts/2/clients");
        assert_eq!(account_item(2, TAXES, 9), "/accounts/2/taxes/9");
        assert_eq!(
            account_item(2, WITHHOLDINGS, 4),
            "/accounts/2/withholdings/4"
        );
        assert_eq!(
            invoice_action(2, NEXT_NUMBER),
            "/accounts/2/invoices/next-number"
        );
        assert_eq!(QUERY_FISCAL, "fiscal");
        assert_eq!(fiscal_value(true), "true");
        assert_eq!(fiscal_value(false), "false");
        assert_eq!(
            next_number_query(InvoiceDirection::Issued, false),
            vec![("direction", "issued"), ("fiscal", "false")]
        );
        assert_eq!(
            next_number_query(InvoiceDirection::Received, false),
            vec![("direction", "received")]
        );
        assert_eq!(attachment(2, 5, 7), "/accounts/2/invoices/5/attachments/7");
        assert_eq!(invoice_status(2, 5), "/accounts/2/invoices/5/status");
        assert_eq!(invoice_action(2, EXPORT), "/accounts/2/invoices/export");
        assert_eq!(invoice_pdf(2, 5), "/accounts/2/invoices/5/pdf");
        assert_eq!(account(2, EXPORTS), "/accounts/2/exports");
        assert_eq!(account_item(2, EXPORTS, 7), "/accounts/2/exports/7");
        assert_eq!(export_download(2, 7), "/accounts/2/exports/7/download");
        assert_eq!(backup(3), "/admin/backups/3");
        assert_eq!(backup_download(3), "/admin/backups/3/download");
        assert_eq!(statements(2, 3), "/accounts/2/bank-accounts/3/statements");
        assert_eq!(account_item(2, STATEMENTS, 8), "/accounts/2/statements/8");
        assert_eq!(bank_links(2, 5), "/accounts/2/invoices/5/bank-links");
        assert_eq!(bank_link(2, 5, 9), "/accounts/2/invoices/5/bank-links/9");
        assert_eq!(
            account_item(2, BANK_MOVEMENTS, 4),
            "/accounts/2/bank-movements/4"
        );
        assert_eq!(base_url(" http://h:8080/ "), "http://h:8080/api/v1");
        assert_eq!(base_url("http://h:8080/api/v1"), "http://h:8080/api/v1");
    }
}
