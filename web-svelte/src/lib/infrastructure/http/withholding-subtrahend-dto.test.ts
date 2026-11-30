import { describe, expect, it } from 'vitest';
import { fromInvoiceWithholdings, fromWithholding, toInvoiceWithholdings, toWithholding } from './dto';

describe('subtrahend kind in the DTOs', () => {
	it('round trips a catalog withholding from the U.T.', () => {
		const withholding = toWithholding({ id: 1, name: 'ISLR', rate: 3, subtrahend_kind: 'tax_unit_factor', subtrahend_factor: 83.3334, active: true });
		expect(withholding.subtrahendKind).toBe('tax_unit_factor');
		expect(withholding.subtrahendFactor).toBe(83.3334);
		const body = fromWithholding(withholding);
		expect(body).toMatchObject({ subtrahend_kind: 'tax_unit_factor', subtrahend_factor: 83.3334, subtrahend: null, subtrahend_currency_code: null, subtrahend_currency_symbol: null });
	});

	it('reads a legacy catalog response: an amount is fixed, otherwise none', () => {
		expect(toWithholding({ id: 1, name: 'A', rate: 3, subtrahend: 10, subtrahend_currency_code: 'VES' }).subtrahendKind).toBe('fixed');
		const none = toWithholding({ id: 2, name: 'B', rate: 3 });
		expect(none.subtrahendKind).toBe('none');
		expect(none.subtrahendFactor).toBeNull();
		expect(fromWithholding(none)).toMatchObject({ subtrahend_kind: 'none', subtrahend_factor: null });
	});

	it('round trips an invoice line with the U.T. snapshot; the request carries the kind and the factor', () => {
		const [line] = toInvoiceWithholdings([
			{ name: 'ISLR', rate: 3, subtrahend: 107.5, subtrahend_currency_code: 'VES', subtrahend_currency_symbol: 'Bs', subtrahend_kind: 'tax_unit_factor', subtrahend_factor: 83.3334, tax_unit_value: 43 }
		]);
		expect(line).toMatchObject({ subtrahendKind: 'tax_unit_factor', subtrahendFactor: 83.3334, taxUnitValue: 43, subtrahend: 107.5 });
		const [body] = fromInvoiceWithholdings([line]);
		expect(body).toMatchObject({ subtrahend_kind: 'tax_unit_factor', subtrahend_factor: 83.3334 });
		expect(body).not.toHaveProperty('tax_unit_value');
	});

	it('reads a legacy invoice line without the new fields', () => {
		const [fixed, none] = toInvoiceWithholdings([
			{ name: 'A', rate: 3, subtrahend: 5, subtrahend_currency_code: 'USD' },
			{ name: 'B', rate: 3 }
		]);
		expect(fixed).toMatchObject({ subtrahendKind: 'fixed', subtrahendFactor: null, taxUnitValue: null });
		expect(none).toMatchObject({ subtrahendKind: 'none', subtrahendFactor: null, taxUnitValue: null });
	});
});
