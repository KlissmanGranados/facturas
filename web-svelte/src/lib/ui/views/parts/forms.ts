import { tick } from 'svelte';
import { displayDate, type AppSettings } from '#lib/domain';
import type { Params } from '#lib/i18n/catalog';

const MAX_RATE = 100;
const DATE_PREFIX_LEN = 10;

/** A tax rate kept between 0 and 100 % with at most two decimals. */
export function clampRate(value: number): number {
	if (!Number.isFinite(value)) return 0;
	const clamped = Math.min(Math.max(value, 0), MAX_RATE);
	return Math.round(clamped * 100) / 100;
}

/** The delete confirmation; when invoices use the tax it says how many. */
export function deleteTaxMessage(name: string, usage: number, t: (key: string, params?: Params) => string): string {
	const message = t('confirm.delete_tax_message', { name });
	return usage > 0 ? `${message} ${t('confirm.delete_tax_used', { count: usage })}` : message;
}

/** The delete confirmation; when invoices use the withholding it says how many. */
export function deleteWithholdingMessage(name: string, usage: number, t: (key: string, params?: Params) => string): string {
	const message = t('confirm.delete_withholding_message', { name });
	return usage > 0 ? `${message} ${t('confirm.delete_withholding_used', { count: usage })}` : message;
}

const SETTINGS_FIELDS: (keyof AppSettings)[] = [
	'currencyCode',
	'currencySymbol',
	'theme',
	'locale',
	'issuerName',
	'issuerDocument',
	'issuerAddress',
	'issuerPhone',
	'issuerEmail'
];

export function sameSettings(a: AppSettings, b: AppSettings): boolean {
	return SETTINGS_FIELDS.every((field) => a[field] === b[field]);
}

/** The date part of a server timestamp as `dd/mm/yyyy`. */
export function shortDate(timestamp: string): string {
	return displayDate(timestamp.slice(0, DATE_PREFIX_LEN));
}

/** Validation messages by field name; empty when the form is valid. */
export type FieldErrors = Record<string, string>;

/** One `message` per field whose value is blank (whitespace only counts as blank). */
export function requiredErrors(fields: Record<string, string | null | undefined>, message: string): FieldErrors {
	return Object.fromEntries(Object.entries(fields).filter(([, value]) => (value ?? '').trim() === '').map(([name]) => [name, message]));
}

/** Moves focus to the first field marked `aria-invalid` once the messages are rendered. */
export async function focusFirstInvalid(root: ParentNode | null | undefined = document): Promise<void> {
	await tick();
	root?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
}
