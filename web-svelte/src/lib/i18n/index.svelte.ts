import { DEFAULT_LOCALE, type Locale } from '#lib/domain/locale';
import { text, type Params } from './catalog';

const active = $state<{ locale: Locale }>({ locale: DEFAULT_LOCALE });

export function setLocale(locale: Locale): void {
	active.locale = locale;
	if (typeof document !== 'undefined') document.documentElement.lang = locale;
}

export function locale(): Locale {
	return active.locale;
}

/** Reactive translation: components re-render when the locale changes. */
export function t(key: string, params?: Params): string {
	return text(active.locale, key, params);
}
