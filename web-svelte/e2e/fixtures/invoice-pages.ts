import { parseAmountsVersion, roundMoney } from '../../src/lib/domain/money';
import * as data from './data';

/**
 * The server's paged invoice list and dashboard summary over the notes the fake server holds, with the rules the real one
 * applies (see `backend/src/domain/invoice_page.rs` and the filter of `backend/src/infrastructure/postgres/invoices.rs`):
 * filters (the number is case-sensitive; the client document is compared normalized: separators stripped, upper-cased), each
 * order with ties newest first (date descending, then id descending, never reversed by the direction), the page and id caps,
 * and the figures of the summary. Every amount uses the note's own rounding version (`amounts_version`, 1 when absent),
 * through the app's own rounding functions.
 *
 * Differences from the real server, left on purpose: text orders (number, client) use `localeCompare`, not the server's
 * natural comparison; an invalid date range is not refused with 400; writes do not change the notes it serves.
 */
export interface Note {
	id: number;
	direction?: string;
	invoice_number?: string;
	date?: string;
	client_id?: number;
	currency_code?: string;
	currency_symbol?: string;
	exchange_rate?: number;
	rate_currency_code?: string;
	status?: string;
	amounts_version?: number;
	items?: { quantity: number; unit_price: number }[];
	taxes?: { rate: number }[];
	withholdings?: { amount?: number; rate?: number; base?: string }[];
}

export const DEFAULT_PAGE_SIZE = 25;
export const MAX_PAGE_SIZE = 100;
export const MAX_PAGE_IDS = 500;
const RECENT_COUNT = 6;
const SERIES_MONTHS = 6;

/** Rounds to cents with the app's own rounding of `version`, the twin of the server's (`src/lib/domain/money.ts`). */
const cents = (value: number, version = 1) => roundMoney(parseAmountsVersion(version), value);

function figures(note: Note) {
	const version = note.amounts_version ?? 1;
	const round = (value: number) => cents(value, version);
	const subtotal = round((note.items ?? []).reduce((sum, item) => sum + round(item.quantity * item.unit_price), 0));
	const taxes = round((note.taxes ?? []).reduce((sum, tax) => sum + round((subtotal * tax.rate) / 100), 0));
	const total = round(subtotal + taxes);
	const withheld = round(
		(note.withholdings ?? []).reduce((sum, item) => sum + (item.amount ?? round(((item.base === 'taxes' ? taxes : subtotal) * (item.rate ?? 0)) / 100)), 0)
	);
	return { total, due: round(total - withheld) };
}

const same = (a = '', b = '') => a.trim().toUpperCase() === b.trim().toUpperCase();

/** The net due in `code`, or null when the note cannot be converted exactly (its currency or its rate currency is `code`). */
function dueIn(note: Note, code: string): number | null {
	const { due } = figures(note);
	if (same(note.currency_code, code)) return due;
	if (same(note.rate_currency_code, code)) return cents(due / (note.exchange_rate || 1));
	return null;
}

interface Totals {
	currency_code: string;
	converted: number;
	others: { code: string; symbol: string; amount: number }[];
}

function totalsOf(notes: readonly Note[], code: string): Totals {
	let converted = 0;
	const others = new Map<string, { code: string; symbol: string; amount: number }>();
	for (const note of notes) {
		const known = dueIn(note, code);
		if (known !== null) {
			converted = cents(converted + known);
			continue;
		}
		const key = (note.currency_code ?? '').trim().toUpperCase();
		const other = others.get(key) ?? { code: key, symbol: note.currency_symbol ?? '', amount: 0 };
		other.amount = cents(other.amount + figures(note).due);
		others.set(key, other);
	}
	return { currency_code: code, converted, others: [...others.values()].sort((a, b) => a.code.localeCompare(b.code)) };
}

/** Compares without case or accents, digit runs by value. */
function natural(a: string, b: string): number {
	return a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' });
}

/** The server's `normalize_document`: separators stripped, upper-cased. */
const normalizeDocument = (value: string) => value.replace(/[-\s.]/g, '').toUpperCase();

const clientOf = (note: Note) => data.CLIENTS.find((client) => client.id === note.client_id);

/** Newest first, ties by id descending: the order of the default list and the tie-break of every other order. */
const newestFirst = (a: Note, b: Note) => (b.date ?? '').localeCompare(a.date ?? '') || b.id - a.id;

const SORTS = ['date_asc', 'date_desc', 'number_asc', 'number_desc', 'client_asc', 'client_desc', 'total_asc', 'total_desc'];

function positive(value: string | null, fallback: number): number | null {
	if (value === null) return fallback;
	return /^[1-9]\d*$/.test(value) ? Number(value) : null;
}

export type FakeAnswer = { status: number; body: unknown };

const invalid = (): FakeAnswer => ({ status: 400, body: { error: { code: 'request.invalid_query', message: 'invalid query' } } });

/** `GET /accounts/{id}/invoices/page`. */
export function invoicePage(notes: readonly Note[], params: URLSearchParams, currency: string): FakeAnswer {
	const page = positive(params.get('page'), 1);
	const requested = positive(params.get('page_size'), DEFAULT_PAGE_SIZE);
	if (page === null || requested === null) return invalid();
	const sort = params.get('sort') ?? 'date_desc';
	if (!SORTS.includes(sort)) return invalid();
	const pageSize = Math.min(requested, MAX_PAGE_SIZE);
	const direction = params.get('direction') ?? 'issued';
	const number = (params.get('number') ?? '').trim();
	const document = normalizeDocument(params.get('client_document') ?? '');
	const from = params.get('date_from') ?? '';
	const to = params.get('date_to') ?? '';
	const matching = notes.filter(
		(note) =>
			(note.direction ?? 'issued') === direction &&
			(note.invoice_number ?? '').includes(number) &&
			normalizeDocument(clientOf(note)?.document_number ?? '').includes(document) &&
			(from === '' || (note.date ?? '') >= from) &&
			(to === '' || (note.date ?? '') <= to)
	);
	const [column, way] = sort.split('_');
	const sign = way === 'asc' ? 1 : -1;
	const compare = (a: Note, b: Note): number => {
		switch (column) {
			case 'number':
				return natural(a.invoice_number ?? '', b.invoice_number ?? '');
			case 'client':
				return natural(clientOf(a)?.name ?? '', clientOf(b)?.name ?? '');
			case 'total':
				return figures(a).total - figures(b).total;
			default:
				return (a.date ?? '').localeCompare(b.date ?? '');
		}
	};
	// The sort key in the direction asked, then date descending and id descending whatever the direction.
	const ordered = [...matching].sort((a, b) => sign * compare(a, b) || newestFirst(a, b));
	const start = (page - 1) * pageSize;
	return {
		status: 200,
		body: {
			invoices: ordered.slice(start, start + pageSize),
			page,
			page_size: pageSize,
			count: matching.length,
			totals: totalsOf(matching, currency),
			ids: ordered.slice(0, MAX_PAGE_IDS).map((note) => note.id),
			ids_limit: MAX_PAGE_IDS,
			ids_truncated: ordered.length > MAX_PAGE_IDS
		}
	};
}

/** `GET /accounts/{id}/invoices/summary`. */
export function invoiceSummary(notes: readonly Note[], params: URLSearchParams): FakeAnswer {
	const code = params.get('display_currency') ?? '';
	const today = params.get('today') ?? '';
	if (!code || !/^\d{4}-\d{2}-\d{2}$/.test(today)) return invalid();
	const [year, month] = today.split('-').map(Number);
	const window = Array.from({ length: SERIES_MONTHS }, (_, index) => {
		const date = new Date(year, month - 1 - (SERIES_MONTHS - 1 - index), 1);
		return { year: date.getFullYear(), month: date.getMonth() + 1 };
	});
	const prefixOf = (w: { year: number; month: number }) => `${w.year}-${String(w.month).padStart(2, '0')}`;
	const counted = (list: readonly Note[]) => list.filter((note) => note.status !== 'ANULADA');
	const recent = (list: readonly Note[]) => [...list].sort(newestFirst).slice(0, RECENT_COUNT);
	const direction = (list: readonly Note[]) => {
		const live = counted(list);
		const thisMonth = live.filter((note) => (note.date ?? '').startsWith(prefixOf({ year, month })));
		return {
			count: list.length,
			month_count: thisMonth.length,
			month: totalsOf(thisMonth, code),
			total: totalsOf(live, code),
			pending: totalsOf(live.filter((note) => note.status === 'PENDIENTE'), code),
			monthly: window.map((w) => ({
				year: w.year,
				month: w.month,
				total: cents(live.filter((note) => (note.date ?? '').startsWith(prefixOf(w))).reduce((sum, note) => sum + (dueIn(note, code) ?? 0), 0))
			})),
			recent: recent(list)
		};
	};
	const issued = notes.filter((note) => (note.direction ?? 'issued') === 'issued');
	const received = notes.filter((note) => note.direction === 'received');
	const a = direction(issued);
	const b = direction(received);
	return {
		status: 200,
		body: {
			display_currency: code,
			today,
			partly_converted: counted(notes).some((note) => dueIn(note, code) === null),
			net_balance: cents(a.total.converted - b.total.converted),
			issued: a,
			received: b,
			recent: recent(notes)
		}
	};
}

/** How many notes each client, tax and withholding is used by (what the server adds to those answers). */
export function usageCounts(notes: readonly (Note & { client_id?: number; taxes?: { tax_id?: number | null }[]; withholdings?: { withholding_id?: number | null }[] })[]) {
	const count = (match: (note: (typeof notes)[number]) => boolean) => notes.filter(match).length;
	return {
		client: (id: number) => count((note) => note.client_id === id),
		tax: (id: number) => count((note) => (note.taxes ?? []).some((tax) => tax.tax_id === id)),
		withholding: (id: number) => count((note) => (note.withholdings ?? []).some((item) => item.withholding_id === id))
	};
}
