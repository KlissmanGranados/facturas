import { DEFAULT_CURRENCY_CODE, DEFAULT_CURRENCY_SYMBOL } from './currency';
import { DEFAULT_LOCALE, type Locale } from './locale';

export type ThemeMode = 'dark' | 'light';

export function parseTheme(value: string): ThemeMode {
	return value === 'light' ? 'light' : 'dark';
}

export interface AppSettings {
	currencyCode: string;
	currencySymbol: string;
	theme: ThemeMode;
	locale: Locale;
	issuerName: string;
	issuerDocument: string;
	issuerAddress: string;
	issuerPhone: string;
	issuerEmail: string;
}

export function defaultSettings(locale: Locale = DEFAULT_LOCALE): AppSettings {
	return {
		currencyCode: DEFAULT_CURRENCY_CODE,
		currencySymbol: DEFAULT_CURRENCY_SYMBOL,
		theme: 'dark',
		locale,
		issuerName: '',
		issuerDocument: '',
		issuerAddress: '',
		issuerPhone: '',
		issuerEmail: ''
	};
}
