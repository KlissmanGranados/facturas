import { describe, expect, it } from 'vitest';
import { newInvoice, type Invoice } from '#lib/domain';
import { dashboardPeriod, msUntilNextDay, watchToday, amountsCaptionKey, recentNotes, barHeightCss, compactAmount, inMonth, lastMonths, monthKey, monthlyTotals, monthPrefix, netBalance, summarizeDirection } from './dashboard';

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
		expect(
			amountsCaptionKey(
				[invoice('2026-11-02', 1), invoice('2026-11-03', 10, { currencyCode: 'EUR', rateCurrencyCode: 'EUR', status: 'ANULADA' })],
				'USD'
			)
		).toBe('dashboard.amounts_in');
	});
});

describe('dashboard per direction', () => {
	const issued = [
		invoice('2026-11-02', 100),
		invoice('2026-10-05', 50, { status: 'PAGADA' }),
		invoice('2026-11-03', 10, { currencyCode: 'EUR', currencySymbol: '€', rateCurrencyCode: 'EUR' })
	];
	const received = [invoice('2026-11-04', 30, { direction: 'received' }), invoice('2026-11-05', 20, { direction: 'received', status: 'PAGADA' })];

	it('summarizes the month, the total and what is still pending', () => {
		const summary = summarizeDirection(issued, '2026-11', 'USD');
		expect(summary.monthCount).toBe(2);
		expect(summary.month.converted).toBe(100);
		expect(summary.month.others).toEqual([{ code: 'EUR', symbol: '€', amount: 10 }]);
		expect(summary.total.converted).toBe(150);
		expect(summary.pending.converted).toBe(100);
		expect(summary.pending.others).toEqual([{ code: 'EUR', symbol: '€', amount: 10 }]);
	});

	it('keeps the two directions independent and nets receivable minus payable', () => {
		const receivable = summarizeDirection(issued, '2026-11', 'USD');
		const payable = summarizeDirection(received, '2026-11', 'USD');
		expect(payable.month.converted).toBe(50);
		expect(payable.total.converted).toBe(50);
		expect(payable.pending.converted).toBe(30);
		expect(netBalance(receivable.total, payable.total)).toBe(100);
		expect(netBalance(payable.total, receivable.total)).toBe(-100);
	});

	it('leaves voided notes out of the billed month, the total and the net balance', () => {
		const receivable = summarizeDirection([...issued, invoice('2026-11-06', 999, { status: 'ANULADA' })], '2026-11', 'USD');
		const payable = summarizeDirection([...received, invoice('2026-11-07', 888, { direction: 'received', status: 'ANULADA' })], '2026-11', 'USD');
		expect(receivable.monthCount).toBe(2);
		expect(receivable.month.converted).toBe(100);
		expect(receivable.total.converted).toBe(150);
		expect(payable.total.converted).toBe(50);
		expect(netBalance(receivable.total, payable.total)).toBe(100);
	});

	it('charts both series over the same months', () => {
		const months = lastMonths(new Date(2026, 10, 21), 6);
		expect(monthlyTotals(issued, months, 'USD')).toEqual([0, 0, 0, 0, 50, 100]);
		expect(monthlyTotals(received, months, 'USD')).toEqual([0, 0, 0, 0, 0, 50]);
	});

	it('charts a voided note as nothing', () => {
		const months = lastMonths(new Date(2026, 10, 21), 1);
		expect(monthlyTotals([...issued, invoice('2026-11-06', 999, { status: 'ANULADA' })], months, 'USD')).toEqual([100]);
	});

	it('still counts an issued-only list as before', () => {
		expect(summarizeDirection([], '2026-11', 'USD')).toMatchObject({ monthCount: 0, month: { converted: 0 }, pending: { converted: 0 } });
	});
});

describe('dashboard with withholdings', () => {
	const withheld = (price: number) =>
		invoice('2026-11-02', price, { withholdings: [{ id: null, withholdingId: 1, name: 'ISLR', rate: 10, base: 'subtotal' }] });

	it('sums and charts the net due, not the total', () => {
		const summary = summarizeDirection([withheld(100)], '2026-11', 'USD');
		expect(summary.total.converted).toBe(90);
		expect(monthlyTotals([withheld(100)], lastMonths(new Date(2026, 10, 21), 1), 'USD')).toEqual([90]);
	});

	it('keeps a minimum visible height for non-zero bars and a thin line for zero', () => {
		expect(barHeightCss(0, 100)).toBe('max(0%, 2px)');
		expect(barHeightCss(1, 1000)).toBe('max(0.1%, 6px)');
		expect(barHeightCss(100, 100)).toBe('max(100%, 6px)');
		expect(barHeightCss(5, 0)).toBe('max(0%, 6px)');
	});

	it('shortens amounts for the bar labels', () => {
		expect(compactAmount(12, 'en')).toBe('12');
		expect(compactAmount(1234, 'en')).toBe('1.2K');
		expect(compactAmount(0, 'en')).toBe('0');
	});

	it('lists the latest notes newest first, optionally of one direction', () => {
		const issued = [invoice('2026-11-02', 1, { id: 1 }), invoice('2026-11-05', 1, { id: 2 })];
		const received = [invoice('2026-11-03', 1, { id: 3, direction: 'received' }), invoice('2026-11-05', 1, { id: 4, direction: 'received' })];
		expect(recentNotes(issued, received, 'all', 3).map((i) => i.id)).toEqual([4, 2, 3]);
		expect(recentNotes(issued, received, 'issued', 6).map((i) => i.id)).toEqual([2, 1]);
		expect(recentNotes(issued, received, 'received', 1).map((i) => i.id)).toEqual([4]);
	});
});

describe('dashboard clock', () => {
	it('derives today, the month prefix and the chart months from the given date', () => {
		const period = dashboardPeriod(new Date(2026, 11, 31, 23, 59), 6);
		expect(period.prefix).toBe('2026-12');
		expect(period.months.map((m) => m.prefix)).toEqual(['2026-07', '2026-08', '2026-09', '2026-10', '2026-11', '2026-12']);
		const next = dashboardPeriod(new Date(2027, 0, 1, 0, 1), 6);
		expect(next.prefix).toBe('2027-01');
		expect(next.months[5].prefix).toBe('2027-01');
	});

	it('counts the milliseconds to the next local midnight', () => {
		expect(msUntilNextDay(new Date(2026, 0, 31, 23, 59, 30))).toBe(30_000);
		expect(msUntilNextDay(new Date(2026, 0, 31, 0, 0, 0))).toBe(86_400_000);
	});

	function harness(start: Date) {
		let current = start;
		let timer: { fn: () => void; ms: number } | null = null;
		let visible: (() => void) | null = null;
		const seen: string[] = [];
		const stop = watchToday(
			{
				now: () => current,
				setTimer: (fn, ms) => ((timer = { fn, ms }), 1),
				clearTimer: () => (timer = null),
				onVisible: (fn) => ((visible = fn), () => (visible = null))
			},
			(today) => seen.push(monthPrefix(today))
		);
		return {
			seen,
			stop,
			timer: () => timer,
			setNow: (date: Date) => (current = date),
			becomeVisible: () => visible?.(),
			hasVisible: () => visible !== null
		};
	}

	it('reports a new day when the midnight timer fires', () => {
		const h = harness(new Date(2026, 0, 31, 23, 59, 30));
		expect(h.timer()?.ms).toBeGreaterThanOrEqual(30_000);
		h.setNow(new Date(2026, 1, 1, 0, 0, 1));
		h.timer()!.fn();
		expect(h.seen).toEqual(['2026-02']);
		expect(h.timer()).not.toBeNull();
	});

	it('reports a new day when the tab becomes visible again, and nothing when the day is the same', () => {
		const h = harness(new Date(2026, 0, 31, 12));
		h.becomeVisible();
		expect(h.seen).toEqual([]);
		h.setNow(new Date(2026, 1, 2, 9));
		h.becomeVisible();
		expect(h.seen).toEqual(['2026-02']);
	});

	it('stops listening and clears the timer', () => {
		const h = harness(new Date(2026, 0, 31, 12));
		h.stop();
		expect(h.timer()).toBeNull();
		expect(h.hasVisible()).toBe(false);
	});
});
