import { isPlausibleEmail } from './client';

export type SmtpTls = 'starttls' | 'tls' | 'none';
export type SmtpProvider = 'gmail' | 'outlook' | 'custom';

export const SMTP_TLS_MODES: SmtpTls[] = ['starttls', 'tls', 'none'];
const MAX_PORT = 65535;

/** An account's outgoing mail. The password is write-only: only `passwordSet` comes back. */
export interface SmtpSettings {
	host: string;
	port: number;
	tls: SmtpTls;
	username: string;
	fromEmail: string;
	fromName: string;
	enabled: boolean;
	passwordSet: boolean;
}

interface SmtpPreset {
	host: string;
	port: number;
	tls: SmtpTls;
}

/** Both need an app password ("contraseña de aplicación"). */
export const SMTP_PRESETS: Record<Exclude<SmtpProvider, 'custom'>, SmtpPreset> = {
	gmail: { host: 'smtp.gmail.com', port: 587, tls: 'starttls' },
	outlook: { host: 'smtp.office365.com', port: 587, tls: 'starttls' }
};

export function emptySmtp(): SmtpSettings {
	return {
		host: '',
		port: 587,
		tls: 'starttls',
		username: '',
		fromEmail: '',
		fromName: '',
		enabled: false,
		passwordSet: false
	};
}

export function parseSmtpTls(value: string): SmtpTls {
	return SMTP_TLS_MODES.find((mode) => mode === value) ?? 'starttls';
}

/** The preset whose server the settings point at, else custom. */
export function detectSmtpProvider(smtp: Pick<SmtpSettings, 'host' | 'port' | 'tls'>): SmtpProvider {
	const host = smtp.host.trim().toLowerCase();
	for (const [provider, preset] of Object.entries(SMTP_PRESETS)) {
		if (host === preset.host && smtp.port === preset.port && smtp.tls === preset.tls) {
			return provider as SmtpProvider;
		}
	}
	return 'custom';
}

/** Fills host, port and TLS from a preset; custom leaves them for the user. */
export function applySmtpPreset(smtp: SmtpSettings, provider: SmtpProvider): SmtpSettings {
	if (provider === 'custom') return { ...smtp };
	return { ...smtp, ...SMTP_PRESETS[provider] };
}

/** Mirrors the backend validation: host, port 1..=65535 and a plausible sender. */
export function isSmtpValid(smtp: SmtpSettings): boolean {
	return (
		smtp.host.trim() !== '' &&
		Number.isInteger(smtp.port) &&
		smtp.port >= 1 &&
		smtp.port <= MAX_PORT &&
		isPlausibleEmail(smtp.fromEmail.trim())
	);
}

/** With no encryption the SMTP password (and the invoices) travel in clear text. */
export function sendsPasswordUnencrypted(smtp: Pick<SmtpSettings, 'tls'>): boolean {
	return smtp.tls === 'none';
}

export function sameSmtp(a: SmtpSettings, b: SmtpSettings): boolean {
	return (
		a.host === b.host &&
		a.port === b.port &&
		a.tls === b.tls &&
		a.username === b.username &&
		a.fromEmail === b.fromEmail &&
		a.fromName === b.fromName &&
		a.enabled === b.enabled
	);
}

/**
 * The sender after the username changed from `previous` to `next`: an email
 * username fills a sender that is empty or still equal to the old username;
 * a sender typed by hand is kept.
 */
export function followUsername(fromEmail: string, previous: string, next: string): string {
	const untouched = fromEmail.trim() === '' || fromEmail.trim() === previous.trim();
	const candidate = next.trim();
	return untouched && isPlausibleEmail(candidate) ? candidate : fromEmail;
}

/** What the owner chose for a test email; blank fields use the server defaults. */
export interface SmtpTestRequest {
	to?: string;
	subject?: string;
	body?: string;
}

/** The request body: only the filled-in fields, trimmed (the body keeps its lines). */
export function smtpTestBody(request: SmtpTestRequest): SmtpTestRequest {
	const body: SmtpTestRequest = {};
	const to = request.to?.trim() ?? '';
	const subject = request.subject?.trim() ?? '';
	if (to !== '') body.to = to;
	if (subject !== '') body.subject = subject;
	if ((request.body ?? '').trim() !== '') body.body = request.body;
	return body;
}
