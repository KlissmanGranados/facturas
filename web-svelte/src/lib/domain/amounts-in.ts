import { needsExchangeRate, type Invoice, type InvoiceItem } from './invoice';
import { CURRENT_AMOUNTS_VERSION, roundMoney, type AmountsVersion } from './money';

/** Whether item prices are in the invoice currency or in a base currency converted at the rate. */
export const AMOUNTS_IN = ['invoice', 'base'] as const;
export type AmountsIn = (typeof AMOUNTS_IN)[number];

/** Unknown or missing values (an older server) read as `invoice`. */
export function parseAmountsIn(value: string | null | undefined): AmountsIn {
	return (value ?? '').trim().toLowerCase() === 'base' ? 'base' : 'invoice';
}

const sameCode = (a: string, b: string): boolean => a.trim().toUpperCase() === b.trim().toUpperCase();

/** A base-currency document needs a final currency different from its base (the rate currency). */
export const baseCurrencyConflict = (amountsIn: AmountsIn, currencyCode: string, rateCurrencyCode: string): boolean =>
	amountsIn === 'base' && sameCode(currencyCode, rateCurrencyCode);

/** The unit price in the invoice currency of a base price, rounded to cents with `version` like the server. */
export const convertedUnitPrice = (base: number, rate: number, version: AmountsVersion): number => roundMoney(version, base * rate);

/** The invoice with its lines priced as the server prices them: a base note converts every base price. */
export function pricedInvoice(invoice: Invoice): Invoice {
	if (invoice.amountsIn !== 'base') return invoice;
	return {
		...invoice,
		items: invoice.items.map((item) => ({ ...item, unitPrice: convertedUnitPrice(item.baseUnitPrice ?? 0, invoice.exchangeRate, invoice.amountsVersion) }))
	};
}

/**
 * The lines after switching the mode at `rate`. To `invoice`, the converted prices become the unit
 * prices. To `base`, each base price is seeded as `unit price / rate` (empty while there is no rate). Preparing a note
 * stores the current version's rounding, so that is the one used here.
 */
export function switchAmountsIn(items: InvoiceItem[], to: AmountsIn, rate: number): InvoiceItem[] {
	if (to === 'invoice') {
		return items.map((item) => ({
			...item,
			unitPrice: item.baseUnitPrice == null ? item.unitPrice : convertedUnitPrice(item.baseUnitPrice, rate, CURRENT_AMOUNTS_VERSION),
			baseUnitPrice: null
		}));
	}
	return items.map((item) => ({ ...item, baseUnitPrice: rate > 0 ? seededBasePrice(item.unitPrice, rate) : null }));
}

/** The base price that gives `unitPrice` back at `rate`: unit price / rate, rounded to cents (the current version; the server has no such step). */
const seededBasePrice = (unitPrice: number, rate: number): number => roundMoney(CURRENT_AMOUNTS_VERSION, unitPrice / rate);

/**
 * Fills the lines that have no base price from their unit price at `rate`, leaving the others alone:
 * the base prices of a note switched to base while it had no rate yet (both currencies were the same),
 * once the rate of the new base currency is known. Returns the same list when nothing changes.
 */
export function seedBasePrices(items: InvoiceItem[], rate: number): InvoiceItem[] {
	if (!(rate > 0) || items.every((item) => item.baseUnitPrice != null)) return items;
	return items.map((item) => (item.baseUnitPrice == null ? { ...item, baseUnitPrice: seededBasePrice(item.unitPrice, rate) } : item));
}

export type AmountsInProblem = 'editor.err_base_same' | 'editor.err_base_price';

/** i18n key of the first amounts-in problem the server would reject (`invoice.base_*`), or null. */
export function amountsInProblem(invoice: Invoice, items: InvoiceItem[]): AmountsInProblem | null {
	if (baseCurrencyConflict(invoice.amountsIn, invoice.currencyCode, invoice.rateCurrencyCode)) return 'editor.err_base_same';
	if (invoice.amountsIn === 'base' && items.some((item) => item.description.trim() !== '' && item.baseUnitPrice == null)) return 'editor.err_base_price';
	return null;
}

/** i18n key of the exchange-rate problem the server would reject (`invoice.exchange_rate_invalid`: finite and above 0 when the currencies differ), or null. */
export function exchangeRateProblem(invoice: Invoice): 'editor.err_rate_positive' | null {
	if (!needsExchangeRate(invoice)) return null;
	return Number.isFinite(invoice.exchangeRate) && invoice.exchangeRate > 0 ? null : 'editor.err_rate_positive';
}
