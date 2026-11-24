import { describe, expect, it } from 'vitest';
import { newInvoice, type Invoice } from '#lib/domain';
import { amountsCaptionKey, inMonth, lastMonths, monthKey, monthlyTotals, monthPrefix } from './dashboard';

const invoice = (date: string, price: number, fields: Partial<Invoice> = {}): Invoice => ({
	...newInvoice(),
	date,
	items: [{ id: null, invoiceId: null, description: 'x', quantity: 1, unitPrice: price }],
	...fields
});

describe('dashboard', () => {
	it('names the month of a date as YYYY-MM', () => {
		expect(monthPrefix(new Date(2026, 0, 31))).toBe('2026-01');
		expect(monthKey(3)).toBe('month.03');
	});

	it('lists the last six months oldest first, across years', () => {
		const months = lastMonths(new Date(2026, 2, 31), 6);
		expect(months.map((m) => m.prefix)).toEqual(['2025-10', '2025-11', '2025-12', '2026-01', '2026-02', '2026-03']);
		expect(months[0].month).toBe(10);
	});

	it('counts the invoices of a month by their date prefix', () => {
		const list = [invoice('2026-11-01', 1), invoice('2026-10-31', 1)];
		expect(inMonth(list, '2026-11').length).toBe(1);
	});

	it('sums each month in the currency, skipping what cannot be converted', () => {
		const list = [
			invoice('2026-11-02', 10.105),
			invoice('2026-11-20', 5),
			invoice('2026-10-05', 7),
			invoice('2026-11-03', 100, { currencyCode: 'EUR', currencySymbol: '€', rateCurrencyCode: 'EUR' })
		];
		const totals = monthlyTotals(list, lastMonths(new Date(2026, 10, 21), 6), 'USD');
		expect(totals).toEqual([0, 0, 0, 0, 7, 15.11]);
	});

	it('says whether every amount is in the currency', () => {
		expect(amountsCaptionKey([invoice('2026-11-02', 1)], 'USD')).toBe('dashboard.amounts_in');
		expect(
			amountsCaptionKey([invoice('2026-11-02', 1, { currencyCode: 'EUR', rateCurrencyCode: 'EUR' })], 'USD')
		).toBe('dashboard.amounts_partial');
	});
});
