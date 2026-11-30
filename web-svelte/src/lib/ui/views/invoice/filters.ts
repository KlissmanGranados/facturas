import type { InvoiceFilter } from '#lib/domain';

/** How many of the invoice filter fields hold a value (blank ones do not count). */
export function activeFilterCount(filter: InvoiceFilter): number {
	return [filter.invoiceNumber, filter.clientDocument, filter.dateFrom, filter.dateTo].filter((value) => value.trim() !== '').length;
}

export type Period = 'any' | 'this_month' | 'last_month' | 'last_3_months' | 'custom';

export const PERIODS: Period[] = ['any', 'this_month', 'last_month', 'last_3_months', 'custom'];

const pad = (value: number) => String(value).padStart(2, '0');

/** Local calendar date as `YYYY-MM-DD` (the format the filter and the API use). */
function iso(date: Date): string {
	return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

/** The date range a preset stands for; `null` for `any` and `custom`, which do not own the dates. */
export function periodRange(period: Period, today: Date): { dateFrom: string; dateTo: string } | null {
	const year = today.getFullYear();
	const month = today.getMonth();
	switch (period) {
		case 'this_month':
			return { dateFrom: iso(new Date(year, month, 1)), dateTo: iso(today) };
		case 'last_month':
			return { dateFrom: iso(new Date(year, month - 1, 1)), dateTo: iso(new Date(year, month, 0)) };
		case 'last_3_months': {
			const lastDay = new Date(year, month - 2, 0).getDate();
			return { dateFrom: iso(new Date(year, month - 3, Math.min(today.getDate(), lastDay))), dateTo: iso(today) };
		}
		default:
			return null;
	}
}

/** The preset the filter's dates match, `any` when there are none and `custom` otherwise. */
export function periodOf(filter: InvoiceFilter, today: Date): Period {
	if (filter.dateFrom.trim() === '' && filter.dateTo.trim() === '') return 'any';
	for (const period of ['this_month', 'last_month', 'last_3_months'] as const) {
		const range = periodRange(period, today);
		if (range && range.dateFrom === filter.dateFrom && range.dateTo === filter.dateTo) return period;
	}
	return 'custom';
}

export type ChipKey = 'invoiceNumber' | 'clientDocument' | 'period';

export interface FilterChip {
	key: ChipKey;
	value: string;
}

/** One removable chip per active filter; both dates share the `period` chip. */
export function activeChips(filter: InvoiceFilter): FilterChip[] {
	const chips: FilterChip[] = [];
	if (filter.invoiceNumber.trim() !== '') chips.push({ key: 'invoiceNumber', value: filter.invoiceNumber.trim() });
	if (filter.clientDocument.trim() !== '') chips.push({ key: 'clientDocument', value: filter.clientDocument.trim() });
	const from = filter.dateFrom.trim();
	const to = filter.dateTo.trim();
	if (from !== '' || to !== '') chips.push({ key: 'period', value: `${from || '…'} – ${to || '…'}` });
	return chips;
}

/** The filter without the field(s) a chip stands for. */
export function clearChip(filter: InvoiceFilter, key: ChipKey): InvoiceFilter {
	if (key === 'period') return { ...filter, dateFrom: '', dateTo: '' };
	return { ...filter, [key]: '' };
}

/** A letter followed by digits (optionally dashed) reads as a RIF / document, anything else as a note number. */
const DOCUMENT_LIKE = /^[a-z]-?\d/i;

/** Applies the phone quick-search text: it fills the document or the number field, never both. */
export function quickFilter(filter: InvoiceFilter, query: string): InvoiceFilter {
	const text = query.trim();
	const document = DOCUMENT_LIKE.test(text);
	return { ...filter, invoiceNumber: document ? '' : text, clientDocument: document ? text : '' };
}
