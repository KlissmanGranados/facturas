import { describe, expect, it } from 'vitest';
import { roundV1 as roundMoney } from './money';
// `roundMoney` is what the web rounding was called before versions: it is version 1 now, and these assertions are unchanged.
import { num, readVectors, roundInput } from './rounding-vectors.support';

/**
 * Pins what the web rounding gave before versions existed, against the backend's version 1 (`f64::round` of
 * `value * 100`, over 100), on the vectors of the positive inputs. Green on the code as it was.
 */
describe('characterization: roundMoney equals the backend version 1 on the positive vectors', () => {
	const positive = readVectors().round.filter((entry) => roundInput(entry).value > 0);

	it('has positive vectors to compare', () => {
		expect(positive.length).toBeGreaterThan(1000);
	});

	it('gives bit for bit the backend v1 result', () => {
		const mismatches = positive.filter((entry) => !Object.is(roundMoney(roundInput(entry).value), num(entry.v1)));
		expect(mismatches).toEqual([]);
	});
});
