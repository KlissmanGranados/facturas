import { describe, expect, it } from 'vitest';
import { newInvoice, withholdingsTotal, type Invoice, type InvoiceWithholding } from '.';
import { DEFAULT_TAX_UNIT_FACTOR, hasSubtrahend, subtrahendConvertible, taxUnitSubtrahend, validateSubtrahendFactor, withholdingAmount } from './withholding';

const ves = { amountsVersion: 1 as const, currencyCode: 'VES', rateCurrencyCode: 'USD', exchangeRate: 40 };
const islr = (overrides: Partial<InvoiceWithholding> = {}): InvoiceWithholding => ({
	id: null,
	withholdingId: 1,
	name: 'ISLR',
	rate: 3,
	base: 'subtotal',
	subtrahendKind: 'tax_unit_factor',
	subtrahendFactor: DEFAULT_TAX_UNIT_FACTOR,
	taxUnitValue: 43,
	...overrides
});
const document = (withholdings: InvoiceWithholding[], price: number, currencyCode = 'VES', rateCurrencyCode = 'USD'): Invoice => ({
	...newInvoice(),
	currencyCode,
	rateCurrencyCode,
	exchangeRate: 40,
	items: [{ id: null, invoiceId: null, description: 'x', quantity: 1, unitPrice: price }],
	taxes: [],
	withholdings
});

describe('subtrahend from the tax unit', () => {
	it('computes U.T. 43, 3 %, factor 83,3334 as 107,50 and the withholding on 10.000 Bs as 192,50', () => {
		expect(DEFAULT_TAX_UNIT_FACTOR).toBe(83.3334);
		expect(taxUnitSubtrahend(43, 3, 83.3334, 1)).toBe(107.5);
		expect(withholdingAmount(islr(), 10000, 0, ves)).toBe(192.5);
		expect(withholdingsTotal(document([islr()], 10000))).toBe(192.5);
	});

	it('clamps to 0 when the base is small (1.000 Bs)', () => {
		expect(withholdingAmount(islr(), 1000, 0, ves)).toBe(0);
	});

	it('has no subtrahend until the U.T. is known', () => {
		const pending = islr({ taxUnitValue: null });
		expect(hasSubtrahend(pending, 1)).toBe(false);
		expect(withholdingAmount(pending, 10000, 0, ves)).toBe(300);
	});

	it('is in bolivares: it cannot convert on a note that is neither in VES nor rated in VES', () => {
		expect(subtrahendConvertible(islr(), ves)).toBe(true);
		expect(subtrahendConvertible(islr(), { ...ves, currencyCode: 'USD', rateCurrencyCode: 'VES', exchangeRate: 40 })).toBe(true);
		expect(subtrahendConvertible(islr(), { ...ves, currencyCode: 'USD', rateCurrencyCode: 'EUR', exchangeRate: 1.1 })).toBe(false);
	});

	it('converts with the rate when the rate currency is VES (107,50 Bs at 0,025 USD per Bs = 2,69 USD)', () => {
		expect(withholdingAmount(islr(), 10000, 0, { ...ves, currencyCode: 'USD', rateCurrencyCode: 'VES', exchangeRate: 0.025 })).toBe(297.31);
	});
});

describe('fixed and none subtrahends are unchanged', () => {
	it('computes a fixed amount and a missing kind exactly as before', () => {
		const fixed = { subtrahend: 20, subtrahendCurrencyCode: 'VES', subtrahendCurrencySymbol: 'Bs' };
		expect(withholdingAmount(islr({ subtrahendKind: 'fixed', subtrahendFactor: null, taxUnitValue: null, ...fixed }), 10000, 0, ves)).toBe(280);
		expect(withholdingAmount(islr({ subtrahendKind: undefined, subtrahendFactor: undefined, taxUnitValue: undefined, ...fixed }), 10000, 0, ves)).toBe(280);
		expect(withholdingAmount(islr({ subtrahendKind: 'none', subtrahendFactor: null, taxUnitValue: 43, subtrahend: null }), 10000, 0, ves)).toBe(300);
	});
});

describe('factor validation', () => {
	it('accepts a finite number above 0 only', () => {
		expect(validateSubtrahendFactor(83.3334)).toBeNull();
		for (const bad of [0, -1, Number.NaN, Number.POSITIVE_INFINITY, null]) expect(validateSubtrahendFactor(bad)).toBe('withholdings.err_factor');
	});
});

describe("the order of operations is the server's", () => {
	// The server stores `ut * (rate / 100) * factor` when a note is saved, and the browser recomputes it on every view.
	// Another order of the same product (`ut * rate * factor / 100`) gives 2295,20 at version 1 for this input, a cent
	// away from what the server stored. The exact product is 2295,195: version 2 rounds it up in either order.
	it('rounds U.T. 156,25, 12 %, factor 122,4104 as the server does at each version', () => {
		expect(taxUnitSubtrahend(156.25, 12, 122.4104, 1)).toBe(2295.19);
		expect(taxUnitSubtrahend(156.25, 12, 122.4104, 2)).toBe(2295.2);
	});
});
