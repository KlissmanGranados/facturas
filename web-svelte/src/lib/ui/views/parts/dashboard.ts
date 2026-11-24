import { isoDate, roundMoney, totalIn, type Invoice } from '#lib/domain';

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

/** Total billed per month in `code`; invoices that cannot be converted are skipped. */
export function monthlyTotals(invoices: Invoice[], months: ChartMonth[], code: string): number[] {
	return months.map((month) =>
		inMonth(invoices, month.prefix).reduce((acc, invoice) => {
			const value = totalIn(invoice, code);
			return value === null ? acc : roundMoney(acc + value);
		}, 0)
	);
}

/** Chart caption: every amount is in `code`, or only part of them. */
export function amountsCaptionKey(invoices: Invoice[], code: string): string {
	return invoices.every((invoice) => totalIn(invoice, code) !== null) ? 'dashboard.amounts_in' : 'dashboard.amounts_partial';
}
