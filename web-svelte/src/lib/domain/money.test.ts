import { describe, expect, it } from 'vitest';
import { roundMoney, roundV1, roundV2 } from './money';
import { num, readVectors } from './rounding-vectors.support';

describe('rounding an amount that is already rounded', () => {
	// A withholding on one tax line rounds the tax amount, which is already rounded, before applying its rate.
	it('gives the same amount at each version, for every result in the vectors', () => {
		const { round } = readVectors();
		expect(round.filter((entry) => !Object.is(roundMoney(1, num(entry.v1)), num(entry.v1)))).toEqual([]);
		expect(round.filter((entry) => !Object.is(roundMoney(2, num(entry.v2)), num(entry.v2)))).toEqual([]);
	});
});

describe('the sign of a zero', () => {
	// The server keeps it (`f64::round` of -0.1 is -0.0), so the two implementations agree bit for bit.
	it('is kept when a negative amount rounds to zero', () => {
		expect(Object.is(roundV1(-0.001), -0)).toBe(true);
		expect(Object.is(roundV2(-0.001), -0)).toBe(true);
		expect(Object.is(roundV1(0.001), 0)).toBe(true);
		expect(Object.is(roundV2(0.001), 0)).toBe(true);
	});
});
