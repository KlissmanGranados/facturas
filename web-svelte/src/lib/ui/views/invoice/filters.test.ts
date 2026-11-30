import { describe, expect, it } from 'vitest';
import { emptyFilter } from '#lib/domain';
import { activeChips, activeFilterCount, clearChip, periodOf, periodRange, quickFilter } from './filters';

describe('activeFilterCount', () => {
	it('is zero for an empty filter', () => {
		expect(activeFilterCount(emptyFilter())).toBe(0);
	});

	it('counts only fields with content, ignoring blanks', () => {
		const filter = { ...emptyFilter(), invoiceNumber: '000123', clientDocument: '   ', dateTo: '2026-01-31' };
		expect(activeFilterCount(filter)).toBe(2);
	});

	it('counts every field when all are set', () => {
		expect(activeFilterCount({ invoiceNumber: '1', clientDocument: 'J-1', dateFrom: '2026-01-01', dateTo: '2026-01-02' })).toBe(4);
	});
});

describe('periodRange', () => {
	const today = new Date(2026, 10, 30); // 30 Nov 2026

	it('this month goes from the first day to today', () => {
		expect(periodRange('this_month', today)).toEqual({ dateFrom: '2026-11-01', dateTo: '2026-11-30' });
	});

	it('last month covers the whole previous month', () => {
		expect(periodRange('last_month', today)).toEqual({ dateFrom: '2026-10-01', dateTo: '2026-10-31' });
		expect(periodRange('last_month', new Date(2026, 0, 15))).toEqual({ dateFrom: '2025-12-01', dateTo: '2025-12-31' });
	});

	it('last 3 months goes back three calendar months, clamping the day', () => {
		expect(periodRange('last_3_months', today)).toEqual({ dateFrom: '2026-08-30', dateTo: '2026-11-30' });
		expect(periodRange('last_3_months', new Date(2026, 4, 31))).toEqual({ dateFrom: '2026-02-28', dateTo: '2026-05-31' });
	});

	it('any and custom leave the dates alone', () => {
		expect(periodRange('any', today)).toBeNull();
		expect(periodRange('custom', today)).toBeNull();
	});
});

describe('periodOf', () => {
	const today = new Date(2026, 10, 30);

	it('is any without dates', () => {
		expect(periodOf(emptyFilter(), today)).toBe('any');
	});

	it('recognises a preset range', () => {
		expect(periodOf({ ...emptyFilter(), dateFrom: '2026-10-01', dateTo: '2026-10-31' }, today)).toBe('last_month');
	});

	it('is custom for any other range', () => {
		expect(periodOf({ ...emptyFilter(), dateFrom: '2026-10-02' }, today)).toBe('custom');
	});
});

describe('activeChips', () => {
	it('is empty for an empty filter', () => {
		expect(activeChips(emptyFilter())).toEqual([]);
	});

	it('lists number, document and one period chip, skipping blanks', () => {
		const filter = { invoiceNumber: ' 12 ', clientDocument: ' ', dateFrom: '2026-01-01', dateTo: '2026-01-31' };
		expect(activeChips(filter)).toEqual([
			{ key: 'invoiceNumber', value: '12' },
			{ key: 'period', value: '2026-01-01 – 2026-01-31' }
		]);
	});

	it('shows an open-ended period', () => {
		expect(activeChips({ ...emptyFilter(), dateTo: '2026-01-31' })).toEqual([{ key: 'period', value: '… – 2026-01-31' }]);
	});
});

describe('clearChip', () => {
	it('clears only the field behind the chip; the period clears both dates', () => {
		const filter = { invoiceNumber: '1', clientDocument: 'J-1', dateFrom: '2026-01-01', dateTo: '2026-01-31' };
		expect(clearChip(filter, 'invoiceNumber')).toEqual({ ...filter, invoiceNumber: '' });
		expect(clearChip(filter, 'period')).toEqual({ ...filter, dateFrom: '', dateTo: '' });
	});
});

describe('quickFilter', () => {
	it('puts a RIF-like query in the document field and anything else in the number', () => {
		expect(quickFilter(emptyFilter(), 'J-12345678-9')).toMatchObject({ invoiceNumber: '', clientDocument: 'J-12345678-9' });
		expect(quickFilter(emptyFilter(), 'v12345678')).toMatchObject({ invoiceNumber: '', clientDocument: 'v12345678' });
		expect(quickFilter(emptyFilter(), '000123')).toMatchObject({ invoiceNumber: '000123', clientDocument: '' });
	});

	it('trims, clears both fields when blank and keeps the dates', () => {
		const base = { invoiceNumber: '1', clientDocument: 'J-1', dateFrom: '2026-01-01', dateTo: '' };
		expect(quickFilter(base, '  ')).toEqual({ ...base, invoiceNumber: '', clientDocument: '' });
		expect(quickFilter(base, ' 55 ')).toEqual({ ...base, invoiceNumber: '55', clientDocument: '' });
	});
});
