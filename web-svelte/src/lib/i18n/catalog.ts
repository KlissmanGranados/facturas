import type { Locale } from '#lib/domain/locale';
import en from './locales/en.json';
import es from './locales/es.json';

export type Catalog = Record<string, string>;
export type Params = Record<string, string | number>;

export const CATALOGS: Record<Locale, Catalog> = { es, en };

/** Replaces `{name}` placeholders with their values. */
export function fill(template: string, params: Params = {}): string {
	return Object.entries(params).reduce(
		(text, [name, value]) => text.replaceAll(`{${name}}`, String(value)),
		template
	);
}

/** The text of `key` in `locale`; a missing key shows the key itself. */
export function text(locale: Locale, key: string, params?: Params): string {
	return fill(CATALOGS[locale][key] ?? key, params);
}
