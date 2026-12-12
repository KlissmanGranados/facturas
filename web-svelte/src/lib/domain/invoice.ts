import { DEFAULT_CURRENCY_CODE, DEFAULT_CURRENCY_SYMBOL, type ExchangeRateSource } from './currency';
import type { AmountsIn } from './amounts-in';
import { isoDate } from './format';
import { CURRENT_AMOUNTS_VERSION, roundMoney, roundSum, type AmountsVersion } from './money';
import { taxAmount, taxAmountsByKey, type InvoiceTax } from './tax';
import { hasSubtrahend, subtrahendConvertible, withholdingAmount, type InvoiceWithholding } from './withholding';

/** Payment status; the wire values are the backend contract. */
export const INVOICE_STATUSES = ['PENDIENTE', 'PAGADA', 'ANULADA'] as const;
export type InvoiceStatus = (typeof INVOICE_STATUSES)[number];
export const DEFAULT_INVOICE_STATUS: InvoiceStatus = 'PENDIENTE';

/** Unknown or missing values (an older server) read as pending. */
export function parseInvoiceStatus(value: string): InvoiceStatus {
	const upper = value.trim().toUpperCase();
	return INVOICE_STATUSES.find((status) => status === upper) ?? DEFAULT_INVOICE_STATUS;
}

/**
 * `issued` = Cobrar (invoices the account sends, money in); `received` = Pagar
 * (invoices a supplier sent to the account, money out). Wire values.
 */
export const INVOICE_DIRECTIONS = ['issued', 'received'] as const;
export type InvoiceDirection = (typeof INVOICE_DIRECTIONS)[number];
export const DEFAULT_INVOICE_DIRECTION: InvoiceDirection = 'issued';

/** Unknown or missing values (an older server) read as issued. */
export function parseInvoiceDirection(value: string): InvoiceDirection {
	const lower = value.trim().toLowerCase();
	return INVOICE_DIRECTIONS.find((direction) => direction === lower) ?? DEFAULT_INVOICE_DIRECTION;
}

export interface InvoiceItem {
	id: number | null;
	invoiceId: number | null;
	description: string;
	quantity: number;
	unitPrice: number;
	/** Base-currency price of a base note's line (the server derives `unitPrice` from it); null otherwise. */
	baseUnitPrice?: number | null;
}

export function newInvoiceItem(): InvoiceItem {
	return { id: null, invoiceId: null, description: '', quantity: 1, unitPrice: 0, baseUnitPrice: null };
}

export function itemSubtotal(item: InvoiceItem, version: AmountsVersion): number {
	return roundMoney(version, item.quantity * item.unitPrice);
}

/** Date and reference of the bank movement that paid a note. */
export interface InvoicePayment {
	date: string;
	reference: string | null;
}

export interface Invoice {
	id: number | null;
	/** Immutable once saved; the counterparty (`clientId`) is the supplier when received. */
	direction: InvoiceDirection;
	/** Assigned by the server for both directions (read-only in the UI), from a sequence of its own per kind. */
	invoiceNumber: string;
	/** Payment notes only: the number the supplier gave its invoice, typed by the user (required). */
	supplierReference: string;
	/** Bank movement that settled a paid note (latest linked one); null while pending, voided or unreconciled. */
	payment: InvoicePayment | null;
	/** Issued only: fiscal notes and non-fiscal ones (`NF-` prefix) have separate number sequences; fixed once saved. */
	fiscal: boolean;
	date: string;
	clientId: number;
	notes: string;
	currencyCode: string;
	currencySymbol: string;
	/** Invoice-currency units per 1 rate-currency unit (1 USD = 36,50 VES). */
	exchangeRate: number;
	rateCurrencyCode: string;
	rateCurrencySymbol: string;
	/** Where the rate came from when it was a suggestion; null when typed by hand or on older notes. */
	exchangeRateSource: ExchangeRateSource | null;
	/** `invoice`: prices are in the note currency. `base`: prices are fixed in the rate (base) currency and converted at `exchangeRate`. */
	amountsIn: AmountsIn;
	/**
	 * The rounding rule every amount of this invoice is computed with (the server's `amounts_version`): a saved invoice keeps
	 * the one it was created or last edited with. A new invoice, and the editor's copy of any invoice, carry the current one.
	 */
	amountsVersion: AmountsVersion;
	/** Whether the note PDF goes in the email besides the flagged attachments. */
	attachPdf: boolean;
	items: InvoiceItem[];
	taxes: InvoiceTax[];
	withholdings: InvoiceWithholding[];
	status: InvoiceStatus;
	/** The recurring template that generated this invoice; null for hand-made ones. */
	recurringInvoiceId: number | null;
	/** Outcome of emailing the invoice to the client's billing address (server-owned). */
	email: InvoiceEmail;
	/** Read-only: the CC / BCC its next email would use (from its recurring template). */
	emailCc: string[];
	emailBcc: string[];
	/** Read-only: the sender its next email uses by default (its template's); null means the default sender. */
	emailSenderId: number | null;
	/** Read-only: the mail template its next email uses by default (its recurring template's); null means the default template. */
	emailTemplateId: number | null;
}

/** Who triggered the email; wire values. */
export type EmailMode = 'manual' | 'automatic';

export interface InvoiceEmail {
	/** ISO timestamp of the successful send; null until the invoice was emailed. */
	sentAt: string | null;
	sentTo: string | null;
	mode: EmailMode | null;
	/** Last failed attempt; cleared once an email goes out. */
	error: string | null;
	/** Name of the sender that sent it; null when unsent or the sender was deleted. */
	emailedVia: string | null;
	/** Name of the mail template used; null when unsent, generic text, or the template was deleted. */
	emailedTemplate: string | null;
	/** An earlier attempt may have reached the client but its outcome was never stored; sending again needs confirmation. */
	unconfirmed: boolean;
}

export const noEmail = (): InvoiceEmail => ({ sentAt: null, sentTo: null, mode: null, error: null, emailedVia: null, emailedTemplate: null, unconfirmed: false });

export function parseEmailMode(value: string | null | undefined): EmailMode | null {
	return value === 'manual' || value === 'automatic' ? value : null;
}

/**
 * What the invoice detail offers for emailing: nothing (`hidden`: received,
 * voided, or the user cannot write and it was never sent), the outcome
 * (`sent`), a disabled button because the client has no billing email, the
 * button (`ready`, which also covers retrying after a failure), or the button
 * that sends again knowingly (`unconfirmed`: an earlier attempt may have
 * reached the client and its outcome is unknown).
 */
export type EmailAction = 'hidden' | 'sent' | 'no_billing_email' | 'ready' | 'unconfirmed';

export function emailAction(invoice: Invoice, billingEmail: string, canWrite: boolean): EmailAction {
	if (invoice.direction !== 'issued' || invoice.id === null) return 'hidden';
	if (invoice.email.sentAt) return 'sent';
	if (!canWrite || invoice.status === 'ANULADA') return 'hidden';
	if (billingEmail.trim() === '') return 'no_billing_email';
	return invoice.email.unconfirmed ? 'unconfirmed' : 'ready';
}

/** Issued, still pending and never emailed: shown with a "not sent" badge. An unconfirmed attempt has its own state. */
export function isUnsent(invoice: Invoice): boolean {
	return invoice.direction === 'issued' && invoice.id !== null && invoice.status === 'PENDIENTE' && !invoice.email.sentAt && !invoice.email.unconfirmed;
}

/**
 * Issued, not voided, not recorded as sent, and an earlier attempt may have reached the client: shown with its own badge. Unlike
 * the "not sent" badge it does not depend on the payment status: a paid note can still be emailed twice.
 */
export function isEmailUnconfirmed(invoice: Invoice): boolean {
	return invoice.direction === 'issued' && invoice.id !== null && invoice.status !== 'ANULADA' && !invoice.email.sentAt && invoice.email.unconfirmed;
}

export function newInvoice(direction: InvoiceDirection = DEFAULT_INVOICE_DIRECTION): Invoice {
	return {
		id: null,
		direction,
		invoiceNumber: '',
		supplierReference: '',
		payment: null,
		fiscal: true,
		date: isoDate(new Date()),
		clientId: 0,
		notes: '',
		currencyCode: DEFAULT_CURRENCY_CODE,
		currencySymbol: DEFAULT_CURRENCY_SYMBOL,
		exchangeRate: 1,
		rateCurrencyCode: DEFAULT_CURRENCY_CODE,
		rateCurrencySymbol: DEFAULT_CURRENCY_SYMBOL,
		exchangeRateSource: null,
		amountsIn: 'invoice',
		amountsVersion: CURRENT_AMOUNTS_VERSION,
		attachPdf: true,
		items: [],
		taxes: [],
		withholdings: [],
		status: DEFAULT_INVOICE_STATUS,
		recurringInvoiceId: null,
		email: noEmail(),
		emailSenderId: null,
		emailTemplateId: null,
		emailCc: [],
		emailBcc: []
	};
}

export function billableItems(items: InvoiceItem[]): InvoiceItem[] {
	return items
		.filter((item) => item.description.trim() !== '')
		.map((item) => ({ ...item, description: item.description.trim() }));
}

export function subtotal(invoice: Invoice): number {
	const version = invoice.amountsVersion;
	return roundMoney(version, invoice.items.reduce((acc, item) => acc + itemSubtotal(item, version), 0));
}

export function taxesTotal(invoice: Invoice): number {
	const base = subtotal(invoice);
	const version = invoice.amountsVersion;
	return roundMoney(version, invoice.taxes.reduce((acc, tax) => acc + taxAmount(tax, base, version), 0));
}

export function total(invoice: Invoice): number {
	return roundMoney(invoice.amountsVersion, subtotal(invoice) + taxesTotal(invoice));
}

export function totalInRateCurrency(invoice: Invoice): number {
	return invoice.exchangeRate > 0 ? roundMoney(invoice.amountsVersion, total(invoice) / invoice.exchangeRate) : 0;
}

export function withholdingsTotal(invoice: Invoice): number {
	const base = subtotal(invoice);
	const taxes = taxesTotal(invoice);
	const lines = taxAmountsByKey(invoice.taxes, base, invoice.amountsVersion);
	return roundMoney(invoice.amountsVersion, invoice.withholdings.reduce((acc, item) => acc + withholdingAmount(item, base, taxes, invoice, lines), 0));
}

/** Withholdings with a subtrahend in a currency that is neither the invoice's nor its rate currency. */
export function withholdingsWithUnavailableCurrency(invoice: Invoice): InvoiceWithholding[] {
	return invoice.withholdings.filter((item) => hasSubtrahend(item, invoice.amountsVersion) && !subtrahendConvertible(item, invoice));
}

/** What is actually owed: the total minus the withholdings. */
export function amountDue(invoice: Invoice): number {
	return roundMoney(invoice.amountsVersion, total(invoice) - withholdingsTotal(invoice));
}

export function amountDueInRateCurrency(invoice: Invoice): number {
	return invoice.exchangeRate > 0 ? roundMoney(invoice.amountsVersion, amountDue(invoice) / invoice.exchangeRate) : 0;
}

const sameCode = (a: string, b: string) => a.trim().toUpperCase() === b.trim().toUpperCase();

export function needsExchangeRate(invoice: Invoice): boolean {
	return !sameCode(invoice.currencyCode, invoice.rateCurrencyCode);
}

export function totalIn(invoice: Invoice, code: string): number | null {
	if (sameCode(invoice.currencyCode, code)) return total(invoice);
	if (sameCode(invoice.rateCurrencyCode, code)) return totalInRateCurrency(invoice);
	return null;
}

/** The net due in `code`, or null when the invoice cannot be converted exactly. */
export function amountDueIn(invoice: Invoice, code: string): number | null {
	if (sameCode(invoice.currencyCode, code)) return amountDue(invoice);
	if (sameCode(invoice.rateCurrencyCode, code)) return amountDueInRateCurrency(invoice);
	return null;
}

export interface CurrencyAmount {
	code: string;
	symbol: string;
	amount: number;
}

export interface DisplayTotals {
	converted: number;
	others: CurrencyAmount[];
}

/** Sums in `code` the net due of what can be converted exactly; the rest stays per currency. */
export function displayTotals(invoices: Iterable<Invoice>, code: string): DisplayTotals {
	const totals: DisplayTotals = { converted: 0, others: [] };
	for (const invoice of invoices) {
		const known = amountDueIn(invoice, code);
		if (known !== null) {
			totals.converted = roundSum(totals.converted + known);
			continue;
		}
		const key = invoice.currencyCode.trim().toUpperCase();
		const other = totals.others.find((o) => o.code === key);
		if (other) other.amount = roundSum(other.amount + amountDue(invoice));
		else totals.others.push({ code: key, symbol: invoice.currencySymbol, amount: amountDue(invoice) });
	}
	totals.others.sort((a, b) => a.code.localeCompare(b.code));
	return totals;
}
