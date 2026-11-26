import { describe, expect, it } from 'vitest';
import { nextFocusIndex } from './focus';

describe('nextFocusIndex', () => {
	it('moves forward and wraps to the first element', () => {
		expect(nextFocusIndex(3, 0, false)).toBe(1);
		expect(nextFocusIndex(3, 2, false)).toBe(0);
	});

	it('moves backwards and wraps to the last element', () => {
		expect(nextFocusIndex(3, 1, true)).toBe(0);
		expect(nextFocusIndex(3, 0, true)).toBe(2);
	});

	it('enters the list from outside', () => {
		expect(nextFocusIndex(3, -1, false)).toBe(0);
		expect(nextFocusIndex(3, -1, true)).toBe(2);
	});

	it('returns -1 when nothing is focusable', () => {
		expect(nextFocusIndex(0, -1, false)).toBe(-1);
	});
});
