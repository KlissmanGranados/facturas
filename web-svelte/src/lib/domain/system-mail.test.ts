import { describe, expect, it } from 'vitest';
import { isSystemMailValid, sameSystemMail, systemMailBody, type SystemMailDraft } from './system-mail';

const draft: SystemMailDraft = { host: ' smtp.x.com ', port: 587, tls: 'starttls', username: ' u ', fromEmail: ' a@x.com ', fromName: ' Sys ', enabled: true };

describe('system mail', () => {
	it('validates host, port and sender', () => {
		expect(isSystemMailValid(draft)).toBe(true);
		expect(isSystemMailValid({ ...draft, host: ' ' })).toBe(false);
		expect(isSystemMailValid({ ...draft, port: 0 })).toBe(false);
		expect(isSystemMailValid({ ...draft, port: 70000 })).toBe(false);
		expect(isSystemMailValid({ ...draft, fromEmail: 'nope' })).toBe(false);
	});

	it('keeps the stored password when none is typed', () => {
		const body = systemMailBody(draft, { password: '', clear: false });
		expect(body).toEqual({ host: 'smtp.x.com', port: 587, tls: 'starttls', username: 'u', clear_password: false, from_email: 'a@x.com', from_name: 'Sys', enabled: true });
		expect('password' in body).toBe(false);
	});

	it('sends a typed password, and clearing wins over it', () => {
		expect(systemMailBody(draft, { password: 'p', clear: false })).toMatchObject({ password: 'p', clear_password: false });
		const cleared = systemMailBody(draft, { password: 'p', clear: true });
		expect(cleared.clear_password).toBe(true);
		expect('password' in cleared).toBe(false);
	});

	it('compares the editable fields', () => {
		expect(sameSystemMail(draft, { ...draft })).toBe(true);
		expect(sameSystemMail(draft, { ...draft, enabled: false })).toBe(false);
	});
});
