import { describe, expect, it } from 'vitest';
import { PRESET_CURRENCIES, currencyOptionLabel, isValidCurrencyCode, rateSourceFromDisplay } from './currency';

describe('isValidCurrencyCode', () => {
	it.each(['USD', 'USDT', 'ves', ' usdt '])('accepts %s', (code) => expect(isValidCurrencyCode(code)).toBe(true));
	it.each(['US', 'USDTT', '', 'US1', 'U$D'])('rejects %j', (code) => expect(isValidCurrencyCode(code)).toBe(false));
});

describe('presets', () => {
	it('offers USDT with its code as symbol', () => {
		expect(PRESET_CURRENCIES).toContainEqual(['USDT', 'USDT']);
		expect(PRESET_CURRENCIES).toContainEqual(['USD', '$']);
	});
});

describe('rateSourceFromDisplay', () => {
	it.each([
		['BCV', 'bcv'],
		['Frankfurter (ECB)', 'frankfurter'],
		['Frankfurter', 'frankfurter'],
		['Binance P2P', 'binance_p2p']
	])('maps %s', (display, code) => expect(rateSourceFromDisplay(display)).toBe(code));

	it('returns null for an unknown source', () => expect(rateSourceFromDisplay('Other')).toBeNull());
});

describe('currencyOptionLabel', () => {
	it('does not repeat a symbol that equals the code', () => {
		expect(currencyOptionLabel('USDT', 'USDT', 'Tether (USDT)')).toBe('USDT — Tether (USDT)');
	});

	it('keeps the symbol when it differs from the code', () => {
		expect(currencyOptionLabel('$', 'USD', 'Dólar')).toBe('$ USD — Dólar');
		expect(currencyOptionLabel('Bs', 'VES', 'Bolívar')).toBe('Bs VES — Bolívar');
	});
});
