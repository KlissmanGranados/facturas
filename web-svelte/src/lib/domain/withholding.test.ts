import { describe, expect, it } from 'vitest';
import { newInvoice, newTax, nextTaxKey, subtotal, taxAmountsByKey, toInvoiceTax, withholdingsTotal, type Invoice, type InvoiceTax, type InvoiceWithholding } from '.';
import { baseTaxKeyFor, newWithholding, toInvoiceWithholding, withholdingAmount, withholdingApplicable } from './withholding';

const iva: InvoiceTax = { id: null, taxId: 1, key: 't1', name: 'IVA', rate: 16 };
const line = (overrides: Partial<InvoiceWithholding>): InvoiceWithholding => ({ id: null, withholdingId: 1, name: 'Ret. IVA', rate: 75, base: 'tax', baseTaxKey: 't1', ...overrides });
const ves = { amountsVersion: 1 as const, currencyCode: 'VES', rateCurrencyCode: 'USD', exchangeRate: 40 };
/** A context with no subtrahend to convert: these cases never had one. */
const plain = { ...ves, currencyCode: 'USD', rateCurrencyCode: 'USD', exchangeRate: 1 };
const document = (withholdings: InvoiceWithholding[]): Invoice => ({
	...newInvoice(),
	items: [{ id: null, invoiceId: null, description: 'x', quantity: 1, unitPrice: 1000 }],
	taxes: [iva],
	withholdings
});

describe('withholding on one specific tax', () => {
	const amounts = taxAmountsByKey([iva], 1000, 1);

	it('takes the rate of the tax line amount (IVA 16 % on 1000: 75 % gives 120, 100 % gives 160)', () => {
		expect(withholdingAmount(line({ rate: 75 }), 1000, 160, plain, amounts)).toBe(120);
		expect(withholdingAmount(line({ rate: 100 }), 1000, 160, plain, amounts)).toBe(160);
		expect(withholdingsTotal(document([line({ rate: 100 })]))).toBe(160);
	});

	it('rounds the tax line to cents before applying the rate', () => {
		expect(withholdingAmount(line({ rate: 50 }), 0, 0, plain, new Map([['t1', 10.005]]))).toBe(5.01);
	});

	it('clamps the amount to 0 when the subtrahend is larger', () => {
		const subtrahend = { subtrahend: 6000, subtrahendCurrencyCode: 'VES' };
		expect(withholdingAmount(line({ rate: 75, ...subtrahend }), 1000, 160, ves, amounts)).toBe(0);
		expect(withholdingAmount(line({ rate: 75, subtrahend: 20, subtrahendCurrencyCode: 'VES' }), 1000, 160, ves, amounts)).toBe(100);
	});

	it('counts as 0 when its tax line is not on the document', () => {
		expect(withholdingAmount(line({ baseTaxKey: 't9' }), 1000, 160, plain, amounts)).toBe(0);
		expect(withholdingAmount(line({ baseTaxKey: null }), 1000, 160, plain)).toBe(0);
	});

	it('follows the rate of the tax line the key points to, not the first line', () => {
		const other: InvoiceTax = { id: null, taxId: 2, key: 't2', name: 'IGTF', rate: 3 };
		const invoice = { ...document([line({ baseTaxKey: 't2', rate: 100 })]), taxes: [iva, other] };
		expect(withholdingsTotal(invoice)).toBe(30);
	});
});

describe('the other bases are unchanged', () => {
	it('subtotal and taxes ignore the tax key and the per-tax amounts', () => {
		const amounts = new Map([['t1', 999]]);
		expect(withholdingAmount(line({ base: 'subtotal', rate: 2, baseTaxKey: 't1' }), 1000, 160, plain, amounts)).toBe(20);
		expect(withholdingAmount(line({ base: 'taxes', rate: 75, baseTaxKey: null }), 1000, 160, plain, amounts)).toBe(120);
		expect(withholdingAmount(line({ base: 'taxes', rate: 75, subtrahend: 20, subtrahendCurrencyCode: 'VES' }), 1000, 160, ves)).toBe(100);
		const invoice = document([line({ base: 'taxes', baseTaxKey: null }), line({ base: 'subtotal', rate: 2, baseTaxKey: null })]);
		expect(subtotal(invoice)).toBe(1000);
		expect(withholdingsTotal(invoice)).toBe(140);
	});
});

describe('applying a catalog withholding on a tax', () => {
	const catalog = { ...newWithholding(), id: 7, name: 'Ret. IVA', rate: 100, base: 'tax' as const, baseTaxId: 5 };

	it('maps base_tax_id to the key of the document tax line with that tax_id', () => {
		const taxes: InvoiceTax[] = [{ ...iva, taxId: 9, key: 't1' }, { ...iva, taxId: 5, key: 't2' }];
		expect(baseTaxKeyFor(catalog, taxes)).toBe('t2');
		expect(toInvoiceWithholding(catalog, taxes)).toMatchObject({ base: 'tax', baseTaxKey: 't2', withholdingId: 7 });
	});

	it('cannot be applied without that tax, or when the catalog tax was deleted (null id)', () => {
		expect(withholdingApplicable(catalog, [{ ...iva, taxId: 9 }])).toBe(false);
		expect(withholdingApplicable(catalog, [])).toBe(false);
		expect(withholdingApplicable({ ...catalog, baseTaxId: null }, [{ ...iva, taxId: 5 }])).toBe(false);
		expect(withholdingApplicable(catalog, [{ ...iva, taxId: 5 }])).toBe(true);
		expect(withholdingApplicable({ ...catalog, base: 'taxes' }, [])).toBe(true);
	});
});

describe('tax line keys', () => {
	it('gives the first free t<n>', () => {
		expect(nextTaxKey([])).toBe('t1');
		expect(nextTaxKey([{ key: 't1' }, { key: 't2' }])).toBe('t3');
		expect(nextTaxKey([{ key: 't1' }, { key: 't3' }])).toBe('t2');
		expect(nextTaxKey([{ key: 'iva' }])).toBe('t1');
	});

	it('assigns unique keys as taxes are added to a document', () => {
		const first = toInvoiceTax({ ...newTax(), id: 1, name: 'IVA', rate: 16 });
		const second = toInvoiceTax({ ...newTax(), id: 2, name: 'IGTF', rate: 3 }, [first]);
		expect([first.key, second.key]).toEqual(['t1', 't2']);
		expect(toInvoiceTax({ ...newTax(), id: 3 }, [second]).key).toBe('t1');
	});
});
