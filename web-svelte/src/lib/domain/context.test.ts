import { describe, expect, it } from 'vitest';
import type { User } from './account';
import { canEnterAdmin, hasBusinessAccounts, initialContext } from './context';

const base: User = { id: 1, username: 'a', displayName: 'A', role: 'user', adminGranted: false, canAdmin: false, disabled: false, mustChangePassword: false, createdAt: '', email: null, emailVerified: false, mfaEnabled: false, hasPasskeys: false };
const pure: User = { ...base, role: 'admin', canAdmin: true };
const granted: User = { ...base, adminGranted: true, canAdmin: true };

describe('initialContext', () => {
	it('keeps a pure administrator in Administration whatever was stored', () => {
		expect(initialContext(pure, null)).toBe('admin');
		expect(initialContext(pure, 'business')).toBe('admin');
	});

	it('resumes the stored choice of an admin-granted user, defaulting to their account', () => {
		expect(initialContext(granted, null)).toBe('business');
		expect(initialContext(granted, 'business')).toBe('business');
		expect(initialContext(granted, 'admin')).toBe('admin');
	});

	it('never opens Administration for a user without the right, even with a stored choice', () => {
		expect(initialContext(base, 'admin')).toBe('business');
	});
});

describe('capabilities', () => {
	it('lets pure and granted administrators enter Administration', () => {
		expect(canEnterAdmin(pure)).toBe(true);
		expect(canEnterAdmin(granted)).toBe(true);
		expect(canEnterAdmin(base)).toBe(false);
		expect(canEnterAdmin(null)).toBe(false);
	});

	it('gives business accounts to everyone but the pure administrator', () => {
		expect(hasBusinessAccounts(pure)).toBe(false);
		expect(hasBusinessAccounts(granted)).toBe(true);
		expect(hasBusinessAccounts(base)).toBe(true);
	});
});
