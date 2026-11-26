import { describe, expect, it } from 'vitest';
import {
	applySmtpPreset,
	detectSmtpProvider,
	emptySmtp,
	isSmtpValid,
	followUsername,
	sameSmtp,
	sendsPasswordUnencrypted,
	smtpTestBody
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

describe('followUsername', () => {
	it('copies an email username into an empty or untouched sender', () => {
		expect(followUsername('', '', 'ana@gmail.com')).toBe('ana@gmail.com');
		expect(followUsername('ana@gmail', 'ana@gmail', 'ana@gmail.com')).toBe('ana@gmail.com');
	});

	it('keeps a sender the user typed by hand', () => {
		expect(followUsername('facturas@empresa.com', 'ana@gmail.com', 'ana2@gmail.com')).toBe('facturas@empresa.com');
	});

	it('does not copy a username that is not an email, like an API key name', () => {
		expect(followUsername('', '', 'apikey')).toBe('');
		expect(followUsername('ana@gmail.com', 'ana@gmail.com', 'apikey')).toBe('ana@gmail.com');
	});
});

describe('smtpTestBody', () => {
	it('sends only the fields the user filled in, trimmed', () => {
		expect(smtpTestBody({})).toEqual({});
		expect(smtpTestBody({ to: '  ', subject: ' ', body: '  ' })).toEqual({});
		expect(smtpTestBody({ to: ' x@example.com ', subject: ' Asunto ', body: 'Hola,\nprueba' })).toEqual({
			to: 'x@example.com',
			subject: 'Asunto',
			body: 'Hola,\nprueba'
		});
	});
});
