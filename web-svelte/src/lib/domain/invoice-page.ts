import type { InvoiceFilter } from './filter';
import type { DisplayTotals, Invoice, InvoiceDirection } from './invoice';

/** Rows of one page of an invoice list. */
export const INVOICE_PAGE_SIZE = 25;

/** The orders the server sorts a page by: the column and the direction. Ties break newest first: date descending, then id descending, whatever the direction. */
export type InvoiceSort =
	| 'date_asc'
	| 'date_desc'
	| 'number_asc'
	| 'number_desc'
	| 'client_asc'
	| 'client_desc'
	| 'total_asc'
	| 'total_desc';

/** The order of the list when the user picked none: date, newest first. */
export const DEFAULT_INVOICE_SORT: InvoiceSort = 'date_desc';

/** What one page of an invoice list is asked for. */
export interface InvoicePageRequest {
	direction: InvoiceDirection;
	filter: InvoiceFilter;
	/** Starts at 1. */
	page: number;
	pageSize: number;
	sort: InvoiceSort;
}

/** One page of an invoice list with what the server knows about the whole filtered set. */
export interface InvoicePage {
	/** The notes of this page, in the requested order. */
	invoices: Invoice[];
	/** Starts at 1. */
	page: number;
	pageSize: number;
	/** How many notes the filters match, whatever the page. */
	count: number;
	/** Display totals of every matching note, in the account's currency. */
	totals: DisplayTotals;
	/** Ids of the matching notes in the requested order, at most `idsLimit`. */
	ids: number[];
	idsLimit: number;
	/** True when `ids` was cut at `idsLimit`: select-all and export cannot cover the whole set. */
	idsTruncated: boolean;
}

export interface MonthTotal {
	year: number;
	/** 1 to 12. */
	month: number;
	total: number;
}

/** The dashboard figures of one direction. */
export interface DirectionSummary {
	/** Every note of the direction, voided ones included. */
	count: number;
	monthCount: number;
	month: DisplayTotals;
	total: DisplayTotals;
	pending: DisplayTotals;
	/** The last six months, oldest first. */
	monthly: MonthTotal[];
	recent: Invoice[];
}

/** What the dashboard shows, computed by the server for the caller's date and the display currency. */
export interface InvoiceSummary {
	displayCurrency: string;
	/** The `YYYY-MM-DD` the figures were computed for. */
	today: string;
	partlyConverted: boolean;
	netBalance: number;
	issued: DirectionSummary;
	received: DirectionSummary;
	/** The latest notes of both directions, newest first. */
	recent: Invoice[];
}
