import { describe, expect, it } from 'vitest';
import { newInvoice, newInvoiceItem, total, type Invoice, type InvoiceItem } from './invoice';
import { pricedInvoice, seedBasePrices, switchAmountsIn } from './amounts-in';

/**
 * Invariant: switching how amounts are entered never changes what the note is worth in its own currency;
 * the base prices right after the switch are the ones that give the existing prices back at the rate in
 * effect (unit price / rate, rounded to cents like the rest of the app).
 */

const line = (patch: Partial<InvoiceItem>): InvoiceItem => ({ ...newInvoiceItem(), description: 'x', ...patch });
const tax = (rate: number) => ({ id: null, taxId: null, key: 't1', name: 'IVA', rate });

const noteIn = (mode: 'invoice' | 'base', rate: number, items: InvoiceItem[]): Invoice => ({
	...newInvoice('issued'),
	amountsIn: mode,
	currencyCode: 'USD',
	currencySymbol: '$',
	rateCurrencyCode: 'VES',
	rateCurrencySymbol: 'Bs',
	exchangeRate: rate,
	taxes: [tax(16)],
	items
});

/** The same-currency switch: nothing is priced until the default base currency brings its rate, then the lines are seeded. */
const switchSameCurrency = (items: InvoiceItem[], newRate: number) => seedBasePrices(switchAmountsIn(items, 'base', 0), newRate);

describe('seedBasePrices', () => {
	it('fills only the lines with no base price, as unit price / rate', () => {
		const result = seedBasePrices([line({ unitPrice: 100 }), line({ unitPrice: 50, baseUnitPrice: 9 })], 40);
		expect(result.map((item) => item.baseUnitPrice)).toEqual([2.5, 9]);
		expect(result.map((item) => item.unitPrice)).toEqual([100, 50]);
	});

	it('returns the same list when there is no rate or nothing to fill', () => {
		const items = [line({ unitPrice: 100 })];
		expect(seedBasePrices(items, 0)).toBe(items);
		const filled = [line({ unitPrice: 100, baseUnitPrice: 1 })];
		expect(seedBasePrices(filled, 40)).toBe(filled);
	});
});

describe('switching to base while both currencies are the same (S36)', () => {
	it('keeps the audit example: a line of 100 stays 100 once the default base currency brings its rate', () => {
		const before = noteIn('invoice', 1, [line({ unitPrice: 100 })]);
		const items = switchSameCurrency(before.items, 40);
		expect(items[0].baseUnitPrice).toBe(2.5);
		expect(total(pricedInvoice(noteIn('base', 40, items)))).toBe(total(before));
	});

	it('keeps a quantity that is not 1, several lines and taxes', () => {
		const before = noteIn('invoice', 1, [line({ quantity: 3, unitPrice: 20 }), line({ quantity: 0.5, unitPrice: 50 }), line({ quantity: 12, unitPrice: 4 })]);
		const after = noteIn('base', 40, switchSameCurrency(before.items, 40));
		expect(total(pricedInvoice(after))).toBe(total(before));
	});

	it('with a rate of many decimals the base price reproduces the price within the cent the base rounding allows', () => {
		const before = noteIn('invoice', 1, [line({ unitPrice: 100 })]);
		const items = switchSameCurrency(before.items, 36.4567891);
		expect(items[0].baseUnitPrice).toBe(2.74);
		// 2.74 x 36.4567891 = 99.89 (the nearest base cents to 100 give 99.89 or 100.25): the exactness is limited by the cents, not by the switch.
		expect(pricedInvoice(noteIn('base', 36.4567891, items)).items[0].unitPrice).toBe(99.89);
	});

	it('never shows the old rate-1 seed: the base price is not the unit price', () => {
		const items = switchSameCurrency([line({ unitPrice: 100 })], 36.5);
		expect(items[0].baseUnitPrice).not.toBe(100);
	});
});

describe('switching to base and back', () => {
	it('lands on the same unit prices when the base prices convert back exactly', () => {
		const start = [line({ quantity: 2, unitPrice: 100 }), line({ unitPrice: 250 })];
		const base = switchAmountsIn(start, 'base', 40);
		expect(switchAmountsIn(base, 'invoice', 40).map((item) => item.unitPrice)).toEqual([100, 250]);
	});
});

describe('switching when the currencies already differ (existing behaviour)', () => {
	it('seeds at the rate in the note, as before', () => {
		expect(switchAmountsIn([line({ unitPrice: 100 })], 'base', 40)[0].baseUnitPrice).toBe(2.5);
	});
});
