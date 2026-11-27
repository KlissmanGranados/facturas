// Port of the backend's Banesco TXT parser (backend/src/application/statements/
// banesco.rs) and of `parse_ves_amount` (backend/src/domain/statement.rs).
// Keep both in step: the backend re-validates what this produces, and contract
// rule C6 requires identical rows for the same text.

import type { StatementParser } from '../../../application/ports.ts';
import { SyncError } from '../../../domain/errors.ts';
import type { Movement } from '../../../domain/statement.ts';
import { parseVesAmount } from '../shared/ves-amount.ts';

export { parseVesAmount };

export const BANESCO_FORMAT = 'BANESCO_TXT';

const DATE_LENGTH = 10;
/** Date, reference, at least one description word, amount, balance. */
const MIN_TOKENS = 5;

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
