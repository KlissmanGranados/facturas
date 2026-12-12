import { describe, expect, it } from 'vitest';
import { RefreshGate } from './banks-refresh';

describe('RefreshGate', () => {
	it('takes the first look at an account as the baseline: the views already searched for it', () => {
		const gate = new RefreshGate();
		expect(gate.changed('1', 'a')).toBe(false);
	});

	it('does not ask for a second search when the same inputs come again', () => {
		const gate = new RefreshGate();
		gate.changed('1', 'a');
		expect(gate.changed('1', 'a')).toBe(false);
		expect(gate.changed('1', 'a')).toBe(false);
	});

	it('asks for one search per real change of the inputs', () => {
		const gate = new RefreshGate();
		gate.changed('1', 'a');
		expect(gate.changed('1', 'b')).toBe(true);
		expect(gate.changed('1', 'b')).toBe(false);
		expect(gate.changed('1', 'a')).toBe(true);
	});

	it('starts again from a baseline when the account changes', () => {
		const gate = new RefreshGate();
		gate.changed('1', 'a');
		expect(gate.changed('2', 'b')).toBe(false);
		expect(gate.changed('2', 'b')).toBe(false);
		expect(gate.changed('2', 'c')).toBe(true);
	});
});
