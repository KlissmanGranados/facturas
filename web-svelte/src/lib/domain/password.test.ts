import { describe, expect, it } from 'vitest';
import { emptySetup, passwordChangeProblem, passwordProblem, setupProblem } from './password';

describe('passwordProblem', () => {
	it('requires 8 characters and a matching confirmation', () => {
		expect(passwordProblem('short', 'short')).toBe('too_short');
		expect(passwordProblem('long-enough', 'different')).toBe('mismatch');
		expect(passwordProblem('long-enough', 'long-enough')).toBeNull();
	});

	it('counts characters, not bytes', () => {
		expect(passwordProblem('ñññññññ', 'ñññññññ')).toBe('too_short');
		expect(passwordProblem('ññññññññ', 'ññññññññ')).toBeNull();
	});
});

describe('passwordChangeProblem', () => {
	it('asks for the current password first and refuses an unchanged one', () => {
		expect(passwordChangeProblem({ current: '', next: 'long-enough', confirm: 'long-enough' })).toBe('current_required');
		expect(passwordChangeProblem({ current: 'old', next: 'short', confirm: 'short' })).toBe('too_short');
		expect(passwordChangeProblem({ current: 'old', next: 'long-enough', confirm: 'nope' })).toBe('mismatch');
		expect(passwordChangeProblem({ current: 'long-enough', next: 'long-enough', confirm: 'long-enough' })).toBe('same');
		expect(passwordChangeProblem({ current: 'old', next: 'long-enough', confirm: 'long-enough' })).toBeNull();
	});
});

describe('setupProblem', () => {
	it('lists the blank required fields and the password problem', () => {
		expect(setupProblem(emptySetup()).blank).toEqual(['token', 'username', 'displayName']);
		const ok = { token: 'tk', username: 'root', displayName: 'Root', password: 'long-enough', confirm: 'long-enough' };
		expect(setupProblem(ok)).toEqual({ blank: [], password: null });
		expect(setupProblem({ ...ok, token: '  ', confirm: 'x' })).toEqual({ blank: ['token'], password: 'mismatch' });
	});
});
