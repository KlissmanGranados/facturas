import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { goto } from '$app/navigation';
import { AppError } from '#lib/application/errors';
import { defaultSettings, type AccountAccess, type AppSettings, type User } from '#lib/domain';
import { AppStore } from './app.svelte';
import { emptySummary, pageOf } from './invoice-page.support';

vi.mock('$app/navigation', () => ({ goto: vi.fn(async () => {}) }));

const FUTURE = '2099-01-01T00:00:00Z';
const LATER = '2099-06-01T00:00:00Z';
const TOKEN_KEY = 'facturador.token';
const EXPIRES_KEY = 'facturador.token_expires_at';

const base64url = (value: object) => btoa(JSON.stringify(value)).replace(/=+$/, '').replace(/\+/g, '-').replace(/\//g, '_');
/** A token shaped like the server's: `header.payload.signature`, the payload naming its owner in `sub`; `tag` tells two tokens of one user apart. */
const jwt = (sub: number | string, tag = '') => `${base64url({ alg: 'HS256', typ: 'JWT' })}.${base64url({ sub: String(sub), sid: 1, exp: 4_000_000_000, tag })}.signature`;

const ana: User = { id: 1, username: 'ana', displayName: 'Ana', role: 'user', adminGranted: false, canAdmin: false, disabled: false, mustChangePassword: false, createdAt: '', email: null, emailVerified: false, mfaEnabled: false, hasPasskeys: false };
const ownerAccount = (): AccountAccess => ({ owner: { id: 1, username: 'ana', displayName: 'Ana' }, permission: 'owner' });
const sharedAccount = (permission: AccountAccess['permission'] = 'full'): AccountAccess => ({ owner: { id: 2, username: 'luis', displayName: 'Luis' }, permission });

class FakeChannel {
	static all: FakeChannel[] = [];
	onmessage: ((event: { data: unknown }) => void) | null = null;
	posted: unknown[] = [];
	constructor(readonly name: string) {
		FakeChannel.all.push(this);
	}
	postMessage(data: unknown) {
		this.posted.push(data);
		for (const other of FakeChannel.all) if (other !== this && other.name === this.name) other.onmessage?.({ data });
	}
	close() {}
}

function memoryStorage(initial: Record<string, string> = {}): Storage {
	const data = new Map(Object.entries(initial));
	return { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => void data.set(k, v), removeItem: (k: string) => void data.delete(k), clear: () => data.clear(), key: () => null, length: 0 } as Storage;
}

function deferred<T = void>() {
	let resolve!: (value: T) => void;
	let reject!: (reason: unknown) => void;
	const promise = new Promise<T>((done, fail) => ((resolve = done), (reject = fail)));
	return { promise, resolve, reject };
}

const settle = () => new Promise((done) => setTimeout(done, 0));
const offline = () => new AppError({ kind: 'transport', detail: 'offline' });
const unauthorized = () => new AppError({ kind: 'unauthorized', message: 'no' });

function setup(stored: Record<string, string> = {}) {
	const local = memoryStorage(stored);
	vi.stubGlobal('localStorage', local);
	vi.stubGlobal('location', { pathname: '/' });
	FakeChannel.all = [];
	vi.stubGlobal('BroadcastChannel', FakeChannel);
	const api = {
		setToken: vi.fn(),
		setLocale: vi.fn(),
		login: vi.fn(async () => ({ token: jwt(1, 'login'), expiresAt: FUTURE, user: ana })),
		me: vi.fn(async () => ana),
		accounts: vi.fn(async () => [ownerAccount(), sharedAccount()]),
		getSettings: vi.fn(async (_id: number): Promise<AppSettings> => defaultSettings()),
		grants: vi.fn(async () => []),
		logout: vi.fn(async () => {}),
		refresh: vi.fn(async () => ({ token: jwt(1, 'renewed'), expiresAt: LATER })),
		setupNeeded: vi.fn(async () => false),
		listClients: vi.fn(async () => []),
		listInvoices: vi.fn(async () => []),
		getInvoiceSummary: vi.fn(async () => emptySummary()),
		listInvoicePage: vi.fn(async () => pageOf([])),
		listTaxes: vi.fn(async () => []),
		listWithholdings: vi.fn(async () => []),
		nextInvoiceNumber: vi.fn(async () => ({ invoiceNumber: '1' }))
	};
	const store = new AppStore(api as never);
	/** Another tab of the same browser, talking on the shared channel. */
	const peer = new FakeChannel('facturador.session');
	const sent = () => FakeChannel.all.filter((channel) => channel !== peer).flatMap((channel) => channel.posted);
	const tokenSet = () => (api.setToken.mock.calls as unknown[][]).map((call) => call[0]);
	return { store, api, local, peer, sent, tokenSet };
}

async function signedIn() {
	const tab = setup();
	expect(await tab.store.signIn('ana', 'pw')).toBe(true);
	await settle();
	tab.api.setToken.mockClear();
	return tab;
}

beforeEach(() => vi.mocked(goto).mockClear());
afterEach(() => vi.unstubAllGlobals());

describe('restoring a stored session', () => {
	const stored = { [TOKEN_KEY]: 'stored', [EXPIRES_KEY]: FUTURE };

	it('restores the session of a valid stored token and keeps it stored', async () => {
		const { store, local, api } = setup(stored);
		await store.restore();
		expect(store.signedIn).toBe(true);
		expect(store.restoreError).toBeNull();
		expect(api.setToken).toHaveBeenCalledWith('stored');
		expect(local.getItem(TOKEN_KEY)).toBe('stored');
	});

	it('forgets an expired stored token without a request', async () => {
		const { store, local, api } = setup({ [TOKEN_KEY]: 'old', [EXPIRES_KEY]: '2000-01-01T00:00:00Z' });
		await store.restore();
		expect(api.me).not.toHaveBeenCalled();
		expect(local.getItem(TOKEN_KEY)).toBeNull();
		expect(store.ready).toBe(true);
	});

	it.each([
		['a network failure', offline()],
		['a 5xx answer', new AppError({ kind: 'server', status: 503, code: 'x', message: 'down' })]
	])('keeps the token and offers a retry after %s', async (_name, failure) => {
		const { store, local, api } = setup(stored);
		api.me.mockRejectedValue(failure);
		await store.restore();
		expect(local.getItem(TOKEN_KEY)).toBe('stored');
		expect(local.getItem(EXPIRES_KEY)).toBe(FUTURE);
		expect(store.restoreError).not.toBeNull();
		expect(store.restoring).toBe(false);
		expect(store.ready).toBe(false);
		expect(store.signedIn).toBe(false);
		expect(goto).not.toHaveBeenCalled();
	});

	it('clears the token when the server refuses it (401)', async () => {
		const { store, local, api } = setup(stored);
		api.me.mockRejectedValue(unauthorized());
		await store.restore();
		expect(local.getItem(TOKEN_KEY)).toBeNull();
		expect(local.getItem(EXPIRES_KEY)).toBeNull();
		expect(store.restoreError).toBeNull();
		expect(store.ready).toBe(true);
		expect(store.signedIn).toBe(false);
	});

	it('a 401 does not wipe a token another tab stored while the request was in flight', async () => {
		const { store, local, api } = setup(stored);
		api.me.mockImplementation(async () => {
			local.setItem(TOKEN_KEY, jwt(2, 'other-tab'));
			local.setItem(EXPIRES_KEY, LATER);
			throw unauthorized();
		});
		await store.restore();
		expect(local.getItem(TOKEN_KEY)).toBe(jwt(2, 'other-tab'));
		expect(local.getItem(EXPIRES_KEY)).toBe(LATER);
		expect(store.ready).toBe(true);
	});

	it('retrying after the server recovers restores the session', async () => {
		const { store, local, api } = setup(stored);
		api.me.mockRejectedValueOnce(offline());
		await store.restore();
		expect(store.restoreError).not.toBeNull();
		await store.retryRestore();
		expect(store.restoreError).toBeNull();
		expect(store.signedIn).toBe(true);
		expect(store.ready).toBe(true);
		expect(local.getItem(TOKEN_KEY)).toBe('stored');
	});

	it('choosing to sign in again drops the kept token and opens the login page', async () => {
		const { store, local, api } = setup(stored);
		api.me.mockRejectedValue(offline());
		await store.restore();
		await store.abandonRestore();
		expect(local.getItem(TOKEN_KEY)).toBeNull();
		expect(store.restoreError).toBeNull();
		expect(store.ready).toBe(true);
		expect(goto).toHaveBeenCalledWith('/login');
	});
});

describe('a token that crosses tabs', () => {
	it('is adopted when it names the same user', async () => {
		const { store, peer, local, tokenSet } = await signedIn();
		peer.postMessage({ type: 'token', token: jwt(1, 'renewed'), expiresAt: LATER });
		expect(store.signedIn).toBe(true);
		expect(tokenSet()).toEqual([jwt(1, 'renewed')]);
		expect(local.getItem(TOKEN_KEY)).toBe(jwt(1, 'renewed'));
		expect(local.getItem(EXPIRES_KEY)).toBe(LATER);
	});

	it('a token broadcast by an old tab of the same user is adopted: the token itself names its owner', async () => {
		const { store, peer, tokenSet } = await signedIn();
		// The previous code sends exactly these three fields and nothing else.
		peer.postMessage({ type: 'token', token: jwt(1, 'from-old-tab'), expiresAt: LATER });
		expect(store.signedIn).toBe(true);
		expect(tokenSet()).toEqual([jwt(1, 'from-old-tab')]);
	});

	it('a token broadcast for another user ends the session, keeps that token stored and clears the connection', async () => {
		const { store, peer, local, tokenSet, sent } = await signedIn();
		// The other tab signed in as Luis: its token is what storage holds now.
		local.setItem(TOKEN_KEY, jwt(2, 'luis'));
		local.setItem(EXPIRES_KEY, LATER);
		peer.postMessage({ type: 'token', token: jwt(2, 'luis'), expiresAt: LATER });
		expect(store.signedIn).toBe(false);
		expect(tokenSet()).not.toContain(jwt(2, 'luis'));
		expect(tokenSet().at(-1)).toBeNull();
		// Luis' token stays for his tab, and nobody is told to log out.
		expect(local.getItem(TOKEN_KEY)).toBe(jwt(2, 'luis'));
		expect(sent()).not.toContainEqual({ type: 'logout' });
		expect(store.loginError).not.toBeNull();
		expect(goto).toHaveBeenCalledWith('/login');
	});

	it('a token that does not name anyone is not adopted either: unknown always fails closed', async () => {
		const { store, peer, tokenSet } = await signedIn();
		peer.postMessage({ type: 'token', token: 'not-a-jwt', expiresAt: LATER });
		expect(store.signedIn).toBe(false);
		expect(tokenSet()).not.toContain('not-a-jwt');
		expect(goto).toHaveBeenCalledWith('/login');
	});

	it('keeps logout shared between tabs', async () => {
		const { store, peer, local } = await signedIn();
		peer.postMessage({ type: 'logout' });
		expect(store.signedIn).toBe(false);
		expect(local.getItem(TOKEN_KEY)).toBeNull();
	});

	it('renews once: a token another tab renewed for the same user is reused, not requested again', async () => {
		const { store, api, local } = await signedIn();
		local.setItem(TOKEN_KEY, jwt(1, 'shared'));
		local.setItem(EXPIRES_KEY, LATER);
		await store.keepSession();
		expect(api.refresh).not.toHaveBeenCalled();
		expect(store.signedIn).toBe(true);
	});

	it('keeping the session while storage holds another user\'s token ends this tab without touching it', async () => {
		const { store, api, local, sent } = await signedIn();
		local.setItem(TOKEN_KEY, jwt(2, 'luis'));
		local.setItem(EXPIRES_KEY, LATER);
		await store.keepSession();
		expect(api.refresh).not.toHaveBeenCalled();
		expect(store.signedIn).toBe(false);
		expect(local.getItem(TOKEN_KEY)).toBe(jwt(2, 'luis'));
		expect(sent()).not.toContainEqual({ type: 'logout' });
	});

	it('a refresh grant for another user ends the tab and leaves the connection clear', async () => {
		const { store, api, local, tokenSet, sent } = await signedIn();
		const own = local.getItem(TOKEN_KEY);
		const already = sent().length;
		// Luis signed in in another tab meanwhile: the shared refresh cookie is his, so the grant names him.
		api.refresh.mockResolvedValue({ token: jwt(2, 'luis-grant'), expiresAt: LATER });
		await store.keepSession();
		expect(api.refresh).toHaveBeenCalledOnce();
		expect(store.signedIn).toBe(false);
		expect(tokenSet()).not.toContain(jwt(2, 'luis-grant'));
		expect(tokenSet().at(-1)).toBeNull();
		expect(local.getItem(TOKEN_KEY)).toBe(own);
		expect(sent().slice(already)).toEqual([]);
		expect(goto).toHaveBeenCalledWith('/login');
	});

	it('a 401 in a tab does not wipe the token of another user stored meanwhile', async () => {
		const { store, local } = await signedIn();
		local.setItem(TOKEN_KEY, jwt(2, 'luis'));
		local.setItem(EXPIRES_KEY, LATER);
		store.report(unauthorized());
		expect(store.signedIn).toBe(false);
		expect(local.getItem(TOKEN_KEY)).toBe(jwt(2, 'luis'));
	});
});

describe('account identity', () => {
	it('reload settles its status when the account list was rebuilt meanwhile', async () => {
		const tab = setup();
		const gate = deferred<never[]>();
		tab.api.listClients.mockImplementation(async () => gate.promise);
		await tab.store.signIn('ana', 'pw');
		await settle();
		expect(tab.store.dataStatus).toBe('loading');
		await tab.store.refreshAccounts();
		gate.resolve([]);
		await settle();
		expect(tab.store.dataStatus).toBe('ready');
	});

	it('refreshing the account list keeps the active account object while nothing about it changed', async () => {
		const { store } = await signedIn();
		const before = store.account;
		await store.refreshAccounts();
		expect(store.account).toBe(before);
	});

	it('discards the late settings of the account switched away from', async () => {
		const { store, api } = await signedIn();
		const late = deferred<AppSettings>();
		api.getSettings.mockImplementation(async (id: number) => (id === 2 ? late.promise : defaultSettings()));
		store.switchAccount(2);
		await settle();
		store.switchAccount(1);
		await settle();
		late.resolve({ ...defaultSettings(), currencyCode: 'EUR' });
		await settle();
		expect(store.account && store.isOwnActive).toBe(true);
		expect(store.settings.currencyCode).toBe(defaultSettings().currencyCode);
		expect(store.settingsDraft.currencyCode).toBe(defaultSettings().currencyCode);
		expect(store.dataStatus).toBe('ready');
	});

	it('a failed switch leaves the current account and its data as they were', async () => {
		const { store, api } = await signedIn();
		api.getSettings.mockImplementation(async (id: number) => {
			if (id === 2) throw offline();
			return defaultSettings();
		});
		store.switchAccount(2);
		await settle();
		expect(store.isOwnActive).toBe(true);
		expect(store.dataStatus).toBe('ready');
		expect(store.toasts.some((toast) => toast.error)).toBe(true);
		expect(store.settings.currencyCode).toBe(defaultSettings().currencyCode);
	});

	it('a switch to a shared account loads its settings and data, and switching back restores the own account', async () => {
		const { store, api } = await signedIn();
		api.getSettings.mockImplementation(async (id: number) => (id === 2 ? { ...defaultSettings(), currencyCode: 'EUR' } : defaultSettings()));
		store.switchAccount(2);
		await settle();
		expect(store.isOwnActive).toBe(false);
		expect(store.settings.currencyCode).toBe('EUR');
		expect(store.dataStatus).toBe('ready');
		store.switchAccount(1);
		await settle();
		expect(store.isOwnActive).toBe(true);
		expect(store.settings.currencyCode).toBe(defaultSettings().currencyCode);
		expect(store.dataStatus).toBe('ready');
	});

	it('discards a late sharing answer for an account that is no longer current', async () => {
		const { store, api } = await signedIn();
		store.switchAccount(2);
		await settle();
		expect(store.sharingScope).toBe(2);
		const late = deferred<{ readerId: number }[]>();
		api.grants.mockImplementation((async () => late.promise) as never);
		const loading = store.loadSharing();
		store.switchAccount(1);
		await settle();
		late.resolve([{ readerId: 9 }]);
		await loading;
		expect(store.sharing.grants).toEqual([]);
		expect(store.sharingStatus).not.toBe('loading');
	});

	it('resets the settings on sign-out, keeping the login language', async () => {
		const tab = setup();
		tab.api.getSettings.mockResolvedValue({ ...defaultSettings(), currencyCode: 'EUR', locale: 'en', theme: 'dark' });
		await tab.store.signIn('ana', 'pw');
		await settle();
		expect(tab.store.settings.currencyCode).toBe('EUR');
		await tab.store.signOut();
		const blank = defaultSettings();
		expect(tab.store.settings.currencyCode).toBe(blank.currencyCode);
		expect(tab.store.settingsDraft.currencyCode).toBe(blank.currencyCode);
		expect(tab.store.ownSettings.currencyCode).toBe(blank.currencyCode);
		expect(tab.store.ownSettings.theme).toBe(blank.theme);
		expect(tab.store.loginLocale).toBe('en');
	});

	it('sign-out keeps the stored theme', async () => {
		const tab = setup({ 'facturas.theme': 'dark' });
		await tab.store.signIn('ana', 'pw');
		await settle();
		await tab.store.signOut();
		expect(tab.store.ownSettings.theme).toBe('dark');
		expect(tab.store.settings.theme).toBe('dark');
	});

	it('a demotion while loading leaves writes hidden and settles the load', async () => {
		const { store, api } = await signedIn();
		const gate = deferred<never[]>();
		api.listClients.mockImplementation(async () => gate.promise);
		store.switchAccount(2);
		await settle();
		expect(store.canWrite).toBe(true);
		expect(store.dataStatus).toBe('loading');
		api.accounts.mockResolvedValue([ownerAccount(), sharedAccount('read')]);
		await store.refreshAccounts();
		gate.resolve([]);
		await settle();
		expect(store.canWrite).toBe(false);
		expect(store.dataStatus).toBe('ready');
	});
});
