import { displayDate, parseDate } from '#lib/domain/format';

export type DateFieldIssue = 'required' | 'invalid' | 'range' | null;

/** Keeps the digits (max 8) and inserts the slashes: `27112026` → `27/11/2026`. */
export function maskDateInput(raw: string): string {
	const digits = raw.replace(/\D/g, '').slice(0, 8);
	const parts = [digits.slice(0, 2), digits.slice(2, 4), digits.slice(4, 8)].filter(Boolean);
	return parts.join('/');
}

/** `27/11/2026` → `2026-11-27`; null when incomplete or not a real calendar date. */
export function parseDisplayDate(text: string): string | null {
	const match = /^(\d{2})\/(\d{2})\/(\d{4})$/.exec(text.trim());
	if (!match) return null;
	const iso = `${match[3]}-${match[2]}-${match[1]}`;
	return parseDate(iso) ? iso : null;
}

/** `2026-11-27` → `27/11/2026`; anything that is not an ISO date shows empty. */
export function formatIsoDate(iso: string): string {
	return parseDate(iso) ? displayDate(iso) : '';
}

export interface DateRules {
	required?: boolean;
	min?: string;
	max?: string;
}

/** Validates what the user typed; ISO strings compare lexicographically. */
export function dateIssue(text: string, rules: DateRules = {}): DateFieldIssue {
	if (text.trim() === '') return rules.required ? 'required' : null;
	const iso = parseDisplayDate(text);
	if (!iso) return 'invalid';
	if ((rules.min && iso < rules.min) || (rules.max && iso > rules.max)) return 'range';
	return null;
}
