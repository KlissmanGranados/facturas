import { amountDueIn, displayTotals, isoDate, roundMoney, type DisplayTotals, type Invoice } from '#lib/domain';

export interface ChartMonth {
	year: number;
	/** 1-based month. */
	month: number;
	/** `YYYY-MM`, the prefix of the invoice dates of that month. */
	prefix: string;
}

export function monthPrefix(date: Date): string {
	return isoDate(date).slice(0, 7);
}

/** i18n key of the month name (`month.01` … `month.12`). */
export function monthKey(month: number): string {
	return `month.${String(month).padStart(2, '0')}`;
}

/** The `count` months ending with the month of `today`, oldest first. */
export function lastMonths(today: Date, count: number): ChartMonth[] {
	const months: ChartMonth[] = [];
	for (let back = count - 1; back >= 0; back--) {
		const date = new Date(today.getFullYear(), today.getMonth() - back, 1);
		months.push({ year: date.getFullYear(), month: date.getMonth() + 1, prefix: monthPrefix(date) });
	}
	return months;
}

export function inMonth(invoices: Invoice[], prefix: string): Invoice[] {
	return invoices.filter((invoice) => invoice.date.startsWith(prefix));
}

/** What the dashboard still counts: a voided note is neither billed nor owed. */
const countsOnDashboard = (invoice: Invoice): boolean => invoice.status !== 'ANULADA';

/** Total billed per month in `code`; voided notes are left out and invoices that cannot be converted are skipped. */
export function monthlyTotals(invoices: Invoice[], months: ChartMonth[], code: string): number[] {
	return months.map((month) =>
		inMonth(invoices, month.prefix)
			.filter(countsOnDashboard)
			.reduce((acc, invoice) => {
				const value = amountDueIn(invoice, code);
				return value === null ? acc : roundMoney(acc + value);
			}, 0)
	);
}

/** Chart caption: every amount is in `code`, or only part of them. */
export function amountsCaptionKey(invoices: Invoice[], code: string): string {
	return invoices.filter(countsOnDashboard).every((invoice) => amountDueIn(invoice, code) !== null)
		? 'dashboard.amounts_in'
		: 'dashboard.amounts_partial';
}

export interface DirectionSummary {
	monthCount: number;
	month: DisplayTotals;
	total: DisplayTotals;
	/** What is still unpaid: invoices with status PENDIENTE. */
	pending: DisplayTotals;
}

/** Amounts of one direction (the list of its invoices) shown in `code`, like the single-list dashboard. */
export function summarizeDirection(invoices: Invoice[], monthPrefixOf: string, code: string): DirectionSummary {
	const counted = invoices.filter(countsOnDashboard);
	const month = inMonth(counted, monthPrefixOf);
	return {
		monthCount: month.length,
		month: displayTotals(month, code),
		total: displayTotals(counted, code),
		pending: displayTotals(
			counted.filter((invoice) => invoice.status === 'PENDIENTE'),
			code
		)
	};
}

/** Consolidated balance in the display currency: receivable minus payable. */
export function netBalance(receivable: DisplayTotals, payable: DisplayTotals): number {
	return roundMoney(receivable.converted - payable.converted);
}

/** Smallest visible height, in px, of a bar with a non-zero value. */
export const MIN_BAR_PX = 6;

/** CSS height of a bar: proportional to `max`, never below the minimum (a thin line when zero). */
export function barHeightCss(value: number, max: number): string {
	const ratio = max > 0 ? value / max : 0;
	const min = value > 0 ? MIN_BAR_PX : 2;
	return `max(${ratio * 100}%, ${min}px)`;
}

/** Short amount for a bar label (`1.2K`); the full amount stays in the tooltip. */
export function compactAmount(value: number, locale: string): string {
	return new Intl.NumberFormat(locale, { notation: 'compact', maximumFractionDigits: 1 }).format(value);
}

/** Which notes the dashboard's recent list shows. */
export type RecentFilter = 'all' | 'issued' | 'received';

/** The latest `count` notes, newest first (ties by id), optionally of one direction. */
export function recentNotes(issued: Invoice[], received: Invoice[], filter: RecentFilter, count: number): Invoice[] {
	const source = filter === 'issued' ? issued : filter === 'received' ? received : [...issued, ...received];
	return [...source].sort((a, b) => b.date.localeCompare(a.date) || (b.id ?? 0) - (a.id ?? 0)).slice(0, count);
}

/** What the dashboard shows for a given date: the month of its totals and the months of the chart. */
export function dashboardPeriod(today: Date, count: number): { today: Date; prefix: string; months: ChartMonth[] } {
	return { today, prefix: monthPrefix(today), months: lastMonths(today, count) };
}

/** Milliseconds from `now` to the next local midnight. */
export function msUntilNextDay(now: Date): number {
	return new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime() - now.getTime();
}

export interface DayClockEnv {
	now(): Date;
	setTimer(fn: () => void, ms: number): unknown;
	clearTimer(handle: unknown): void;
	/** Calls `fn` whenever the tab becomes visible again; returns the way to stop listening. */
	onVisible(fn: () => void): () => void;
}

/**
 * Calls `onChange` with the new date when the local day changes, noticed at midnight and when the tab becomes
 * visible again (a hidden tab's timers are throttled or suspended). Returns the way to stop watching.
 */
export function watchToday(env: DayClockEnv, onChange: (today: Date) => void): () => void {
	let day = isoDate(env.now());
	let timer: unknown;
	const check = () => {
		const now = env.now();
		const today = isoDate(now);
		if (today !== day) {
			day = today;
			onChange(now);
		}
	};
	const schedule = () => {
		env.clearTimer(timer);
		timer = env.setTimer(() => {
			check();
			schedule();
		}, msUntilNextDay(env.now()) + 1000);
	};
	const stopVisible = env.onVisible(check);
	schedule();
	return () => {
		env.clearTimer(timer);
		stopVisible();
	};
}
