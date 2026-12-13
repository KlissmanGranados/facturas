import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AppError } from '#lib/application/errors';
import { defaultSettings, type AccountAccess, type User } from '#lib/domain';
import { AppStore } from './app.svelte';
import { emptySummary, pageOf } from './invoice-page.support';

vi.mock('$app/navigation', () => ({ goto: vi.fn(async () => {}) }));

const base: User = { id: 1, username: 'ana', displayName: 'Ana', role: 'user', adminGranted: false, canAdmin: false, disabled: false, mustChangePassword: false, createdAt: '', email: null, emailVerified: false, mfaEnabled: false, hasPasskeys: false };
const pure: User = { ...base, id: 9, username: 'root', role: 'admin', canAdmin: true };
const granted: User = { ...base, adminGranted: true, canAdmin: true };
const owner: AccountAccess = { owner: { id: 1, username: 'ana', displayName: 'Ana' }, permission: 'owner' };
const shared = (permission: AccountAccess['permission']): AccountAccess => ({ owner: { id: 2, username: 'luis', displayName: 'Luis' }, permission });

function memoryStorage(initial: Record<string, string> = {}): Storage {
	const data = new Map(Object.entries(initial));
	return { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => void data.set(k, v), removeItem: (k: string) => void data.delete(k), clear: () => data.clear(), key: () => null, length: 0 } as Storage;
}

function setup(user: User, stored: Record<string, string> = {}) {
	vi.stubGlobal('localStorage', memoryStorage(stored));
	vi.stubGlobal('location', { pathname: '/' });
	const api = {
		setToken: vi.fn(),
		setLocale: vi.fn(),
		login: async () => ({ token: 'tok', expiresAt: '2099-01-01T00:00:00Z', user }),
		accounts: vi.fn(async () => [owner, shared('full')]),
		getSettings: vi.fn(async () => defaultSettings()),
		changePassword: vi.fn(async () => ({ ...user, mustChangePassword: false })),
		logout: async () => {},
		listClients: vi.fn(async () => []),
		listInvoices: async () => [],
		getInvoiceSummary: async () => emptySummary(),
		listInvoicePage: async () => pageOf([]),
		listTaxes: async () => [],
		listWithholdings: async () => [],
		nextInvoiceNumber: async () => ({ invoiceNumber: '1' }),
		setupNeeded: vi.fn(async () => true)
	};
	return { store: new AppStore(api as never), api };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe('contexts', () => {
	beforeEach(() => vi.unstubAllGlobals());
	afterEach(() => vi.unstubAllGlobals());

	it('puts a pure administrator in Administration without touching business endpoints', async () => {
		const { store, api } = setup(pure);
		expect(await store.signIn('root', 'pw')).toBe(true);
		await settle();
		expect(store.context).toBe('admin');
		expect(store.inAdmin).toBe(true);
		expect(store.isPureAdmin).toBe(true);
		expect(store.isAdmin).toBe(true);
		expect(store.accounts).toEqual([]);
		expect(store.canWrite).toBe(false);
		expect(api.accounts).not.toHaveBeenCalled();
		expect(api.listClients).not.toHaveBeenCalled();
		expect(store.takeLanding()).toBe('/users');
	});

	it('starts an admin-granted user in their account and switches to Administration and back, remembering the choice', async () => {
		const { store, api } = setup(granted);
		await store.signIn('ana', 'pw');
		await settle();
		expect(store.context).toBe('business');
		expect(store.canWrite).toBe(true);
		store.switchContext('admin');
		expect(store.context).toBe('admin');
		expect(store.canWrite).toBe(false);
		expect(localStorage.getItem('facturas.context')).toBe('admin');
		const before = api.listClients.mock.calls.length;
		store.switchContext(1);
		await settle();
		expect(store.context).toBe('business');
		expect(localStorage.getItem('facturas.context')).toBe('business');
		expect(store.canWrite).toBe(true);
		expect(api.listClients.mock.calls.length).toBeGreaterThan(before);
	});

	it('resumes Administration from the stored choice', async () => {
		const { store } = setup(granted, { 'facturas.context': 'admin' });
		await store.signIn('ana', 'pw');
		expect(store.context).toBe('admin');
	});

	it('never offers Administration to a normal user', async () => {
		const { store } = setup(base, { 'facturas.context': 'admin' });
		await store.signIn('ana', 'pw');
		expect(store.isAdmin).toBe(false);
		store.switchContext('admin');
		expect(store.context).toBe('business');
	});
});

describe('write permission by access level', () => {
	beforeEach(() => vi.unstubAllGlobals());

	it('lets owner and full write and keeps read read-only', async () => {
		const { store } = setup(base);
		await store.signIn('ana', 'pw');
		for (const [permission, writes] of [['owner', true], ['full', true], ['read', false]] as const) {
			store.account = permission === 'owner' ? owner : shared(permission);
			expect(store.canWrite).toBe(writes);
		}
	});

	it('manages the sharing of a shared account only with full access', async () => {
		const { store } = setup(base);
		await store.signIn('ana', 'pw');
		expect(store.sharingScope).toBeNull();
		store.account = shared('full');
		expect(store.sharingScope).toBe(2);
		store.account = shared('read');
		expect(store.sharingScope).toBeNull();
	});
});

describe('forced password change', () => {
	beforeEach(() => vi.unstubAllGlobals());

	it('blocks the session after login, loading nothing, until the password changes', async () => {
		const { store, api } = setup({ ...base, mustChangePassword: true });
		await store.signIn('ana', 'pw');
		await settle();
		expect(store.signedIn).toBe(true);
		expect(store.mustChangePassword).toBe(true);
		expect(api.accounts).not.toHaveBeenCalled();
		expect(api.listClients).not.toHaveBeenCalled();
		expect(await store.changePassword({ current: 'pw', next: 'new-password', confirm: 'new-password' })).toBeNull();
		await settle();
		expect(api.changePassword).toHaveBeenCalledWith('pw', 'new-password');
		expect(store.mustChangePassword).toBe(false);
		expect(api.accounts).toHaveBeenCalledOnce();
		expect(api.listClients).toHaveBeenCalled();
	});

	it('refuses an invalid change before calling the server', async () => {
		const { store, api } = setup({ ...base, mustChangePassword: true });
		await store.signIn('ana', 'pw');
		expect(await store.changePassword({ current: 'pw', next: 'short', confirm: 'short' })).toBeTruthy();
		expect(await store.changePassword({ current: 'pw', next: 'new-password', confirm: 'other' })).toBeTruthy();
		expect(api.changePassword).not.toHaveBeenCalled();
		expect(store.mustChangePassword).toBe(true);
	});

	it('routes to the blocking screen when any call answers password_change_required', async () => {
		const { store } = setup(base);
		await store.signIn('ana', 'pw');
		expect(store.mustChangePassword).toBe(false);
		const text = store.fail(new AppError({ kind: 'server', status: 403, code: 'auth.password_change_required', message: 'Cambia la contraseña' }));
		expect(text).toBeNull();
		expect(store.mustChangePassword).toBe(true);
	});

	it('shows the server message of a disabled account at login', async () => {
		const { store, api } = setup(base);
		api.login = async () => Promise.reject(new AppError({ kind: 'server', status: 403, code: 'auth.account_disabled', message: 'La cuenta está desactivada' }));
		expect(await store.signIn('ana', 'pw')).toBe(false);
		expect(store.loginError).toBe('La cuenta está desactivada');
	});
});

describe('first-run setup', () => {
	beforeEach(() => vi.unstubAllGlobals());

	it('asks the server on start when there is no session', async () => {
		const { store, api } = setup(base);
		await store.restore();
		expect(api.setupNeeded).toHaveBeenCalledOnce();
		expect(store.needsSetup).toBe(true);
	});

	it('creates the administrator and signs in with the same credentials', async () => {
		const { store, api } = setup(pure);
		Object.assign(api, { createFirstAdmin: vi.fn(async () => pure) });
		const error = await store.completeSetup({ token: 'tk', username: 'root', displayName: 'Root', password: 'long-enough', confirm: 'long-enough' });
		expect(error).toBeNull();
		expect(store.needsSetup).toBe(false);
		expect(store.user?.username).toBe('root');
		expect(store.context).toBe('admin');
	});

	it('returns the server message for a wrong token and stays in setup', async () => {
		const { store, api } = setup(pure);
		Object.assign(api, { createFirstAdmin: vi.fn(async () => Promise.reject(new AppError({ kind: 'server', status: 403, code: 'setup.token_invalid', message: 'Token inválido' }))) });
		const error = await store.completeSetup({ token: 'bad', username: 'root', displayName: 'Root', password: 'long-enough', confirm: 'long-enough' });
		expect(error).toBe('Token inválido');
		expect(store.needsSetup).toBeNull();
		expect(store.signedIn).toBe(false);
	});
});
