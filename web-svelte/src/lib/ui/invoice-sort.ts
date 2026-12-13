import { DEFAULT_INVOICE_SORT, type InvoiceSort } from '#lib/domain';
import type { SortState } from './components/data-list';

const COLUMNS = ['date', 'number', 'client', 'total'] as const;

/** The server order of a header sort; no sort is the server's default (date, newest first). */
export function invoiceSortOf(state: SortState): InvoiceSort {
	if (!state || !(COLUMNS as readonly string[]).includes(state.id)) return DEFAULT_INVOICE_SORT;
	return `${state.id}_${state.direction}` as InvoiceSort;
}
