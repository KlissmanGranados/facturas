import { describe, expect, it } from 'vitest';
import {
	applySmtpPreset,
	detectSmtpProvider,
	emptySmtp,
	isSmtpValid,
	sameSmtp,
	sendsPasswordUnencrypted
} from './smtp';

const valid = { ...emptySmtp(), host: 'smtp.example.com', fromEmail: 'ana@example.com' };

describe('smtp presets', () => {
	it('fills host, port and tls for Gmail and Outlook', () => {
		const gmail = applySmtpPreset(emptySmtp(), 'gmail');
		expect([gmail.host, gmail.port, gmail.tls]).toEqual(['smtp.gmail.com', 587, 'starttls']);
		const outlook = applySmtpPreset(emptySmtp(), 'outlook');
		expect([outlook.host, outlook.port, outlook.tls]).toEqual(['smtp.office365.com', 587, 'starttls']);
	});

	it('keeps the user values for a custom provider and the unrelated fields for presets', () => {
		const custom = { ...valid, port: 2525, tls: 'none' as const, username: 'u' };
		expect(applySmtpPreset(custom, 'custom')).toEqual(custom);
		expect(applySmtpPreset(custom, 'gmail').username).toBe('u');
	});

	it('detects the provider from the server, else custom', () => {
		expect(detectSmtpProvider(applySmtpPreset(emptySmtp(), 'gmail'))).toBe('gmail');
		expect(detectSmtpProvider(applySmtpPreset(emptySmtp(), 'outlook'))).toBe('outlook');
		expect(detectSmtpProvider({ host: 'smtp.gmail.com', port: 465, tls: 'tls' })).toBe('custom');
		expect(detectSmtpProvider(emptySmtp())).toBe('custom');
	});
});

describe('smtp validation', () => {
	it('requires a host, a port in 1..65535 and a plausible sender', () => {
		expect(isSmtpValid(valid)).toBe(true);
		expect(isSmtpValid({ ...valid, host: '  ' })).toBe(false);
		expect(isSmtpValid({ ...valid, port: 0 })).toBe(false);
		expect(isSmtpValid({ ...valid, port: 65536 })).toBe(false);
		expect(isSmtpValid({ ...valid, port: 25.5 })).toBe(false);
		expect(isSmtpValid({ ...valid, fromEmail: 'nope' })).toBe(false);
	});

	it('compares settings ignoring password_set', () => {
		expect(sameSmtp(valid, { ...valid, passwordSet: true })).toBe(true);
		expect(sameSmtp(valid, { ...valid, enabled: true })).toBe(false);
	});
});

describe('unencrypted passwords', () => {
	it('warns only when the encryption mode is none', () => {
		expect(sendsPasswordUnencrypted({ ...valid, tls: 'none' })).toBe(true);
		expect(sendsPasswordUnencrypted({ ...valid, tls: 'starttls' })).toBe(false);
		expect(sendsPasswordUnencrypted({ ...valid, tls: 'tls' })).toBe(false);
	});
});
