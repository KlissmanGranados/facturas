import { describe, expect, it } from 'vitest';
import { newInvoice, newInvoiceItem, subtotal, taxesTotal, total, type Invoice, type InvoiceItem } from './invoice';
import { convertedUnitPrice, pricedInvoice, switchAmountsIn } from './amounts-in';

/** Pins what the money code computes today for notes priced in their own currency and in base at a rate. */

const line = (patch: Partial<InvoiceItem>): InvoiceItem => ({ ...newInvoiceItem(), description: 'x', ...patch });
const tax = (rate: number) => ({ id: null, taxId: null, key: 't1', name: 'IVA', rate });

const note = (patch: Partial<Invoice>, items: InvoiceItem[]): Invoice => ({
	...newInvoice('issued'),
	currencyCode: 'USD',
	currencySymbol: '$',
	rateCurrencyCode: 'VES',
	rateCurrencySymbol: 'Bs',
	taxes: [tax(16)],
	items,
	...patch
});

describe('characterization: a note priced in its own currency', () => {
	const items = [line({ quantity: 3, unitPrice: 19.99 }), line({ quantity: 0.5, unitPrice: 33.33 })];

	it('totals the lines and taxes as before, and pricedInvoice returns the same object', () => {
		const invoice = note({ amountsIn: 'invoice', exchangeRate: 36.5 }, items);
		expect(pricedInvoice(invoice)).toBe(invoice);
		expect(subtotal(invoice)).toBe(76.64);
		expect(taxesTotal(invoice)).toBe(12.26);
		expect(total(invoice)).toBe(88.9);
	});
});

describe('characterization: a note priced in base at a rate', () => {
	it('converts every base price at round(base x rate) and totals from those', () => {
		const invoice = note({ amountsIn: 'base', exchangeRate: 36.4567 }, [line({ quantity: 2, baseUnitPrice: 2.74 }), line({ quantity: 1, baseUnitPrice: 10.5 })]);
		const priced = pricedInvoice(invoice);
		expect(priced.items.map((item) => item.unitPrice)).toEqual([convertedUnitPrice(2.74, 36.4567, 1), convertedUnitPrice(10.5, 36.4567, 1)]);
		expect(priced.items.map((item) => item.unitPrice)).toEqual([99.89, 382.8]);
		expect(subtotal(priced)).toBe(582.58);
		expect(total(priced)).toBe(675.79);
	});

	it('does not touch the stored unit price of the lines in the note', () => {
		const invoice = note({ amountsIn: 'base', exchangeRate: 40 }, [line({ unitPrice: 7, baseUnitPrice: 10 })]);
		pricedInvoice(invoice);
		expect(invoice.items[0].unitPrice).toBe(7);
	});
});

describe('characterization: switching when the currencies already differ', () => {
	it('seeds each base price as unit price / rate, rounded to cents, and leaves the unit price', () => {
		const result = switchAmountsIn([line({ quantity: 3, unitPrice: 100 }), line({ unitPrice: 0 })], 'base', 36.5);
		expect(result.map((item) => item.baseUnitPrice)).toEqual([2.74, 0]);
		expect(result.map((item) => item.unitPrice)).toEqual([100, 0]);
	});

	it('back to invoice makes the converted prices the unit prices and clears the base prices', () => {
		const result = switchAmountsIn([line({ unitPrice: 100, baseUnitPrice: 2.74 }), line({ unitPrice: 5, baseUnitPrice: null })], 'invoice', 36.5);
		expect(result.map((item) => item.unitPrice)).toEqual([100.01, 5]);
		expect(result.map((item) => item.baseUnitPrice)).toEqual([null, null]);
	});

	it('seeds nothing without a rate', () => {
		expect(switchAmountsIn([line({ unitPrice: 100 })], 'base', 0)[0].baseUnitPrice).toBeNull();
	});
});
