// Pure helpers for how Mercantil en Línea Personas presents accounts,
// month selectors and movement rows.

export const MERCANTIL_FORMAT = 'MERCANTIL_ONLINE';

/** Columns serialized from Mercantil's movements table. */
export const TSV_HEADER = ['Fecha', 'Referencia', 'Descripción', 'Tipo', 'Monto'];

/** One non-summary row from Mercantil's movements table. */
export interface MercantilRow {
	date: string;
	reference: string;
	description: string;
	indicator: string;
	amount: string;
}

const MONTHS: Record<string, number> = {
	enero: 1,
	febrero: 2,
	marzo: 3,
	abril: 4,
	mayo: 5,
	junio: 6,
	julio: 7,
	agosto: 8,
	septiembre: 9,
	setiembre: 9,
	octubre: 10,
	noviembre: 11,
	diciembre: 12
};

const DATE_DMY = /^(\d{2})\/(\d{2})\/(\d{4})(?:\s+(\d{2}):(\d{2}))?$/;
const SYNTHETIC_DESCRIPTION = /^saldo\s+(inicial|final)$/i;
const ZERO_REFERENCE = /^0+$/;
const BANK_HOST = /(^|\.)mercantilbanco\.com$/i;

/** Whitespace (tabs and newlines included) collapsed so a cell never breaks the TSV. */
const cell = (value: string): string => value.replace(/\s+/g, ' ').trim();

/** Serializes rows as TSV: header line followed by one line per movement. */
export function toTsv(rows: MercantilRow[]): string {
	const lines = rows.map((row) =>
		[row.date, row.reference, row.description, row.indicator, row.amount].map(cell).join('\t')
	);
	return [TSV_HEADER.join('\t'), ...lines].map((line) => `${line}\n`).join('');
}

/**
 * Mercantil masks account numbers as `Cuenta Corriente •••• 3245` or `••••3245`.
 * Picks the single entry that matches `suffix`, comparing against the visible digits:
 * - suffix no longer than the trailing digit run: the run must end with the suffix;
 * - suffix longer than the run (the bank shows fewer digits than were saved): the run
 *   must have at least 4 digits and the suffix must end with it.
 * Empty entries never match. Returns undefined unless exactly one entry matches.
 */
export function accountOptionIndex(accounts: string[], suffix: string): number | undefined {
	const found = accounts.flatMap((text, index) => {
		const trailing = /(\d+)\D*$/.exec(text.trim())?.[1] ?? '';
		if (trailing === '') {
			return [];
		}
		const matches =
			suffix.length <= trailing.length
				? trailing.endsWith(suffix)
				: trailing.length >= 4 && suffix.endsWith(trailing);
		return matches ? [index] : [];
	});
	return found.length === 1 ? found[0] : undefined;
}

/** Parses `dd/mm/yyyy` (with optional `HH:MM`) into ISO `YYYY-MM-DD`. */
export function parseMercantilDate(text: string): string | undefined {
	const match = DATE_DMY.exec(text.trim());
	if (!match) {
		return undefined;
	}
	const [, day, month, year] = match;
	const date = new Date(Date.UTC(Number(year), Number(month) - 1, Number(day)));
	if (date.getUTCMonth() !== Number(month) - 1 || date.getUTCDate() !== Number(day)) {
		return undefined;
	}
	return `${year}-${month}-${day}`;
}

/**
 * Mercantil places synthetic `Saldo Final` and `Saldo Inicial` rows with a
 * zero reference (`000000000000000`) inside the movements table.
 */
export function isSyntheticSummaryRow(reference: string, description: string): boolean {
	return ZERO_REFERENCE.test(reference.trim()) && SYNTHETIC_DESCRIPTION.test(description.trim());
}

export interface ResolvedMonthOption {
	index: number;
	year: number;
	month: number;
	start: string;
	end: string;
}

function normalizeMonthWord(text: string): string {
	return text
		.normalize('NFD')
		.replace(/\p{Diacritic}/gu, '')
		.toLowerCase()
		.trim();
}

function monthBounds(year: number, month: number): { start: string; end: string } {
	const mm = String(month).padStart(2, '0');
	const lastDay = new Date(Date.UTC(year, month, 0)).getUTCDate();
	const dd = String(lastDay).padStart(2, '0');
	return { start: `${year}-${mm}-01`, end: `${year}-${mm}-${dd}` };
}

/**
 * Resolves Mercantil's month dropdown options (newest first) into calendar month
 * ranges. Handles options that show only the month name (`"Diciembre"`, with the
 * year in a hint) as well as options that include the year (`"Diciembre 2026"`).
 */
export function resolveMonthOptions(optionTexts: string[], anchorYear: number): ResolvedMonthOption[] {
	const resolved: ResolvedMonthOption[] = [];
	let currentYear = anchorYear;
	let previousMonth: number | undefined;

	for (const [index, raw] of optionTexts.entries()) {
		const normalized = normalizeMonthWord(raw);
		const monthEntry = Object.entries(MONTHS).find(([name]) => normalized.includes(name));
		if (!monthEntry) {
			continue;
		}
		const month = monthEntry[1];
		const explicitYear = /\b((?:19|20)\d{2})\b/.exec(normalized);
		if (explicitYear) {
			currentYear = Number(explicitYear[1]);
		} else if (previousMonth !== undefined && month > previousMonth) {
			// Descending rolling window wrapped from January back to December.
			currentYear -= 1;
		}
		previousMonth = month;
		const { start, end } = monthBounds(currentYear, month);
		resolved.push({ index, year: currentYear, month, start, end });
	}
	return resolved;
}

/** Indices of month options whose calendar dates overlap `[from, to]`, newest first. */
export function selectMonthsForPeriod(
	optionTexts: string[],
	anchorYear: number,
	from: string,
	to: string
): number[] {
	return resolveMonthOptions(optionTexts, anchorYear)
		.filter((option) => option.start <= to && option.end >= from)
		.map((option) => option.index);
}

/** Whether the automated browser may make this request: Mercantil's own hosts only. */
export function isBankRequest(url: string): boolean {
	let parsed: URL;
	try {
		parsed = new URL(url);
	} catch {
		return false;
	}
	if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
		// data:, blob: and the like stay inside the browser.
		return true;
	}
	return BANK_HOST.test(parsed.hostname);
}
