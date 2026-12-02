import { isPlausibleEmail } from './client';
import { parseSmtpTls, type SmtpTls } from './smtp';

/** The system outgoing mail (codes, notices, fallback for invoices). The password is write-only. */
export interface SystemMail {
	configured: boolean;
	host: string;
	port: number;
	tls: SmtpTls;
	username: string;
	fromEmail: string;
	fromName: string;
	enabled: boolean;
	passwordSet: boolean;
	updatedAt: string | null;
	updatedBy: number | null;
}

export type SystemMailDraft = Pick<SystemMail, 'host' | 'port' | 'tls' | 'username' | 'fromEmail' | 'fromName' | 'enabled'>;

export function systemMailDraft(mail: SystemMail): SystemMailDraft {
	return { host: mail.host, port: mail.port, tls: parseSmtpTls(mail.tls), username: mail.username, fromEmail: mail.fromEmail, fromName: mail.fromName, enabled: mail.enabled };
}

/** The password the form sends: `password` keeps/sets, `clear` removes the stored one. */
export interface SystemMailSecret {
	password: string;
	clear: boolean;
}

const MAX_PORT = 65535;

export function isSystemMailValid(draft: SystemMailDraft): boolean {
	return draft.host.trim() !== '' && Number.isInteger(draft.port) && draft.port >= 1 && draft.port <= MAX_PORT && isPlausibleEmail(draft.fromEmail.trim());
}

export function sameSystemMail(a: SystemMailDraft, b: SystemMailDraft): boolean {
	return a.host === b.host && a.port === b.port && a.tls === b.tls && a.username === b.username && a.fromEmail === b.fromEmail && a.fromName === b.fromName && a.enabled === b.enabled;
}

/** The request body: an empty password is left out (keeps the stored one); `clear` wins over a typed one. */
export function systemMailBody(draft: SystemMailDraft, secret: SystemMailSecret) {
	const clear = secret.clear;
	return {
		host: draft.host.trim(),
		port: draft.port,
		tls: draft.tls,
		username: draft.username.trim(),
		...(!clear && secret.password !== '' ? { password: secret.password } : {}),
		clear_password: clear,
		from_email: draft.fromEmail.trim(),
		from_name: draft.fromName.trim(),
		enabled: draft.enabled
	};
}
