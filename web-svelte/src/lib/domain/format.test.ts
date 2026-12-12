import { describe, expect, it } from 'vitest';
import {
	amount,
	deduction,
	displayDate,
	displayTimestampIn,
	fileSize,
	money,
	parseDate,
	formatNumber,
	parseLocaleNumber,
	percent,
	rate
} from './format';

describe('format', () => {
	it('groups thousands in amounts', () => {
		expect(amount(0)).toBe('0,00');
		// A negative zero, or a negative amount that rounds to zero, has no sign.
		expect(amount(-0)).toBe('0,00');
		expect(amount(-0.001)).toBe('0,00');
		expect(amount(12.5)).toBe('12,50');
		expect(amount(1234.567)).toBe('1.234,57');
		expect(amount(1234567)).toBe('1.234.567,00');
		expect(amount(-1500)).toBe('-1.500,00');
	});

	it('spaces multi-character currency symbols', () => {
		expect(money(10, '$')).toBe('$10,00');
		expect(money(10, 'Bs')).toBe('Bs 10,00');
		expect(money(10, 'Bs ')).toBe('Bs 10,00');
	});

	it('parses and displays dates', () => {
		expect(displayDate('2026-11-19')).toBe('19/11/2026');
		expect(displayDate('bad')).toBe('bad');
		expect(parseDate('2026-02-30')).toBeNull();
	});

	it('trims decimals of percents and rates', () => {
		expect(percent(16)).toBe('16 %');
		expect(percent(1.5)).toBe('1,5 %');
		expect(percent(0)).toBe('0 %');
		expect(rate(36.5)).toBe('36,50');
		expect(rate(1234.5678)).toBe('1.234,5678');
		expect(rate(1)).toBe('1,00');
	});

	it('uses binary units and the locale decimal separator for file sizes', () => {
		expect(fileSize(0, 'es')).toBe('0 B');
		expect(fileSize(512, 'en')).toBe('512 B');
		expect(fileSize(1024, 'es')).toBe('1 KB');
		expect(fileSize(1536, 'es')).toBe('1,5 KB');
		expect(fileSize(1536, 'en')).toBe('1.5 KB');
		expect(fileSize(12_345_678, 'es')).toBe('11,8 MB');
		expect(fileSize(12_345_678, 'en')).toBe('11.8 MB');
		expect(fileSize(3 * 1024 ** 3, 'en')).toBe('3 GB');
		expect(fileSize(5 * 1024 ** 4, 'es')).toBe('5.120 GB');
		expect(fileSize(5 * 1024 ** 4, 'en')).toBe('5,120 GB');
		expect(fileSize(-3, 'es')).toBe('0 B');
	});

	it('shows timestamps in the given UTC offset', () => {
		const caracas = -4 * 60;
		expect(displayTimestampIn('2026-11-21T19:30:00Z', caracas)).toBe('21/11/2026 15:30');
		expect(displayTimestampIn('2026-11-22T02:05:09.123Z', caracas)).toBe('21/11/2026 22:05');
		expect(displayTimestampIn('2026-11-21T19:30:00Z', 0)).toBe('21/11/2026 19:30');
		expect(displayTimestampIn('bad', 0)).toBe('bad');
	});
});

describe('deduction', () => {
	const cash = (value: number) => money(value, '$');
	it('keeps the minus sign on a non-zero amount', () => {
		expect(deduction(5, cash)).toBe('-$5,00');
	});
	it('omits the sign when the amount is zero or rounds to zero', () => {
		expect(deduction(0, cash)).toBe('$0,00');
		expect(deduction(-0, cash)).toBe('$0,00');
		expect(deduction(0.004, cash)).toBe('$0,00');
	});
});

describe('locale numbers', () => {
	it('parses Spanish input with comma or dot decimals', () => {
		expect(parseLocaleNumber('1.077,75', 'es')).toBe(1077.75);
		expect(parseLocaleNumber('1077,75', 'es')).toBe(1077.75);
		expect(parseLocaleNumber('1077.75', 'es')).toBe(1077.75);
		expect(parseLocaleNumber('1.077.750', 'es')).toBe(1077750);
		expect(parseLocaleNumber('1 077,5', 'es')).toBe(1077.5);
		expect(parseLocaleNumber(' 40 ', 'es')).toBe(40);
	});

	it('parses English input', () => {
		expect(parseLocaleNumber('1,077.75', 'en')).toBe(1077.75);
		expect(parseLocaleNumber('1077.75', 'en')).toBe(1077.75);
		expect(parseLocaleNumber('1,077,750', 'en')).toBe(1077750);
	});

	it('returns null for empty or non numeric input', () => {
		expect(parseLocaleNumber('', 'es')).toBeNull();
		expect(parseLocaleNumber('  ', 'en')).toBeNull();
		expect(parseLocaleNumber('abc', 'es')).toBeNull();
		expect(parseLocaleNumber('1,2,3x', 'es')).toBeNull();
	});

	it('formats with the locale separators and trims trailing zeros', () => {
		expect(formatNumber(1077.75, 'es')).toBe('1.077,75');
		expect(formatNumber(1077.75, 'en')).toBe('1,077.75');
		expect(formatNumber(40, 'es')).toBe('40');
		expect(formatNumber(0.0001, 'es')).toBe('0,0001');
		expect(formatNumber(null, 'es')).toBe('');
	});
});
