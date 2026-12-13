import type { DirectionSummary, DisplayTotals, Invoice, InvoicePage, InvoiceSummary } from '#lib/domain';

/** Test support: the shapes the server answers for a page and for the summary, with nothing in them. */
const NONE: DisplayTotals = { converted: 0, others: [] };

export function emptyDirection(): DirectionSummary {
	return { count: 0, monthCount: 0, month: NONE, total: NONE, pending: NONE, monthly: [], recent: [] };
}

export function emptySummary(overrides: Partial<InvoiceSummary> = {}): InvoiceSummary {
	return {
		displayCurrency: 'USD',
		today: '2026-12-12',
		partlyConverted: false,
		netBalance: 0,
		issued: emptyDirection(),
		received: emptyDirection(),
		recent: [],
		...overrides
	};
}

export function pageOf(invoices: Invoice[], overrides: Partial<InvoicePage> = {}): InvoicePage {
	return {
		invoices,
		page: 1,
		pageSize: 25,
		count: invoices.length,
		totals: NONE,
		ids: invoices.flatMap((invoice) => (invoice.id === null ? [] : [invoice.id])),
		idsLimit: 500,
		idsTruncated: false,
		...overrides
	};
}
