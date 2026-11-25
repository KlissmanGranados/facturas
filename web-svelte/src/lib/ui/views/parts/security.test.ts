import { describe, expect, it } from 'vitest';
import { copyToClipboard, isCode, mfaPanel, normalizeCode, canDisableMfa, canEnableMfa } from './security';

const user = { email: null as string | null, emailVerified: false, mfaEnabled: false };

describe('security panel', () => {
	it('needs a verified email before enabling 2FA', () => {
		expect(mfaPanel(user)).toBe('needs_email');
		expect(mfaPanel({ ...user, email: 'a@b.co' })).toBe('needs_email');
	});
	it('offers the setup with a verified email', () => {
		expect(mfaPanel({ ...user, email: 'a@b.co', emailVerified: true })).toBe('can_enable');
	});
	it('offers disabling when enabled, whatever the email', () => {
		expect(mfaPanel({ ...user, mfaEnabled: true })).toBe('enabled');
	});
});

describe('codes', () => {
	it('keeps up to six digits', () => {
		expect(normalizeCode(' 12a34-5678 ')).toBe('123456');
		expect(isCode('123456')).toBe(true);
		expect(isCode('12345')).toBe(false);
	});
});

describe('copyToClipboard', () => {
	it('reports success', async () => {
		const written: string[] = [];
		expect(await copyToClipboard({ writeText: async (v) => void written.push(v) }, 'S')).toBe(true);
		expect(written).toEqual(['S']);
	});
	it('reports failure or a missing clipboard', async () => {
		expect(await copyToClipboard({ writeText: async () => Promise.reject(new Error('no')) }, 'S')).toBe(false);
		expect(await copyToClipboard(undefined, 'S')).toBe(false);
	});
});

describe('MFA forms', () => {
	it('enable needs a password and a full code', () => {
		expect(canEnableMfa('pw', '123456')).toBe(true);
		expect(canEnableMfa('', '123456')).toBe(false);
		expect(canEnableMfa('pw', '123')).toBe(false);
	});
	it('disable needs a password and a full email code', () => {
		expect(canDisableMfa('pw', '123456')).toBe(true);
		expect(canDisableMfa('', '123456')).toBe(false);
		expect(canDisableMfa('pw', '12345')).toBe(false);
	});
});
