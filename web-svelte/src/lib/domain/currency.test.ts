import { describe, expect, it } from 'vitest';
import { PRESET_CURRENCIES, isValidCurrencyCode, rateSourceFromDisplay } from './currency';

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
