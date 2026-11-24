export const LOCALES = ['es', 'en'] as const;
export type Locale = (typeof LOCALES)[number];
export const DEFAULT_LOCALE: Locale = 'es';

export function parseLocale(value: string): Locale | undefined {
	const code = value.trim().toLowerCase();
	return LOCALES.find((locale) => locale === code);
}

export function parseLocaleOrDefault(value: string): Locale {
	return parseLocale(value) ?? DEFAULT_LOCALE;
}
