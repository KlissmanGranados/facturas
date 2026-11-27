// Reads the TSV the BDV gateway builds from BDVenlínea's "Consulta de
// movimientos" table (format BDV_ONLINE). There is no bank file: the backend
// receives these rows already parsed and re-validates them (balance chain,
// fingerprints), so rows go out oldest first.

import type { StatementParser } from '../../../application/ports.ts';
import { SyncError } from '../../../domain/errors.ts';
import type { Movement } from '../../../domain/statement.ts';
import { parseVesAmount } from '../shared/ves-amount.ts';
import { BDV_FORMAT, TSV_HEADER } from './bdv-format.ts';

const COLUMNS = TSV_HEADER.length;
/** `dd-mm-yyyy`, optionally followed by `HH:MM`. */
const DATE_TIME = /^(\d{2})-(\d{2})-(\d{4})(?: (\d{2}):(\d{2}))?$/;
/** The currency the table appends to amounts (`-1.250,00 Bs.`). */
const CURRENCY = /\s*(?:Bs\.?|VES)\s*$/i;

interface Row {
	movement: Movement;
	/** `YYYY-MM-DD HH:MM`, sortable. */
	at: string;
}

function parseDateTime(text: string): { bookedOn: string; at: string } | undefined {
	const match = DATE_TIME.exec(text);
	if (!match) {
		return undefined;
	}
	const [, day, month, year, hour = '00', minute = '00'] = match;
	const date = new Date(Date.UTC(Number(year), Number(month) - 1, Number(day)));
	if (date.getUTCMonth() !== Number(month) - 1 || date.getUTCDate() !== Number(day)) {
		return undefined;
	}
	const bookedOn = `${year}-${month}-${day}`;
	return { bookedOn, at: `${bookedOn} ${hour}:${minute}` };
}

const amount = (text: string): number | undefined => parseVesAmount(text.replace(CURRENCY, ''));

/** `DEBITO` / `DÉBITO` -> -1, `CREDITO` / `CRÉDITO` -> 1. */
function direction(indicator: string): -1 | 1 | undefined {
	const word = indicator.normalize('NFD').replace(/\p{Diacritic}/gu, '').toUpperCase();
	return word === 'DEBITO' ? -1 : word === 'CREDITO' ? 1 : undefined;
}

function parseRow(line: string): Row | undefined {
	const cells = line.split('\t').map((value) => value.trim());
	if (cells.length !== COLUMNS) {
		return undefined;
	}
	const [dateText, reference, description, indicator, amountText, balanceText] = cells;
	const when = parseDateTime(dateText);
	const sign = direction(indicator);
	const amountCents = amount(amountText);
	const balanceCents = amount(balanceText);
	// The reference may be empty: some movements (interest credits) have none.
	if (!when || !sign || amountCents === undefined || balanceCents === undefined) {
		return undefined;
	}
	// A debit that adds money (or a credit that takes it) means the columns were misread.
	if (amountCents * sign < 0) {
		return undefined;
	}
	return {
		at: when.at,
		movement: { bookedOn: when.bookedOn, reference, description, amountCents, balanceCents, rawLine: line }
	};
}

export class BdvOnlineParser implements StatementParser {
	readonly format = BDV_FORMAT;

	parse(text: string): Movement[] {
		const rows: Row[] = [];
		for (const [index, segment] of text.split('\n').entries()) {
			const line = segment.endsWith('\r') ? segment.slice(0, -1) : segment;
			if (line.trim() === '' || line.startsWith(`${TSV_HEADER[0]}\t`)) {
				continue;
			}
			const row = parseRow(line);
			if (!row) {
				// The line number only: statement text must never reach logs or errors.
				throw new SyncError('PARSE_FAILED', 'The movements table has a row that is not a movement', `line ${index + 1}`);
			}
			rows.push(row);
		}
		// The bank lists the newest movement first; the backend's balance chain wants the oldest first.
		if (rows.length > 1 && rows[0].at > rows[rows.length - 1].at) {
			rows.reverse();
		}
		return rows.map((row) => row.movement);
	}
}
