import { isPlausibleEmail } from './client';

export type SmtpTls = 'starttls' | 'tls' | 'none';
export type SmtpAuthMethod = 'password' | 'microsoft';
export type SmtpOauthStatus = 'connected' | 'reconnect_required';
/** `outlook` is Microsoft 365 (password); `outlook_personal` connects with the Microsoft sign-in. */
export type SmtpProvider = 'gmail' | 'outlook' | 'outlook_personal' | 'custom';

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
	authMethod: SmtpAuthMethod;
	/** Read-only: the connected Microsoft mailbox. */
	oauthEmail: string | null;
	/** Read-only. */
	oauthStatus: SmtpOauthStatus | null;
	/** Read-only: whether the server has a Microsoft client id configured. */
	microsoftAvailable: boolean;
}

interface SmtpPreset {
	host: string;
	port: number;
	tls: SmtpTls;
}

/** Gmail and Microsoft 365 need an app password; Outlook personal uses OAuth (fixed server). */
export const SMTP_PRESETS: Record<Exclude<SmtpProvider, 'custom'>, SmtpPreset> = {
	gmail: { host: 'smtp.gmail.com', port: 587, tls: 'starttls' },
	outlook: { host: 'smtp.office365.com', port: 587, tls: 'starttls' },
	outlook_personal: { host: 'smtp-mail.outlook.com', port: 587, tls: 'starttls' }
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
		passwordSet: false,
		authMethod: 'password',
		oauthEmail: null,
		oauthStatus: null,
		microsoftAvailable: false
	};
}

export function parseSmtpTls(value: string): SmtpTls {
	return SMTP_TLS_MODES.find((mode) => mode === value) ?? 'starttls';
}

/** The preset whose server the settings point at, else custom. */
export function detectSmtpProvider(smtp: Pick<SmtpSettings, 'host' | 'port' | 'tls'> & Partial<Pick<SmtpSettings, 'authMethod'>>): SmtpProvider {
	if (smtp.authMethod === 'microsoft') return 'outlook_personal';
	const host = smtp.host.trim().toLowerCase();
	for (const [provider, preset] of Object.entries(SMTP_PRESETS)) {
		if (provider === 'outlook_personal') continue;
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
	cc?: string[];
	bcc?: string[];
}

/** The request body: only the filled-in fields, trimmed (the body keeps its lines). */
export function smtpTestBody(request: SmtpTestRequest): SmtpTestRequest {
	const body: SmtpTestRequest = {};
	const to = request.to?.trim() ?? '';
	const subject = request.subject?.trim() ?? '';
	if (to !== '') body.to = to;
	if (subject !== '') body.subject = subject;
	if ((request.body ?? '').trim() !== '') body.body = request.body;
	if (request.cc && request.cc.length > 0) body.cc = request.cc;
	if (request.bcc && request.bcc.length > 0) body.bcc = request.bcc;
	return body;
}

/** Device-code session started to connect a Microsoft mailbox. */
export interface MicrosoftConnectSession {
	sessionId: string;
	userCode: string;
	verificationUri: string;
	/** RFC 3339. */
	expiresAt: string;
	/** Seconds between polls. */
	interval: number;
}

export type MicrosoftPollStatus = 'pending' | 'connected' | 'expired' | 'declined' | 'failed';

export interface MicrosoftPollResult {
	status: MicrosoftPollStatus;
	smtp: SmtpSettings | null;
	message: string | null;
}

const DEFAULT_POLL_SECONDS = 5;

/** Only a pending session is worth polling again. */
export function isPollActive(status: MicrosoftPollStatus): boolean {
	return status === 'pending';
}

/** Milliseconds between polls: the server interval, never faster than once a second. */
export function microsoftPollDelayMs(intervalSeconds: number): number {
	const seconds = Number.isFinite(intervalSeconds) ? intervalSeconds : DEFAULT_POLL_SECONDS;
	return Math.max(1, seconds) * 1000;
}

/** Whole seconds until `expiresAt`, 0 when past or unparseable. */
export function secondsLeft(expiresAt: string, nowMs: number): number {
	const end = Date.parse(expiresAt);
	return Number.isNaN(end) ? 0 : Math.max(0, Math.ceil((end - nowMs) / 1000));
}

/** `m:ss`. */
export function formatCountdown(seconds: number): string {
	const total = Math.max(0, Math.floor(seconds));
	return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, '0')}`;
}
