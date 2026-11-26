import { describe, expect, it } from 'vitest';
import { isBillingEmailValid, newClient } from './client';

describe('client billing email', () => {
	it('starts empty', () => {
		expect(newClient().billingEmail).toBe('');
	});

	it('accepts an empty value and plausible addresses, trimmed', () => {
		expect(isBillingEmailValid('')).toBe(true);
		expect(isBillingEmailValid('   ')).toBe(true);
		expect(isBillingEmailValid(' cobros@acme.co ')).toBe(true);
	});

	it('rejects values the backend rejects', () => {
		for (const bad of ['nope', 'a@b', '@b.co', 'a@.b.co', 'a@b.co.', 'a b@c.co']) {
			expect(isBillingEmailValid(bad), bad).toBe(false);
		}
	});
});
