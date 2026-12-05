// Reads the TSV the Mercantil gateway builds from Mercantil en Línea Personas's
// "Mis movimientos" table (format MERCANTIL_ONLINE). Rows arrive newest first
// and are returned oldest first, without per-row running balances (Mercantil's
// table does not display one).

import type { StatementParser } from '../../../application/ports.ts';
import { SyncError } from '../../../domain/errors.ts';
import type { Movement } from '../../../domain/statement.ts';
import { parseVesAmount } from '../shared/ves-amount.ts';
import { MERCANTIL_FORMAT, parseMercantilDate, TSV_HEADER } from './mercantil-format.ts';

const COLUMNS = TSV_HEADER.length;
const CURRENCY = /\s*(?:Bs\.?|VES)\s*$/i;

interface Row {
	movement: Movement;
	bookedOn: string;
}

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
	const [dateText, reference, description, indicator, amountText] = cells;
	const bookedOn = parseMercantilDate(dateText);
	const sign = direction(indicator);
	const rawAmount = parseVesAmount(amountText.replace(CURRENCY, ''));
	if (!bookedOn || description === '' || !sign || rawAmount === undefined) {
		return undefined;
	}
	// Mercantil prints unsigned amounts and marks direction via the row icon;
	// if a minus sign is ever present, it must not contradict CREDITO.
	if (rawAmount < 0 && sign > 0) {
		return undefined;
	}
	const signed = rawAmount < 0 ? rawAmount : rawAmount * sign;
	const amountCents = signed === 0 ? 0 : signed;
	return {
		bookedOn,
		movement: {
			bookedOn,
			reference,
			description,
			amountCents,
			balanceCents: null,
			rawLine: line
		}
	};
}

export class MercantilOnlineParser implements StatementParser {
	readonly format = MERCANTIL_FORMAT;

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
		if (rows.length > 1 && rows[0].bookedOn > rows[rows.length - 1].bookedOn) {
			rows.reverse();
		}
		return rows.map((row) => row.movement);
	}
}
