import { SyncError } from './errors.ts';
import { WILDCARD_QUESTION } from './security-questions.ts';

export interface SecurityAnswer {
	question: string;
	answer: string;
}

/** Online-banking login of one bank user, read by the caller from its database. */
export interface BankCredentials {
	username: string;
	password: string;
	/** Every question the user registered; banks show a random subset. */
	securityAnswers: SecurityAnswer[];
}

/** Ask a bank for the movements of one account in an inclusive date range. */
export interface ExportRequest {
	bank: string;
	credentials: BankCredentials;
	/** Last digits of the account number; banks only show masked numbers. */
	accountSuffix: string;
	/** ISO dates (YYYY-MM-DD), inclusive. */
	from: string;
	to: string;
	/**
	 * Reference of the newest movement the backend already stored for the
	 * account, when it has one. Banks that page through recent movements
	 * (BDV) stop once they reach it.
	 */
	lastReference?: string;
}

const ISO_DATE = /^\d{4}-\d{2}-\d{2}$/;
const ACCOUNT_SUFFIX = /^\d{4,}$/;

function invalid(message: string): SyncError {
	return new SyncError('INVALID_INPUT', message);
}

function requireString(raw: Record<string, unknown>, key: string, path = key): string {
	const value = raw[key];
	if (typeof value !== 'string' || value.trim() === '') {
		throw invalid(`"${path}" must be a non-empty string`);
	}
	return value;
}

function isValidIsoDate(value: string): boolean {
	if (!ISO_DATE.test(value)) {
		return false;
	}
	const date = new Date(`${value}T00:00:00Z`);
	// Rejects impossible dates such as 2026-02-31, which Date would roll over.
	return !Number.isNaN(date.getTime()) && date.toISOString().startsWith(value);
}

function requireDate(raw: Record<string, unknown>, key: string): string {
	const value = requireString(raw, key);
	if (!isValidIsoDate(value)) {
		throw invalid(`"${key}" must be a date in YYYY-MM-DD format`);
	}
	return value;
}

function requireObject(raw: unknown, path: string): Record<string, unknown> {
	if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) {
		throw invalid(`"${path}" must be an object`);
	}
	return raw as Record<string, unknown>;
}

/**
 * Builds a request from untrusted JSON-shaped data. `bank` comes from the
 * transport (the URL path, a CLI argument), not from the body.
 */
export function parseExportRequest(bank: string, body: unknown): ExportRequest {
	const raw = requireObject(body, 'body');
	const answers = raw.securityAnswers ?? [];
	if (!Array.isArray(answers)) {
		throw invalid('"securityAnswers" must be an array');
	}
	const securityAnswers = answers.map((entry, index) => {
		const path = `securityAnswers[${index}]`;
		const item = requireObject(entry, path);
		return {
			question: requireString(item, 'question', `${path}.question`),
			answer: requireString(item, 'answer', `${path}.answer`)
		};
	});
	if (raw.securityAnswer !== undefined && raw.securityAnswer !== null) {
		securityAnswers.push({
			question: WILDCARD_QUESTION,
			answer: requireString(raw, 'securityAnswer')
		});
	}
	const accountSuffix = requireString(raw, 'accountSuffix');
	if (!ACCOUNT_SUFFIX.test(accountSuffix)) {
		throw invalid('"accountSuffix" must be at least 4 digits');
	}
	const from = requireDate(raw, 'from');
	const to = requireDate(raw, 'to');
	if (from > to) {
		throw invalid('"from" must not be after "to"');
	}
	const request: ExportRequest = {
		bank,
		credentials: {
			username: requireString(raw, 'username'),
			password: requireString(raw, 'password'),
			securityAnswers
		},
		accountSuffix,
		from,
		to
	};
	if (raw.lastReference !== undefined && raw.lastReference !== null) {
		request.lastReference = requireString(raw, 'lastReference').trim();
	}
	return request;
}

/**
 * Builds a request from a queue job (contract C3): `bank` and the credentials
 * travel inside the decrypted JSON.
 */
export function parseJobRequest(body: unknown): ExportRequest {
	const raw = requireObject(body, 'job');
	const credentials = requireObject(raw.credentials, 'credentials');
	return parseExportRequest(requireString(raw, 'bank'), {
		...credentials,
		accountSuffix: raw.accountSuffix,
		from: raw.from,
		to: raw.to,
		lastReference: raw.lastReference
	});
}
