// Pure helpers for how BDVenlínea presents data.

export const BDV_FORMAT = 'BDV_ONLINE';

/** The movements table's columns, in the order the bank shows them. */
export const TSV_HEADER = ['Fecha', 'Referencia', 'Descripción', 'Débito / Crédito', 'Monto', 'Saldo'];

/** One row of the "Consulta de movimientos" table, cell texts as displayed. */
export interface BdvRow {
	date: string;
	reference: string;
	description: string;
	indicator: string;
	amount: string;
	balance: string;
}

/** Whitespace (tabs and newlines included) collapsed, so a cell never breaks the TSV. */
const cell = (value: string): string => value.replace(/\s+/g, ' ').trim();

/** The table as TSV: a header line, then one line per row in the order given. */
export function toTsv(rows: BdvRow[]): string {
	const lines = rows.map((row) =>
		[row.date, row.reference, row.description, row.indicator, row.amount, row.balance].map(cell).join('\t')
	);
	return [TSV_HEADER.join('\t'), ...lines].map((line) => `${line}\n`).join('');
}

/**
 * BDV masks account numbers as `0102***8348`. The account matches when its
 * trailing digit run (after the mask) ends with the suffix; exactly one must.
 */
export function accountRowIndex(accounts: string[], suffix: string): number | undefined {
	const matches = accounts.flatMap((text, index) => {
		const trailing = /(\d+)\D*$/.exec(text.trim())?.[1] ?? '';
		return trailing.endsWith(suffix) ? [index] : [];
	});
	return matches.length === 1 ? matches[0] : undefined;
}

/** `1 - 10 de 58` -> 58: how many rows the table holds across every page. */
export function paginatorTotal(label: string): number | undefined {
	const match = /de\s+(\d+)\s*$/.exec(label.trim());
	return match ? Number(match[1]) : undefined;
}

const BANK_HOST = /(^|\.)banvenez\.com(\.ve)?$/i;
/**
 * BDVenlínea's index.html loads an obfuscated loader that injects a script
 * from an unrelated Netlify host (found 2026-11-27). It never runs here.
 */
const BLOCKED_PATH = /bdv81mjs/i;

/** Whether the automated browser may make this request: the bank's own hosts only. */
export function isBankRequest(url: string): boolean {
	let parsed: URL;
	try {
		parsed = new URL(url);
	} catch {
		return false;
	}
	if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
		// data:, blob: and the like never leave the browser.
		return true;
	}
	return BANK_HOST.test(parsed.hostname) && !BLOCKED_PATH.test(parsed.pathname);
}
