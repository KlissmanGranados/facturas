import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AppError } from '#lib/application/errors';
import type { PasskeyAuthenticator } from '#lib/application/ports';
import { defaultSettings, type User } from '#lib/domain';
import { AppStore } from './app.svelte';
import { PasskeyLogin } from './passkey-login.svelte';

vi.mock('$app/navigation', () => ({ goto: vi.fn(async () => {}), beforeNavigate: vi.fn(), afterNavigate: vi.fn() }));

const user: User = { id: 1, username: 'ana', displayName: 'Ana', role: 'user', adminGranted: false, canAdmin: false, disabled: false, mustChangePassword: false, createdAt: '', email: null, emailVerified: false, mfaEnabled: true, hasPasskeys: true };
const HINT = 'facturador.passkey_hint';
const REFUSED = 'facturador.passkey_refused';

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

interface PendingGet {
	mediation?: string;
	signal?: AbortSignal;
	resolve: (credential: Record<string, unknown>) => void;
	reject: (error: unknown) => void;
}

/** A store wired to fakes: every `authenticator.get` stays pending until the test settles it (or its signal aborts). */
function setup(options: { hint?: boolean; refused?: boolean; conditional?: boolean; finish?: () => Promise<unknown>; local?: Storage; session?: Storage } = {}) {
	const local = options.local ?? memoryStorage(options.hint ? { [HINT]: JSON.stringify({ username: 'ana' }) } : {});
	const session = options.session ?? memoryStorage(options.refused ? { [REFUSED]: '1' } : {});
	vi.stubGlobal('localStorage', local);
	vi.stubGlobal('sessionStorage', session);
	const gets: PendingGet[] = [];
	const get = vi.fn(
		(_options: unknown, mediation?: string, signal?: AbortSignal) =>
			new Promise<Record<string, unknown>>((resolve, reject) => {
				gets.push({ mediation, signal, resolve, reject });
				signal?.addEventListener('abort', () => reject(new AppError({ kind: 'cancelled' })));
			})
	);
	const authenticator = {
		isSupported: () => true,
		platformAvailable: async () => false,
		conditionalAvailable: async () => options.conditional ?? true,
		get,
		signalUnknown: vi.fn(async () => {})
	} as unknown as PasskeyAuthenticator;
	let starts = 0;
	const start = vi.fn(async (): Promise<{ challengeId: string; options: { publicKey: Record<string, unknown> } }> => ({ challengeId: `c${++starts}`, options: { publicKey: { rpId: 'example.test' } } }));
	const api = {
		setToken: vi.fn(),
		setLocale: vi.fn(),
		passkeyLoginStart: start,
		passkeyLoginFinish: vi.fn(options.finish ?? (async () => ({ token: 'tok', expiresAt: '2099-01-01T00:00:00Z', user }))),
		accounts: async () => [],
		getSettings: async () => defaultSettings(),
		logout: async () => {},
		listClients: async () => [],
		listInvoices: async () => []
	};
	const store = new AppStore(api as never, undefined, authenticator);
	return { store, api, start, get, gets, local, session, login: store.passkeyLogin, authenticator };
}

const flush = async () => {
	for (let turn = 0; turn < 8; turn++) await Promise.resolve();
	await new Promise((resolve) => setTimeout(resolve, 0));
};

describe('passkey sign-in trigger policy', () => {
	beforeEach(() => vi.unstubAllGlobals());
	afterEach(() => vi.useRealTimers());

	describe('S1: no prompt without a tap', () => {
		it('entering the passkey step, again or after other steps, never calls the authenticator', async () => {
			const { login, get } = setup({ hint: true });
			login.enter('passkey');
			await flush();
			login.enter('code');
			login.enter('passkey');
			await flush();
			login.unmount();
			login.enter('passkey');
			await flush();
			expect(get).not.toHaveBeenCalled();
		});

		it('a tap opens exactly one modal prompt', async () => {
			const { login, get, gets } = setup({ hint: true });
			login.enter('passkey');
			await flush();
			login.tap();
			await flush();
			expect(get).toHaveBeenCalledTimes(1);
			expect(gets[0].mediation).toBeUndefined();
		});
	});

	describe('S2: the refusal is remembered for the tab', () => {
		it('«Use password» is stored in the tab storage and the next entry opens on the password step with the username', () => {
			const { store, local, session } = setup({ hint: true });
			store.usePassword();
			expect(session.getItem(REFUSED)).not.toBeNull();
			expect(local.getItem(REFUSED)).toBeNull();
			const reopened = setup({ local, session }).store;
			expect(reopened.loginState).toEqual({ step: 'password', expired: false, username: 'ana' });
		});

		it('an explicit sign-out opens on the password step with the hinted username', async () => {
			const { store } = setup({ hint: true });
			await store.signOut();
			expect(store.loginState).toEqual({ step: 'password', expired: false, username: 'ana' });
		});

		it('the tap on the passkey action clears the remembered refusal', async () => {
			const { login, session } = setup({ hint: true, refused: true });
			login.enter('password');
			login.tap();
			expect(session.getItem(REFUSED)).toBeNull();
		});

		it('offers the passkey action on the password step only with a hint and WebAuthn', () => {
			const withHint = setup({ hint: true, refused: true });
			withHint.login.enter('password');
			expect(withHint.login.offered).toBe(true);
			const without = setup({ conditional: false });
			without.login.enter('password');
			expect(without.login.offered).toBe(false);
		});
	});

	describe('S3: conditional mediation is armed once per mount', () => {
		it('arms on mount at the password step: one start and one conditional get', async () => {
			const { login, get, start, gets } = setup();
			login.enter('password');
			await flush();
			expect(start).toHaveBeenCalledTimes(1);
			expect(get).toHaveBeenCalledTimes(1);
			expect(gets[0].mediation).toBe('conditional');
		});

		it('never re-arms after another step, «Use password», an expired MFA token or an error', async () => {
			const { login, get, start, store } = setup();
			login.enter('password');
			await flush();
			login.enter('code');
			login.enter('password');
			login.enter('recovery');
			login.enter('password');
			await flush();
			store.loginState = { step: 'password', expired: true };
			login.enter('password');
			await flush();
			expect(get).toHaveBeenCalledTimes(1);
			expect(start).toHaveBeenCalledTimes(1);
		});

		it('does not arm when the user refused the passkey in this tab, nor on a mount at the passkey step', async () => {
			const refused = setup({ hint: true, refused: true });
			refused.login.enter('password');
			await flush();
			expect(refused.get).not.toHaveBeenCalled();
			const fromPasskey = setup({ hint: true });
			fromPasskey.login.enter('passkey');
			fromPasskey.login.enter('password');
			await flush();
			expect(fromPasskey.get).not.toHaveBeenCalled();
		});

		it('a failing background request writes no error and keeps the step', async () => {
			const { login, store, gets } = setup();
			login.enter('password');
			await flush();
			gets[0].reject(new AppError({ kind: 'passkey_failed', reason: 'boom' }));
			await flush();
			expect(store.loginError).toBeNull();
			expect(store.loginState).toEqual({ step: 'password', expired: false });
			expect(login.notice).toBeNull();
		});

		it('a mount after an unmount arms again', async () => {
			const { login, get } = setup();
			login.enter('password');
			await flush();
			login.unmount();
			login.enter('password');
			await flush();
			expect(get).toHaveBeenCalledTimes(2);
		});
	});

	describe('S4: one ceremony with a visible state', () => {
		it('the challenge is prefetched on entering the step and the tap asks the browser without another request first', async () => {
			const { login, get, start } = setup({ hint: true });
			login.enter('passkey');
			await flush();
			expect(start).toHaveBeenCalledTimes(1);
			login.tap();
			// Synchronous: the browser call happens inside the tap handler.
			expect(get).toHaveBeenCalledTimes(1);
			expect(start).toHaveBeenCalledTimes(1);
			expect(login.status).toBe('prompting');
		});

		it('further taps are ignored while a ceremony is in flight', async () => {
			const { login, get, start } = setup({ hint: true });
			login.enter('passkey');
			await flush();
			login.tap();
			login.tap();
			login.tap();
			await flush();
			expect(get).toHaveBeenCalledTimes(1);
			expect(start).toHaveBeenCalledTimes(1);
			expect(login.status).toBe('prompting');
		});

		it('is idle before and after the ceremony', async () => {
			const { login, gets } = setup({ hint: true });
			login.enter('passkey');
			await flush();
			expect(login.status).toBe('idle');
			login.tap();
			gets[0].reject(new AppError({ kind: 'cancelled' }));
			await flush();
			expect(login.status).toBe('idle');
		});

		it('a tap aborts a pending conditional request and nothing else', async () => {
			const { login, gets } = setup({ refused: false });
			login.enter('password');
			await flush();
			expect(gets[0].signal?.aborted).toBe(false);
			login.tap();
			await flush();
			expect(gets[0].signal?.aborted).toBe(true);
			expect(gets).toHaveLength(2);
			expect(gets[1].mediation).toBeUndefined();
			expect(gets[1].signal?.aborted).toBe(false);
		});

		it('a tap without a prefetched challenge fetches first, shows the starting state, then asks the browser', async () => {
			const { login, get, start } = setup({ hint: true, refused: true });
			login.enter('code');
			login.tap();
			expect(login.status).toBe('starting');
			expect(get).not.toHaveBeenCalled();
			await flush();
			expect(start).toHaveBeenCalledTimes(1);
			expect(get).toHaveBeenCalledTimes(1);
			expect(login.status).toBe('prompting');
		});

		it('replaces a prefetched challenge older than 4 minutes', async () => {
			vi.useFakeTimers({ toFake: ['Date'] });
			vi.setSystemTime(new Date('2026-01-01T00:00:00Z'));
			const { login, get, start } = setup({ hint: true });
			login.enter('passkey');
			await flush();
			vi.setSystemTime(new Date('2026-01-01T00:04:01Z'));
			login.tap();
			expect(get).not.toHaveBeenCalled();
			await flush();
			expect(start).toHaveBeenCalledTimes(2);
			expect(get).toHaveBeenCalledTimes(1);
		});

		it('never reuses a consumed challenge: after a dismissed prompt a new one is prefetched', async () => {
			const { login, start, gets, api } = setup({ hint: true });
			login.enter('passkey');
			await flush();
			login.tap();
			gets[0].reject(new AppError({ kind: 'cancelled' }));
			await flush();
			expect(start).toHaveBeenCalledTimes(2);
			login.tap();
			expect(start).toHaveBeenCalledTimes(2);
			expect(api.passkeyLoginFinish).not.toHaveBeenCalled();
		});

		it('a tap that signs in installs the session without a second factor and remembers the account', async () => {
			const { login, store, gets, api } = setup({ hint: true });
			login.enter('passkey');
			await flush();
			login.tap();
			gets[0].resolve({ id: 'cred-1' });
			await flush();
			expect(api.passkeyLoginFinish).toHaveBeenCalledWith('c1', { id: 'cred-1' });
			expect(store.user?.username).toBe('ana');
			expect(store.passkeyHint.get()).toEqual({ username: 'ana' });
			expect(login.status).toBe('idle');
		});
	});

	describe('S5: a dismissed prompt is not silent', () => {
		it('shows a neutral notice, not an error, and keeps the passkey step', async () => {
			const { login, store, gets } = setup({ hint: true });
			login.enter('passkey');
			await flush();
			login.tap();
			gets[0].reject(new AppError({ kind: 'cancelled' }));
			await flush();
			expect(login.notice).toBe('dismissed');
			expect(store.loginError).toBeNull();
			expect(store.loginState).toEqual({ step: 'passkey', username: 'ana' });
		});

		it('stays silent when the app aborted the prompt (the view unmounts)', async () => {
			const { login, gets } = setup({ hint: true });
			login.enter('passkey');
			await flush();
			login.tap();
			login.unmount();
			await flush();
			expect(gets[0].signal?.aborted).toBe(true);
			expect(login.notice).toBeNull();
		});

		it('stays silent for a conditional outcome', async () => {
			const { login, gets } = setup();
			login.enter('password');
			await flush();
			gets[0].reject(new AppError({ kind: 'cancelled' }));
			await flush();
			expect(login.notice).toBeNull();
		});

		it('clears on the next attempt and on a step change', async () => {
			const { login, gets } = setup({ hint: true });
			login.enter('passkey');
			await flush();
			login.tap();
			gets[0].reject(new AppError({ kind: 'cancelled' }));
			await flush();
			expect(login.notice).toBe('dismissed');
			login.tap();
			expect(login.notice).toBeNull();
			gets[1].reject(new AppError({ kind: 'cancelled' }));
			await flush();
			expect(login.notice).toBe('dismissed');
			login.enter('password');
			expect(login.notice).toBeNull();
		});
	});

	describe('existing behavior of a tapped attempt', () => {
		it('an unknown credential clears the hint, signals the credential and shows the password step', async () => {
			const unknown = new AppError({ kind: 'unauthorized', message: 'Unknown credential', code: 'passkey.unknown_credential' });
			const { login, store, gets, authenticator } = setup({ hint: true, finish: () => Promise.reject(unknown) });
			login.enter('passkey');
			await flush();
			login.tap();
			gets[0].resolve({ id: 'cred-1' });
			await flush();
			expect(authenticator.signalUnknown).toHaveBeenCalledWith('cred-1', 'example.test');
			expect(store.passkeyHint.get()).toBeNull();
			expect(store.loginState).toEqual({ step: 'password', expired: false, username: 'ana' });
			expect(store.loginError).toBe('Unknown credential');
			expect(login.notice).toBeNull();
		});

		it('any other failure shows the password step with the message and keeps the hint', async () => {
			const failed = new AppError({ kind: 'unauthorized', message: 'Authentication failed', code: 'passkey.authentication_failed' });
			const { login, store, gets } = setup({ hint: true, finish: () => Promise.reject(failed) });
			login.enter('passkey');
			await flush();
			login.tap();
			gets[0].resolve({ id: 'cred-1' });
			await flush();
			expect(store.passkeyHint.get()).toEqual({ username: 'ana' });
			expect(store.loginState.step).toBe('password');
			expect(store.loginError).toBe('Authentication failed');
		});

		it('a failed prefetch is silent; a failed challenge request on a tap shows the password step with the message', async () => {
			const refused = () => new AppError({ kind: 'unauthorized', message: 'Nope', code: 'x' });
			const { login, store, start, get } = setup({ hint: true });
			start.mockRejectedValueOnce(refused());
			login.enter('passkey');
			await flush();
			expect(store.loginError).toBeNull();
			start.mockRejectedValueOnce(refused());
			login.tap();
			await flush();
			expect(get).not.toHaveBeenCalled();
			expect(store.loginState.step).toBe('password');
			expect(store.loginError).toBe('Nope');
		});
	});

	describe('hardening', () => {
		it('status returns to idle when the attempt throws', async () => {
			for (const attempt of [() => Promise.reject(new Error('boom')), () => { throw new Error('sync'); }]) {
				const login = new PasskeyLogin({
					authenticator: { isSupported: () => true, conditionalAvailable: async () => false },
					hint: { get: () => ({ username: 'ana' }), refused: () => false, clearRefusal: () => {} },
					fetchChallenge: async () => ({ challengeId: 'c', options: { publicKey: {} } }),
					attempt,
					fail: () => {},
					hasSession: () => false
				});
				login.enter('passkey');
				await flush();
				login.tap();
				await flush();
				expect(login.status).toBe('idle');
				expect(login.notice).toBeNull();
			}
		});

		it('a second tap on the password step after a dismissed one calls the browser without fetching first', async () => {
			const { login, get, start, gets } = setup({ hint: true, refused: true });
			login.enter('password');
			await flush();
			login.tap();
			await flush();
			expect(get).toHaveBeenCalledTimes(1);
			gets[0].reject(new AppError({ kind: 'cancelled' }));
			await flush();
			const startsBefore = start.mock.calls.length;
			login.tap();
			expect(get).toHaveBeenCalledTimes(2);
			expect(start).toHaveBeenCalledTimes(startsBefore);
		});

		it('a prefetch left over from another step does not block the next one', async () => {
			const { login, start, get } = setup({ hint: true });
			let release: (() => void) | undefined;
			start.mockImplementationOnce(
				() => new Promise((resolve) => (release = () => resolve({ challengeId: 'stale', options: { publicKey: {} } })))
			);
			login.enter('passkey');
			login.enter('code');
			login.enter('passkey');
			await flush();
			expect(start).toHaveBeenCalledTimes(2);
			release?.();
			await flush();
			login.tap();
			// The stale answer is dropped: the tap uses the second challenge, synchronously.
			expect(get).toHaveBeenCalledTimes(1);
			expect(start).toHaveBeenCalledTimes(2);
			expect(login.status).toBe('prompting');
		});

		it('the offer disappears when the tapped credential is unknown', async () => {
			const unknown = new AppError({ kind: 'unauthorized', message: 'Unknown', code: 'passkey.unknown_credential' });
			const { login, store, gets } = setup({ hint: true, refused: true, finish: () => Promise.reject(unknown) });
			login.enter('password');
			await flush();
			expect(login.offered).toBe(true);
			login.tap();
			gets[0].resolve({ id: 'cred-1' });
			await flush();
			expect(store.passkeyHint.get()).toBeNull();
			expect(login.offered).toBe(false);
		});

		it('signalUnknown falls back to its default when the options carry no rpId', async () => {
			const unknown = new AppError({ kind: 'unauthorized', message: 'Unknown', code: 'passkey.unknown_credential' });
			const { login, start, gets, authenticator } = setup({ hint: true, finish: () => Promise.reject(unknown) });
			start.mockImplementation(async () => ({ challengeId: 'c', options: { publicKey: {} } }));
			login.enter('passkey');
			await flush();
			login.tap();
			gets[0].resolve({ id: 'cred-1' });
			await flush();
			expect(authenticator.signalUnknown).toHaveBeenCalledWith('cred-1');
		});
	});
});
