import type { InvoiceFilter } from '#lib/domain';

/** How many of the invoice filter fields hold a value (blank ones do not count). */
export function activeFilterCount(filter: InvoiceFilter): number {
	return [filter.invoiceNumber, filter.clientDocument, filter.dateFrom, filter.dateTo].filter((value) => value.trim() !== '').length;
}
