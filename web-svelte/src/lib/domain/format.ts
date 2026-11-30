import type { Locale } from './locale';

const SIZE_UNITS = ['B', 'KB', 'MB', 'GB'] as const;
const SIZE_STEP = 1024;
const ISO_DATE = /^(\d{4})-(\d{2})-(\d{2})$/;

/** Half away from zero, like Rust's `f64::round`. */
function roundTo(value: number, decimals: number): number {
	const factor = 10 ** decimals;
	return (Math.sign(value) * Math.round(Math.abs(value) * factor)) / factor;
}

function groupThousands(digits: string, separator: string): string {
	return digits.replace(/\B(?=(\d{3})+(?!\d))/g, separator);
}

/** `1.234,57` — Spanish grouping with two decimals. */
export function amount(value: number): string {
	const rounded = roundTo(value, 2);
	const [intPart, decPart = '00'] = Math.abs(rounded).toFixed(2).split('.');
	return `${rounded < 0 ? '-' : ''}${groupThousands(intPart, '.')},${decPart}`;
}

export function money(value: number, symbol: string): string {
	const trimmed = symbol.trim();
	return [...trimmed].length > 1 ? `${trimmed} ${amount(value)}` : `${trimmed}${amount(value)}`;
}

/** A deducted amount as `-$5,00`; a zero (after rounding) has no sign. */
export function deduction(value: number, format: (value: number) => string): string {
	const magnitude = Math.abs(value);
	return roundTo(magnitude, 2) === 0 ? format(0) : `-${format(magnitude)}`;
}

export function percent(rate: number): string {
	const text = rate.toFixed(2).replace(/0+$/, '').replace(/\.$/, '');
	return `${text.replace('.', ',')} %`;
}

/** Exchange rate with 2 to 4 decimals: `36,50`, `1.234,5678`. */
export function rate(value: number): string {
	const [intPart, decPart = '0000'] = value.toFixed(4).split('.');
	let decimals = decPart.replace(/0+$/, '');
	while (decimals.length < 2) decimals += '0';
	const negative = intPart.startsWith('-');
	const digits = negative ? intPart.slice(1) : intPart;
	return `${negative ? '-' : ''}${groupThousands(digits, '.')},${decimals}`;
}

const NUMBER_SEPARATORS: Record<Locale, { decimal: string; thousands: string }> = {
	es: { decimal: ',', thousands: '.' },
	en: { decimal: '.', thousands: ',' }
};
const EDITABLE_DECIMALS = 4;

/**
 * A number typed in an amount field: the locale decimal separator, or the other one
 * when it appears once and not as a thousands group (`1077.75` in Spanish); groups of
 * thousands by the locale separator or spaces. Null when empty or not a number.
 */
export function parseLocaleNumber(text: string, locale: Locale): number | null {
	const { decimal, thousands } = NUMBER_SEPARATORS[locale];
	const compact = text.replace(/[\s\u00a0]/g, '');
	if (compact === '' || !/^-?[\d.,]+$/.test(compact)) return null;
	let normalized: string;
	if (compact.includes(decimal)) {
		if (compact.split(decimal).length > 2) return null;
		normalized = compact.split(thousands).join('').replace(decimal, '.');
	} else {
		const groups = compact.split(thousands);
		const asThousands = groups.length > 2 || (groups.length === 2 && /^-?\d{1,3}$/.test(groups[0]) && groups[1].length === 3);
		normalized = asThousands ? groups.join('') : compact.replace(thousands, '.');
	}
	if (!/^-?\d+(\.\d+)?$/.test(normalized) && !/^-?\.\d+$/.test(normalized)) return null;
	const value = Number(normalized);
	return Number.isFinite(value) ? value : null;
}

/** A number with the locale separators and up to four decimals (`1.077,75`); empty for null. */
export function formatNumber(value: number | null | undefined, locale: Locale): string {
	if (value === null || value === undefined || !Number.isFinite(value)) return '';
	const { decimal, thousands } = NUMBER_SEPARATORS[locale];
	const [intPart, decPart = ''] = roundTo(Math.abs(value), EDITABLE_DECIMALS).toFixed(EDITABLE_DECIMALS).split('.');
	const decimals = decPart.replace(/0+$/, '');
	const grouped = groupThousands(intPart, thousands);
	return `${value < 0 ? '-' : ''}${grouped}${decimals ? decimal + decimals : ''}`;
}

export interface CalendarDate {
	year: number;
	month: number;
	day: number;
}

export function parseDate(value: string): CalendarDate | null {
	const match = ISO_DATE.exec(value.trim());
	if (!match) return null;
	const [year, month, day] = match.slice(1).map(Number);
	const date = new Date(Date.UTC(year, month - 1, day));
	const valid =
		date.getUTCFullYear() === year && date.getUTCMonth() === month - 1 && date.getUTCDate() === day;
	return valid ? { year, month, day } : null;
}

const pad = (value: number) => String(value).padStart(2, '0');

export function isoDate(date: Date): string {
	return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

/** `YYYY-MM-DDTHH:MM:SS` local wall clock. */
export function localTimestamp(date: Date): string {
	return `${isoDate(date)}T${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

/** `2026-11-19` → `19/11/2026`; unparseable values are shown as they came. */
export function displayDate(value: string): string {
	const date = parseDate(value);
	return date ? `${pad(date.day)}/${pad(date.month)}/${date.year}` : value;
}

/** Human readable size with one decimal: `1,5 MB` (es) / `1.5 MB` (en). */
export function fileSize(bytes: number, locale: Locale): string {
	let value = Math.max(bytes, 0);
	let unit = 0;
	while (value >= SIZE_STEP && unit + 1 < SIZE_UNITS.length) {
		value /= SIZE_STEP;
		unit += 1;
	}
	const [intPart, decimal] = roundTo(value, 1).toFixed(1).split('.');
	const [thousands, separator] = locale === 'es' ? ['.', ','] : [',', '.'];
	const grouped = groupThousands(intPart, thousands);
	const number = unit === 0 || decimal === '0' ? grouped : `${grouped}${separator}${decimal}`;
	return `${number} ${SIZE_UNITS[unit]}`;
}

/**
 * An RFC 3339 server timestamp as `dd/mm/yyyy HH:MM` at the given UTC
 * offset (minutes east of UTC); unparseable values are shown as they came.
 */
export function displayTimestampIn(value: string, offsetMinutes: number): string {
	const millis = Date.parse(value.trim());
	if (Number.isNaN(millis) || !/^\d{4}-\d{2}-\d{2}T/.test(value.trim())) return value;
	const at = new Date(millis + offsetMinutes * 60_000);
	return `${pad(at.getUTCDate())}/${pad(at.getUTCMonth() + 1)}/${at.getUTCFullYear()} ${pad(at.getUTCHours())}:${pad(at.getUTCMinutes())}`;
}

/** {@link displayTimestampIn} in the browser's local time zone. */
export function displayLocalTimestamp(value: string): string {
	const millis = Date.parse(value.trim());
	if (Number.isNaN(millis)) return value;
	return displayTimestampIn(value, -new Date(millis).getTimezoneOffset());
}
