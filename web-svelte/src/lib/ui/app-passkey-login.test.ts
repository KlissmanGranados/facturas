import { beforeEach, describe, expect, it, vi } from 'vitest';
import { AppError } from '#lib/application/errors';
import type { PasskeyAuthenticator } from '#lib/application/ports';
import { defaultSettings, type User } from '#lib/domain';
import { AppStore } from './app.svelte';

const user: User = { id: 1, username: 'ana', displayName: 'Ana', role: 'user', adminGranted: false, canAdmin: false, disabled: false, mustChangePassword: false, createdAt: '', email: null, emailVerified: false, mfaEnabled: true, hasPasskeys: true };

function memoryStorage(initial: Record<string, string> = {}): Storage {
	const data = new Map(Object.entries(initial));
	return {
		getItem: (key: string) => data.get(key) ?? null,
		setItem: (key: string, value: string) => void data.set(key, value),
		removeItem: (key: string) => void data.delete(key),
		clear: () => data.clear(),
		key: () => null,
		length: 0
	} as Storage;
}

function setup(options: { finish?: () => Promise<unknown>; hint?: boolean; supported?: boolean } = {}) {
	vi.stubGlobal('localStorage', memoryStorage(options.hint ? { 'facturador.passkey_hint': JSON.stringify({ username: 'ana' }) } : {}));
	const signalUnknown = vi.fn(async () => {});
	const authenticator = {
		isSupported: () => options.supported ?? true,
		platformAvailable: async () => false,
		conditionalAvailable: async () => false,
		get: vi.fn(async () => {
			return { id: 'cred-1' };
		}),
		signalUnknown
	} as unknown as PasskeyAuthenticator;
	const api = {
		setToken: vi.fn(),
		setLocale: vi.fn(),
		passkeyLoginStart: async () => ({ challengeId: 'c1', options: { publicKey: {} } }),
		passkeyLoginFinish: options.finish ?? (async () => ({ token: 'tok', expiresAt: '2099-01-01T00:00:00Z', user })),
		accounts: async () => [],
		getSettings: async () => defaultSettings(),
		logout: async () => {},
		listClients: async () => [],
		listInvoices: async () => []
	};
	const store = new AppStore(api as never, undefined, authenticator);
	return { store, api, authenticator, signalUnknown };
}

describe('sign in with a passkey', () => {
	beforeEach(() => vi.unstubAllGlobals());

	it('opens on the passkey step only with a hint and WebAuthn', () => {
		expect(setup({ hint: true }).store.loginState).toEqual({ step: 'passkey', username: 'ana' });
		expect(setup({ hint: true, supported: false }).store.loginState.step).toBe('password');
		expect(setup().store.loginState.step).toBe('password');
	});

	it('installs the session without a second factor and remembers the account', async () => {
		const { store, api } = setup({ hint: true });
		expect(await store.signInWithPasskey()).toBe(true);
		expect(store.user?.username).toBe('ana');
		expect(api.setToken).toHaveBeenLastCalledWith('tok');
		expect(store.passkeyHint.get()).toEqual({ username: 'ana' });
		expect(store.loginError).toBeNull();
	});

	it('stays on the passkey step without a message when the user cancels', async () => {
		const { store, authenticator } = setup({ hint: true });
		vi.spyOn(authenticator, 'get').mockRejectedValue(new AppError({ kind: 'cancelled' }));
		expect(await store.signInWithPasskey()).toBe(false);
		expect(store.loginState).toEqual({ step: 'passkey', username: 'ana' });
		expect(store.loginError).toBeNull();
		expect(store.user).toBeNull();
	});

	it('clears the hint, signals the credential and shows the password step on an unknown credential', async () => {
		const unknown = new AppError({ kind: 'unauthorized', message: 'Unknown credential', code: 'passkey.unknown_credential' });
		const { store, signalUnknown } = setup({ hint: true, finish: async () => Promise.reject(unknown) });
		expect(await store.signInWithPasskey()).toBe(false);
		expect(signalUnknown).toHaveBeenCalledWith('cred-1');
		expect(store.passkeyHint.get()).toBeNull();
		expect(store.loginState).toEqual({ step: 'password', expired: false, username: 'ana' });
		expect(store.loginError).toBe('Unknown credential');
		expect(store.user).toBeNull();
	});

	it('shows the password step with the message on any other failure and keeps the hint', async () => {
		const failed = new AppError({ kind: 'unauthorized', message: 'Authentication failed', code: 'passkey.authentication_failed' });
		const { store } = setup({ hint: true, finish: async () => Promise.reject(failed) });
		expect(await store.signInWithPasskey()).toBe(false);
		expect(store.passkeyHint.get()).toEqual({ username: 'ana' });
		expect(store.loginState.step).toBe('password');
		expect(store.loginError).toBe('Authentication failed');
	});
});
