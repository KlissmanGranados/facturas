// Port of the backend's Banesco TXT parser (backend/src/application/statements/
// banesco.rs) and of `parse_ves_amount` (backend/src/domain/statement.rs).
// Keep both in step: the backend re-validates what this produces, and contract
// rule C6 requires identical rows for the same text.

import type { StatementParser } from '../../../application/ports.ts';
import { SyncError } from '../../../domain/errors.ts';
import type { Movement } from '../../../domain/statement.ts';

export const BANESCO_FORMAT = 'BANESCO_TXT';

const DATE_LENGTH = 10;
/** Date, reference, at least one description word, amount, balance. */
const MIN_TOKENS = 5;
const FRACTION_DIGITS = 2;

// Rust's `char::is_whitespace` (Unicode White_Space). JS `trim` differs
// (it also strips the BOM), so the set is spelled out.
const WS = '\\t\\n\\v\\f\\r \\u0085\\u00a0\\u1680\\u2000-\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000';
const LEADING_WS = new RegExp(`^[${WS}]+`);
const TRAILING_WS = new RegExp(`[${WS}]+$`);
const WS_RUN = new RegExp(`[${WS}]+`);

const trim = (value: string): string => value.replace(LEADING_WS, '').replace(TRAILING_WS, '');
const trimEnd = (value: string): string => value.replace(TRAILING_WS, '');
const splitWhitespace = (value: string): string[] => trim(value).split(WS_RUN).filter((token) => token !== '');

const DIGITS = /^\d+$/;
const DATE = /^(\d{1,2})\/(\d{1,2})\/(\d+)$/;

/**
 * Cents of an amount written the Venezuelan way (`-1.234,56`, `+0,00`,
 * `1234,50`) or with a dot decimal (`0.00`). Exactly two decimals are
 * required, so `1.234` (a thousands group) is rejected as ambiguous.
 * Undefined when the text is not an amount. Values beyond 2^53 cents are
 * refused (the backend allows up to 2^63).
 */
export function parseVesAmount(input: string): number | undefined {
	const raw = trim(input);
	if (raw === '') {
		return undefined;
	}
	let negative = false;
	let unsigned = raw;
	if (raw[0] === '-') {
		negative = true;
		unsigned = raw.slice(1);
	} else if (raw[0] === '+') {
		unsigned = raw.slice(1);
	}
	let integer: string;
	let fraction: string;
	const comma = unsigned.lastIndexOf(',');
	if (comma >= 0) {
		integer = unsigned.slice(0, comma);
		fraction = unsigned.slice(comma + 1);
	} else {
		const dot = unsigned.lastIndexOf('.');
		if (dot < 0 || unsigned.slice(0, dot).includes('.')) {
			return undefined;
		}
		integer = unsigned.slice(0, dot);
		fraction = unsigned.slice(dot + 1);
	}
	if (fraction.length !== FRACTION_DIGITS || !DIGITS.test(fraction)) {
		return undefined;
	}
	const [first, ...rest] = integer.split('.');
	const groupedOk = rest.every((group) => group.length === 3) && (rest.length === 0 || (first.length >= 1 && first.length <= 3));
	if (!groupedOk || ![first, ...rest].every((group) => DIGITS.test(group))) {
		return undefined;
	}
	const cents = Number([first, ...rest].join('') + fraction);
	if (!Number.isSafeInteger(cents)) {
		return undefined;
	}
	return negative ? 0 - cents || 0 : cents;
}

/** A calendar date as `d/m/Y` (chrono's `%d/%m/%Y`), or undefined. */
function parseDate(token: string): string | undefined {
	const match = DATE.exec(token);
	if (!match) {
		return undefined;
	}
	const [day, month, year] = [Number(match[1]), Number(match[2]), Number(match[3])];
	const date = new Date(Date.UTC(2000, month - 1, day));
	date.setUTCFullYear(year);
	if (year > 9999 || date.getUTCFullYear() !== year || date.getUTCMonth() !== month - 1 || date.getUTCDate() !== day) {
		return undefined;
	}
	return `${String(year).padStart(4, '0')}-${String(month).padStart(2, '0')}-${String(day).padStart(2, '0')}`;
}

function isHeader(line: string): boolean {
	const start = line.replace(LEADING_WS, '');
	return start.startsWith('Fecha') && start.includes('Referencia') && start.includes('Monto') && start.includes('Saldo');
}

function parseRow(line: string): Movement | undefined {
	const tokens = splitWhitespace(line);
	if (tokens.length < MIN_TOKENS) {
		return undefined;
	}
	const last = tokens.length - 1;
	if (tokens[0].length !== DATE_LENGTH) {
		return undefined;
	}
	const bookedOn = parseDate(tokens[0]);
	const reference = tokens[1];
	if (bookedOn === undefined || !DIGITS.test(reference)) {
		return undefined;
	}
	// The amount always carries an explicit sign; the balance may be negative.
	const amountText = tokens[last - 1];
	if (!amountText.startsWith('+') && !amountText.startsWith('-')) {
		return undefined;
	}
	const amountCents = parseVesAmount(amountText);
	const balanceCents = parseVesAmount(tokens[last]);
	if (amountCents === undefined || balanceCents === undefined) {
		return undefined;
	}
	return {
		bookedOn,
		reference,
		description: tokens.slice(2, last - 1).join(' '),
		amountCents,
		balanceCents,
		rawLine: trimEnd(line)
	};
}

export class BanescoTxtParser implements StatementParser {
	readonly format = BANESCO_FORMAT;

	parse(text: string): Movement[] {
		const movements: Movement[] = [];
		const lines = text.split('\n');
		for (const [index, segment] of lines.entries()) {
			const line = segment.endsWith('\r') ? segment.slice(0, -1) : segment;
			if (trim(line) === '') {
				continue;
			}
			if (isHeader(line)) {
				continue;
			}
			const movement = parseRow(line);
			if (!movement) {
				// The line number only: statement text must never reach logs or errors.
				throw new SyncError('PARSE_FAILED', 'The statement has a line that is not a movement', `line ${index + 1}`);
			}
			movements.push(movement);
		}
		return movements;
	}
}
