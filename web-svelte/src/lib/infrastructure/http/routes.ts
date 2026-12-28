export const API_PREFIX = '/api/v1';
export const AUTH_LOGIN = '/auth/login';
export const AUTH_REFRESH = '/auth/refresh';
export const AUTH_LOGOUT = '/auth/logout';
export const AUTH_MFA = '/auth/login/mfa';
export const AUTH_MFA_EMAIL = '/auth/login/mfa/email';
export const AUTH_MFA_RECOVER = '/auth/login/mfa/recover';
export const AUTH_PASSKEY_START = '/auth/login/passkey/start';
export const AUTH_PASSKEY_FINISH = '/auth/login/passkey/finish';
export const ME = '/me';
export const ME_PASSKEYS = '/me/passkeys';
export const ME_PASSKEY_REGISTER_START = '/me/passkeys/register/start';
export const ME_PASSKEY_REGISTER_FINISH = '/me/passkeys/register/finish';
export const ME_EMAIL = '/me/email';
export const ME_EMAIL_VERIFY = '/me/email/verify';
export const ME_MFA_SETUP = '/me/mfa/setup';
export const ME_MFA_ENABLE = '/me/mfa/enable';
export const ME_MFA_DISABLE = '/me/mfa/disable';
export const ME_MFA_DISABLE_EMAIL = '/me/mfa/disable/email';
export const ME_PASSWORD = '/me/password';
export const SETUP_STATUS = '/setup/status';
export const SETUP_ADMIN = '/setup/admin';
export const ADMIN_MAIL_SETTINGS = '/admin/mail/settings';
export const ADMIN_MAIL_TEST = '/admin/mail/test';
export const USERS = '/users';
export const ACCOUNTS = '/accounts';
export const ME_GRANTS = '/me/grants';
export const SETTINGS = '/settings';
export const MAIL_SENDERS = '/mail-senders';
export const MAIL_TEMPLATES = '/mail-templates';
export const CLIENTS = '/clients';
export const TAXES = '/taxes';
export const WITHHOLDINGS = '/withholdings';
export const TAX_UNITS = '/tax-units';
export const INVOICES = '/invoices';
export const EXPORTS = '/exports';
export const EXCHANGE_RATE_SUGGESTION = '/exchange-rates/suggestion';
export const ADMIN_BACKUPS = '/admin/backups';
export const ADMIN_BACKUP_SETTINGS = '/admin/backups/settings';
export const BANK_ACCOUNTS = '/bank-accounts';
export const STATEMENTS = '/statements';
export const BANK_MOVEMENTS = '/bank-movements';
export const MULTIPART_FILE_FIELD = 'file';

export const grant = (readerId: number) => `${ME_GRANTS}/${readerId}`;
export const userStatus = (userId: number) => `${USERS}/${userId}/status`;
export const userPassword = (userId: number) => `${USERS}/${userId}/password`;
export const userAdmin = (userId: number) => `${USERS}/${userId}/admin`;
/** The grants of the caller's own account (`null`) or of an account they may write to. */
export const grantsOf = (accountId: number | null) => (accountId === null ? ME_GRANTS : `${ACCOUNTS}/${accountId}/grants`);
export const grantOf = (accountId: number | null, readerId: number) => `${grantsOf(accountId)}/${readerId}`;
export const account = (accountId: number, resource: string) => `${ACCOUNTS}/${accountId}${resource}`;
export const accountItem = (accountId: number, resource: string, id: number) =>
	`${account(accountId, resource)}/${id}`;
export const invoiceAction = (accountId: number, action: string) => account(accountId, `${INVOICES}${action}`);
/** One page of the invoice list, and the dashboard figures: both are reads of the same account. */
export const INVOICE_PAGE = '/page';
export const INVOICE_SUMMARY = '/summary';
export const attachments = (accountId: number, invoiceId: number) =>
	`${accountItem(accountId, INVOICES, invoiceId)}/attachments`;
export const attachmentSendByEmail = (accountId: number, invoiceId: number, attachmentId: number) =>
	`${attachments(accountId, invoiceId)}/${attachmentId}/send-by-email`;
export const attachment = (accountId: number, invoiceId: number, attachmentId: number) =>
	`${attachments(accountId, invoiceId)}/${attachmentId}`;
export const invoicePdf = (accountId: number, invoiceId: number) =>
	`${accountItem(accountId, INVOICES, invoiceId)}/pdf`;
export const movementExport = (accountId: number) => account(accountId, '/movements/export');
export const invoiceEmail = (accountId: number, invoiceId: number) =>
	`${accountItem(accountId, INVOICES, invoiceId)}/email`;
export const mailSender = (accountId: number, senderId: number) => accountItem(accountId, MAIL_SENDERS, senderId);
export const mailSenderDefault = (accountId: number, senderId: number) => `${mailSender(accountId, senderId)}/default`;
export const mailSenderTest = (accountId: number, senderId: number) => `${mailSender(accountId, senderId)}/test`;
export const mailSenderMicrosoft = (accountId: number, senderId: number) => `${mailSender(accountId, senderId)}/microsoft`;
export const mailTemplate = (accountId: number, templateId: number) => accountItem(accountId, MAIL_TEMPLATES, templateId);
export const mailTemplateDefault = (accountId: number, templateId: number) => `${mailTemplate(accountId, templateId)}/default`;
export const mailTemplateVariables = (accountId: number) => account(accountId, `${MAIL_TEMPLATES}/variables`);
export const mailTemplatePreview = (accountId: number) => account(accountId, `${MAIL_TEMPLATES}/preview`);
export const invoiceStatus = (accountId: number, invoiceId: number) =>
	`${accountItem(accountId, INVOICES, invoiceId)}/status`;
export const exportDownload = (accountId: number, exportId: number) =>
	`${accountItem(accountId, EXPORTS, exportId)}/download`;
export const taxUnitItem = (taxUnitId: number) => `${TAX_UNITS}/${taxUnitId}`;
export const taxUnitOn = (date: string) => `${TAX_UNITS}/on/${encodeURIComponent(date)}`;
export const backupItem = (backupId: number) => `${ADMIN_BACKUPS}/${backupId}`;
export const backupDownload = (backupId: number) => `${backupItem(backupId)}/download`;

/** `http://h:8080/` → `http://h:8080/api/v1`; an empty server means same origin. */
export function baseUrl(server: string): string {
	const trimmed = server.trim().replace(/\/+$/, '');
	return trimmed.endsWith(API_PREFIX) ? trimmed : `${trimmed}${API_PREFIX}`;
}

export const accountStatements = (accountId: number, bankAccountId: number) =>
	`${accountItem(accountId, BANK_ACCOUNTS, bankAccountId)}${STATEMENTS}`;
export const invoiceBankLinks = (accountId: number, invoiceId: number) =>
	`${accountItem(accountId, INVOICES, invoiceId)}/bank-links`;
export const invoiceBankLink = (accountId: number, invoiceId: number, movementId: number) =>
	`${invoiceBankLinks(accountId, invoiceId)}/${movementId}`;

export const RECURRING_INVOICES = '/recurring-invoices';
export const recurringItem = (accountId: number, id: number) => accountItem(accountId, RECURRING_INVOICES, id);
export const recurringActive = (accountId: number, id: number) => `${recurringItem(accountId, id)}/active`;
export const recurringAutoSend = (accountId: number, id: number) => `${recurringItem(accountId, id)}/auto-send`;
export const recurringRuns = (accountId: number, id: number) => `${recurringItem(accountId, id)}/runs`;
export const recurringGenerate = (accountId: number, id: number) => `${recurringItem(accountId, id)}/generate`;

export const ADMIN_BANK_SYNC_SETTINGS = '/admin/bank-sync/settings';
export const ADMIN_BANK_SYNC_CYCLES = '/admin/bank-sync/cycles';
export const ADMIN_BANK_SYNC_ACTIVE = '/admin/bank-sync/cycles/active';
export const bankSyncCycle = (cycleId: string) => `${ADMIN_BANK_SYNC_CYCLES}/${encodeURIComponent(cycleId)}`;
export const bankSyncConfigs = (accountId: number) => account(accountId, '/bank-sync/configs');
const bankSyncBase = (accountId: number, bankAccountId: number) => `${accountItem(accountId, BANK_ACCOUNTS, bankAccountId)}/sync`;
export const bankSyncOffer = (accountId: number, bankAccountId: number) => `${bankSyncBase(accountId, bankAccountId)}/providers`;
export const bankSyncConfig = (accountId: number, bankAccountId: number) => bankSyncBase(accountId, bankAccountId);
export const bankSyncEnable = (accountId: number, bankAccountId: number) => `${bankSyncBase(accountId, bankAccountId)}/enable`;
export const bankSyncDisable = (accountId: number, bankAccountId: number) => `${bankSyncBase(accountId, bankAccountId)}/disable`;
export const bankSyncRuns = (accountId: number, bankAccountId: number) => `${bankSyncBase(accountId, bankAccountId)}/runs`;

export const POCKETS = '/pockets';
export const pocket = (accountId: number, pocketId: number) => accountItem(accountId, POCKETS, pocketId);
export const pocketMovements = (accountId: number, pocketId: number) => `${pocket(accountId, pocketId)}/movements`;
export const pocketMovement = (accountId: number, pocketId: number, movementId: number) =>
	`${pocketMovements(accountId, pocketId)}/${movementId}`;
export const pocketAttachments = (accountId: number, pocketId: number, movementId: number) =>
	`${pocketMovement(accountId, pocketId, movementId)}/attachments`;
export const pocketAttachment = (accountId: number, pocketId: number, movementId: number, attachmentId: number) =>
	`${pocketAttachments(accountId, pocketId, movementId)}/${attachmentId}`;
