import { describe, expect, it } from 'vitest';
import { newInvoice, newInvoiceItem, total, type InvoiceItem } from './invoice';
import {
	AMOUNTS_IN,
	amountsInProblem,
	baseCurrencyConflict,
	convertedUnitPrice,
	parseAmountsIn,
	pricedInvoice,
	switchAmountsIn
} from './amounts-in';
import { baseCurrencySame, newRecurring, parseAmountsIn as recurringParse, AMOUNTS_IN as recurringChoices } from './recurring';

const item = (patch: Partial<InvoiceItem>): InvoiceItem => ({ ...newInvoiceItem(), description: 'x', ...patch });

const baseNote = (items: InvoiceItem[], rate = 40) => ({
	...newInvoice('issued'),
	amountsIn: 'base' as const,
	currencyCode: 'VES',
	currencySymbol: 'Bs',
	rateCurrencyCode: 'USD',
	rateCurrencySymbol: '$',
	exchangeRate: rate,
	items
});

describe('shared helpers', () => {
	it('stay what recurring exposes', () => {
		expect(recurringChoices).toBe(AMOUNTS_IN);
		expect(recurringParse).toBe(parseAmountsIn);
		expect(parseAmountsIn(' BASE ')).toBe('base');
		expect(parseAmountsIn(undefined)).toBe('invoice');
		const recurring = { ...newRecurring(1), amountsIn: 'base' as const };
		expect(baseCurrencySame(recurring)).toBe(true);
		recurring.template.rateCurrencyCode = 'EUR';
		expect(baseCurrencySame(recurring)).toBe(false);
	});
});

describe('conversion in base mode', () => {
	it('prices a line at round(base x rate): 10 at 40 is 400', () => {
		expect(convertedUnitPrice(10, 40, 1)).toBe(400);
		expect(convertedUnitPrice(0.333, 40, 1)).toBe(13.32);
	});

	it('computes the totals from the converted prices', () => {
		const note = baseNote([item({ quantity: 2, baseUnitPrice: 10 }), item({ baseUnitPrice: 0.333 })]);
		const priced = pricedInvoice(note);
		expect(priced.items.map((line) => line.unitPrice)).toEqual([400, 13.32]);
		expect(total(priced)).toBe(813.32);
	});

	it('leaves an invoice-mode note untouched', () => {
		const note = { ...baseNote([item({ unitPrice: 5, baseUnitPrice: 10 })]), amountsIn: 'invoice' as const };
		expect(pricedInvoice(note)).toBe(note);
	});
});

describe('switching mode', () => {
	it('base to invoice keeps the converted prices as unit prices', () => {
		const result = switchAmountsIn([item({ baseUnitPrice: 10, unitPrice: 0 })], 'invoice', 40);
		expect(result[0]).toMatchObject({ unitPrice: 400, baseUnitPrice: null });
	});

	it('invoice to base seeds unit price / rate, rounded to 2 decimals', () => {
		const result = switchAmountsIn([item({ unitPrice: 100 })], 'base', 30);
		expect(result[0].baseUnitPrice).toBe(3.33);
	});

	it('invoice to base seeds empty without a rate', () => {
		expect(switchAmountsIn([item({ unitPrice: 100 })], 'base', 0)[0].baseUnitPrice).toBeNull();
	});
});

describe('validation', () => {
	it('blocks base with equal currencies, case-insensitively', () => {
		expect(baseCurrencyConflict('base', 'usd', 'USD')).toBe(true);
		expect(baseCurrencyConflict('invoice', 'USD', 'USD')).toBe(false);
		const note = { ...baseNote([item({ baseUnitPrice: 1 })]), currencyCode: 'usd', rateCurrencyCode: 'USD' };
		expect(amountsInProblem(note, note.items)).toBe('editor.err_base_same');
	});

	it('requires a base price on every described line', () => {
		const lines = [item({ baseUnitPrice: 1 }), item({ baseUnitPrice: null }), item({ description: '', baseUnitPrice: null })];
		expect(amountsInProblem(baseNote(lines), lines)).toBe('editor.err_base_price');
		expect(amountsInProblem(baseNote(lines.slice(0, 1)), lines.slice(0, 1))).toBeNull();
		expect(amountsInProblem({ ...baseNote(lines), amountsIn: 'invoice' }, lines)).toBeNull();
	});
});
