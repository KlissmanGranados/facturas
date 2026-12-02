import { describe, expect, it } from 'vitest';
import { canManageTaxUnits, currentTaxUnit, MAX_GAZETTE_LENGTH, validateTaxUnit, type TaxUnit } from './tax-unit';

const unit = (id: number, validFrom: string, value: number): TaxUnit => ({ id, validFrom, value, gazetteRef: null, source: 'manual', createdAt: '2026-01-01T00:00:00Z' });

describe('tax unit rules', () => {
	it('lets only administrators manage the registry', () => {
		expect(canManageTaxUnits('admin')).toBe(true);
		expect(canManageTaxUnits('business')).toBe(false);
		expect(canManageTaxUnits(undefined)).toBe(false);
	});

	it('requires a date and a positive finite value', () => {
		expect(validateTaxUnit({ validFrom: '', value: 60, gazetteRef: '' })).toBe('tax_units.err_date');
		expect(validateTaxUnit({ validFrom: '2026-03-01', value: null, gazetteRef: '' })).toBe('tax_units.err_value');
		expect(validateTaxUnit({ validFrom: '2026-03-01', value: 0, gazetteRef: '' })).toBe('tax_units.err_value');
		expect(validateTaxUnit({ validFrom: '2026-03-01', value: -1, gazetteRef: '' })).toBe('tax_units.err_value');
		expect(validateTaxUnit({ validFrom: '2026-03-01', value: Number.NaN, gazetteRef: '' })).toBe('tax_units.err_value');
		expect(validateTaxUnit({ validFrom: '2026-03-01', value: 60, gazetteRef: 'x'.repeat(MAX_GAZETTE_LENGTH + 1) })).toBe('tax_units.err_gazette');
		expect(validateTaxUnit({ validFrom: '2026-03-01', value: 60, gazetteRef: 'x'.repeat(MAX_GAZETTE_LENGTH) })).toBeNull();
	});

	it('picks the entry in force on a date, never one that starts later', () => {
		const list = [unit(3, '2026-03-01', 60), unit(2, '2025-06-02', 43), unit(1, '2023-01-01', 9)];
		expect(currentTaxUnit(list, '2026-03-01')?.value).toBe(60);
		expect(currentTaxUnit(list, '2026-02-28')?.value).toBe(43);
		expect(currentTaxUnit(list, '2022-12-31')).toBeNull();
		expect(currentTaxUnit([], '2026-01-01')).toBeNull();
	});
});
