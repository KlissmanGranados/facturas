import { describe, expect, it } from 'vitest';
import { dashboardPeriod, msUntilNextDay, watchToday, barHeightCss, compactAmount, lastMonths, monthKey, monthPrefix } from './dashboard';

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
