import { describe, expect, it } from 'vitest';
import { pocketMoney, signedPocketMoney } from './money';

describe('pocket money', () => {
	it('uses the symbol of the currency, or its code when unknown', () => {
		expect(pocketMoney(123450, 'USD')).toBe('$1.234,50');
		expect(pocketMoney(1000, 'CLP')).toBe('CLP 10,00');
	});

	it('puts the sign before the symbol', () => {
		expect(signedPocketMoney(5000, 'USD')).toBe('+$50,00');
		expect(signedPocketMoney(-2000, 'USD')).toBe('-$20,00');
	});
});
