export const API_PREFIX = '/api/v1';
export const AUTH_LOGIN = '/auth/login';
export const AUTH_REFRESH = '/auth/refresh';
export const AUTH_LOGOUT = '/auth/logout';
export const ME = '/me';
export const USERS = '/users';
export const ACCOUNTS = '/accounts';
export const ME_GRANTS = '/me/grants';
export const SETTINGS = '/settings';
export const CLIENTS = '/clients';
export const TAXES = '/taxes';
export const WITHHOLDINGS = '/withholdings';
export const INVOICES = '/invoices';
export const EXPORTS = '/exports';
export const MULTIPART_FILE_FIELD = 'file';

export const grant = (readerId: number) => `${ME_GRANTS}/${readerId}`;
export const account = (accountId: number, resource: string) => `${ACCOUNTS}/${accountId}${resource}`;
export const accountItem = (accountId: number, resource: string, id: number) =>
	`${account(accountId, resource)}/${id}`;
export const invoiceAction = (accountId: number, action: string) => account(accountId, `${INVOICES}${action}`);
export const attachments = (accountId: number, invoiceId: number) =>
	`${accountItem(accountId, INVOICES, invoiceId)}/attachments`;
export const attachment = (accountId: number, invoiceId: number, attachmentId: number) =>
	`${attachments(accountId, invoiceId)}/${attachmentId}`;
export const invoicePdf = (accountId: number, invoiceId: number) =>
	`${accountItem(accountId, INVOICES, invoiceId)}/pdf`;
export const invoiceStatus = (accountId: number, invoiceId: number) =>
	`${accountItem(accountId, INVOICES, invoiceId)}/status`;
export const exportDownload = (accountId: number, exportId: number) =>
	`${accountItem(accountId, EXPORTS, exportId)}/download`;

/** `http://h:8080/` → `http://h:8080/api/v1`; an empty server means same origin. */
export function baseUrl(server: string): string {
	const trimmed = server.trim().replace(/\/+$/, '');
	return trimmed.endsWith(API_PREFIX) ? trimmed : `${trimmed}${API_PREFIX}`;
}
