import { describe, expect, it } from 'vitest';
import { emptyFilter } from '#lib/domain';
import { activeFilterCount } from './filters';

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
