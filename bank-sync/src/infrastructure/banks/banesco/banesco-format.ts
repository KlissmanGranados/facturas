// Pure helpers for how BanescOnline presents data.

import { SyncError } from '../../../domain/errors.ts';

export interface SelectOption {
	value: string;
	text: string;
}

/** Banesco shows account numbers masked; the option ends with the account's last digits. */
export function pickAccountOption(options: SelectOption[], suffix: string): string | undefined {
	const matches = options.filter(
		(option) => option.value !== '' && option.text.replace(/\D/g, '').endsWith(suffix)
	);
	return matches.length === 1 ? matches[0].value : undefined;
}

/** `2026-11-27` -> `27/11/2026`, the format Banesco's date fields take. */
export function toBanescoDate(iso: string): string {
	const [year, month, day] = iso.split('-');
	return `${day}/${month}/${year}`;
}

/**
 * Statement bytes as text, like the backend's `decode_text`: UTF-8 (a BOM is
 * dropped); bytes that are not valid UTF-8 are read as Latin-1.
 */
export function decodeStatementBytes(bytes: Uint8Array): string {
	const start = bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf ? 3 : 0;
	const body = bytes.subarray(start);
	try {
		return new TextDecoder('utf-8', { fatal: true }).decode(body);
	} catch {
		return Array.from(body, (byte) => String.fromCharCode(byte)).join('');
	}
}

const LOGIN_ERROR_PATH = /\/Comunes\/Error\.aspx$/i;
const MAX_DETAIL_LENGTH = 200;

/** The page the login frame lands on when the bank refuses to go on (expired password, ...). */
export function isLoginErrorPage(url: string): boolean {
	return URL.canParse(url) && LOGIN_ERROR_PATH.test(new URL(url).pathname);
}

/**
 * Failure for the login error page, with the bank's text as detail. Once the
 * password was sent it is a rejected login, which is never retried: sending
 * the password again could get the bank user locked out.
 */
export function loginErrorPageFailure(pageText: string, passwordSubmitted: boolean): SyncError {
	const text = pageText
		.replace(/\s+/g, ' ')
		.trim()
		.replace(/^BANESCONLINE\s*/i, '')
		.replace(/\d{6,}/g, '***')
		.slice(0, MAX_DETAIL_LENGTH);
	const detail = text === '' ? 'Error.aspx without a message' : text;
	return passwordSubmitted
		? new SyncError('LOGIN_REJECTED', 'The bank rejected the login', detail)
		: new SyncError('BANK_UNAVAILABLE', 'The bank showed an error page during login', detail);
}
