import { describe, expect, it } from 'vitest';
import { AppError } from './errors';
import { deviceName, PasskeyService, shouldOfferPasskey } from './passkeys';
import type { PasskeyAuthenticator, PasskeyPort } from './ports';

describe('shouldOfferPasskey', () => {
	const base = { hasPasskeys: false, supported: true, platformAvailable: true, dismissed: false };

	it('offers when the device can use a passkey and nobody declined', () => {
		expect(shouldOfferPasskey(base)).toBe(true);
	});

	it.each([{ hasPasskeys: true }, { supported: false }, { platformAvailable: false }, { dismissed: true }])('does not offer when %o', (change) => {
		expect(shouldOfferPasskey({ ...base, ...change })).toBe(false);
	});
});

describe('deviceName', () => {
	it('names the browser and the system', () => {
		expect(deviceName('Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Chrome/126.0 Mobile Safari/537.36')).toBe('Chrome · Android');
		expect(deviceName('Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 Version/17.5 Mobile Safari/604.1')).toBe('Safari · iPhone');
		expect(deviceName('Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0')).toBe('Firefox · Linux');
		expect(deviceName('Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/126.0 Safari/537.36 Edg/126.0')).toBe('Edge · Windows');
	});

	it('falls back to a generic name', () => {
		expect(deviceName('')).toBe('Passkey');
	});
});

describe('PasskeyService', () => {
	function setup(options: { createFails?: boolean; finishError?: AppError } = {}) {
		const log: string[] = [];
		const api = {
			passkeyRegisterStart: async (password: string) => {
				log.push(`start:${password}`);
				return { challengeId: 'c1', options: { publicKey: { challenge: 'x' } } };
			},
			passkeyRegisterFinish: async (id: string, name: string, credential: unknown) => {
				log.push(`finish:${id}:${name}:${JSON.stringify(credential)}`);
				return { id: 'p1', name, createdAt: '', lastUsedAt: null };
			},
			passkeyLoginStart: async () => ({ challengeId: 'l1', options: { publicKey: {} } }),
			passkeyLoginFinish: async (id: string, credential: unknown) => {
				log.push(`login:${id}:${JSON.stringify(credential)}`);
				if (options.finishError) throw options.finishError;
				return { token: 't', expiresAt: '', user: {} as never };
			}
		} as unknown as PasskeyPort;
		const authenticator = {
			create: async () => {
				if (options.createFails) throw new AppError({ kind: 'cancelled' });
				log.push('create');
				return { id: 'cred' };
			},
			signalUnknown: async (id: string) => {
				log.push(`signal:${id}`);
			},
			get: async (_options: unknown, mediation?: string) => {
				log.push(`get:${mediation}`);
				return { id: 'asrt' };
			}
		} as unknown as PasskeyAuthenticator;
		return { log, service: new PasskeyService(api, authenticator) };
	}

	it('registers: start, browser prompt, finish with the trimmed name', async () => {
		const { log, service } = setup();
		const created = await service.register('pw', '  Mi tel  ');
		expect(created.name).toBe('Mi tel');
		expect(log).toEqual(['start:pw', 'create', 'finish:c1:Mi tel:{"id":"cred"}']);
	});

	it('does not finish when the user cancels the prompt', async () => {
		const { log, service } = setup({ createFails: true });
		await expect(service.register('pw', 'x')).rejects.toMatchObject({ detail: { kind: 'cancelled' } });
		expect(log).toEqual(['start:pw']);
	});

	it('signs in with the requested mediation', async () => {
		const { log, service } = setup();
		await service.signIn('conditional');
		expect(log).toEqual(['get:conditional', 'login:l1:{"id":"asrt"}']);
	});

	it('signals an unknown credential to the authenticator and rethrows', async () => {
		const error = new AppError({ kind: 'unauthorized', message: 'x', code: 'passkey.unknown_credential' });
		const { log, service } = setup({ finishError: error });
		await expect(service.signIn()).rejects.toBe(error);
		expect(log).toEqual(['get:undefined', 'login:l1:{"id":"asrt"}', 'signal:asrt']);
	});

	it('does not signal other failed finishes', async () => {
		const error = new AppError({ kind: 'unauthorized', message: 'x', code: 'passkey.authentication_failed' });
		const { log, service } = setup({ finishError: error });
		await expect(service.signIn()).rejects.toBe(error);
		expect(log).not.toContain('signal:asrt');
	});
});
