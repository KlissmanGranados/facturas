import { describe, expect, it, vi } from 'vitest';
import { AppError } from '#lib/application/errors';
import { newInvoice, withholdingsTotal, type Invoice, type InvoiceWithholding } from '#lib/domain';
import { applyTaxUnit, needsTaxUnit, TaxUnitResolver } from './tax-unit-preview';

const line = (overrides: Partial<InvoiceWithholding> = {}): InvoiceWithholding => ({
	id: null,
	withholdingId: 1,
	name: 'ISLR',
	rate: 3,
	base: 'subtotal',
	subtrahendKind: 'tax_unit_factor',
	subtrahendFactor: 83.3334,
	taxUnitValue: null,
	...overrides
});
const document = (withholdings: InvoiceWithholding[]): Invoice => ({
	...newInvoice(),
	currencyCode: 'VES',
	rateCurrencyCode: 'USD',
	items: [{ id: null, invoiceId: null, description: 'x', quantity: 1, unitPrice: 10000 }],
	taxes: [],
	withholdings
});
const unavailable = () => new AppError({ kind: 'server', status: 422, code: 'tax_unit.unavailable', message: 'x' });

describe('tax unit preview', () => {
	it('a draft uses the fetched U.T.: totals match the server (192,50 on 10.000 Bs)', () => {
		const next = applyTaxUnit([line()], 43, false);
		expect(next[0].taxUnitValue).toBe(43);
		expect(withholdingsTotal(document(next))).toBe(192.5);
	});

	it('a loaded document keeps its stored U.T. and subtrahend; only a line without one takes the fetched value', () => {
		const stored = line({ id: 7, taxUnitValue: 9 });
		const added = line({ id: null, withholdingId: 2 });
		const next = applyTaxUnit([stored, added], 43, true);
		expect(next[0].taxUnitValue).toBe(9);
		expect(next[1].taxUnitValue).toBe(43);
		expect(needsTaxUnit([stored], true)).toBe(false);
		expect(needsTaxUnit([stored, added], true)).toBe(true);
		expect(needsTaxUnit([stored], false)).toBe(true);
	});

	it('going back to the original date restores the stored U.T. of a saved line', () => {
		const changed = line({ id: 7, taxUnitValue: 43 });
		expect(applyTaxUnit([changed], 43, true, new Map([[7, 9]]))[0].taxUnitValue).toBe(9);
	});

	it('does not need a U.T. for fixed and none lines, and returns the same list when nothing changes', () => {
		const fixed = line({ subtrahendKind: 'fixed', subtrahend: 5, subtrahendCurrencyCode: 'VES' });
		expect(needsTaxUnit([fixed, line({ subtrahendKind: 'none' })], false)).toBe(false);
		const list = [fixed];
		expect(applyTaxUnit(list, 43, false)).toBe(list);
		const resolved = [line({ taxUnitValue: 43 })];
		expect(applyTaxUnit(resolved, 43, false)).toBe(resolved);
	});

	it('an unavailable U.T. clears the preview value of drafts', () => {
		expect(applyTaxUnit([line({ taxUnitValue: 43 })], null, false)[0].taxUnitValue).toBeNull();
	});
});

describe('TaxUnitResolver', () => {
	it('fetches once per date', async () => {
		const lookup = vi.fn().mockResolvedValue({ value: 43 });
		const resolver = new TaxUnitResolver(lookup);
		expect(await resolver.resolve('2026-01-01')).toEqual({ status: 'ok', value: 43 });
		await resolver.resolve('2026-01-01');
		await resolver.resolve('2026-02-01');
		expect(lookup).toHaveBeenCalledTimes(2);
	});

	it('reports the 422 tax_unit.unavailable as unavailable (the warning state)', async () => {
		const resolver = new TaxUnitResolver(vi.fn().mockRejectedValue(unavailable()));
		expect(await resolver.resolve('2000-01-01')).toEqual({ status: 'unavailable' });
	});

	it('does not cache other failures and reports them as failed', async () => {
		const lookup = vi.fn().mockRejectedValueOnce(new Error('network')).mockResolvedValue({ value: 43 });
		const resolver = new TaxUnitResolver(lookup);
		expect(await resolver.resolve('2026-01-01')).toEqual({ status: 'failed' });
		expect(await resolver.resolve('2026-01-01')).toEqual({ status: 'ok', value: 43 });
	});
});
