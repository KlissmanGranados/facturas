export const PRESET_CURRENCIES: ReadonlyArray<readonly [code: string, symbol: string]> = [
	['USD', '$'],
	['VES', 'Bs'],
	['EUR', '€'],
	['COP', '$'],
	['ARS', '$'],
	['GBP', '£'],
	['USDT', 'USDT']
];
export const DEFAULT_CURRENCY_CODE = 'USD';
export const DEFAULT_CURRENCY_SYMBOL = '$';

/** Currency codes are 3 to 4 letters (USD, USDT). */
export const CURRENCY_CODE_PATTERN = /^[A-Za-z]{3,4}$/;
export const CURRENCY_CODE_MAX_LENGTH = 4;

export function isValidCurrencyCode(code: string): boolean {
	return CURRENCY_CODE_PATTERN.test(code.trim());
}

/** The api code of a rate source (`exchange_rate_source`). */
export type ExchangeRateSource = 'bcv' | 'frankfurter' | 'binance_p2p';

/** Maps a suggestion's display source (`BCV`, `Frankfurter (ECB)`, `Binance P2P`) to its api code. */
export function rateSourceFromDisplay(display: string): ExchangeRateSource | null {
	const name = display.trim().toLowerCase();
	if (name === 'bcv') return 'bcv';
	if (name.startsWith('frankfurter')) return 'frankfurter';
	if (name === 'binance p2p') return 'binance_p2p';
	return null;
}

/** An api rate source code, or null for a missing or unknown one. */
export function parseRateSource(value: string | null | undefined): ExchangeRateSource | null {
	return value === 'bcv' || value === 'frankfurter' || value === 'binance_p2p' ? value : null;
}

/** Select label of a currency; the symbol is dropped when it equals the code (`USDT — Tether (USDT)`). */
export function currencyOptionLabel(symbol: string, code: string, name: string): string {
	return symbol === code ? `${code} — ${name}` : `${symbol} ${code} — ${name}`;
}
