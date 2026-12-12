import { describe, expect, it } from 'vitest';
import { SessionSync, SessionUserMismatch, TokenStore, tokenOwner, type ChannelLike, type SessionMessage } from './session-sync';

class MemoryStorage implements Storage {
	private data = new Map<string, string>();
	get length() {
		return this.data.size;
	}
	clear() {
		this.data.clear();
	}
	getItem(key: string) {
		return this.data.get(key) ?? null;
	}
	key(i: number) {
		return [...this.data.keys()][i] ?? null;
	}
	removeItem(key: string) {
		this.data.delete(key);
	}
	setItem(key: string, value: string) {
		this.data.set(key, value);
	}
}

const base64url = (value: object) => btoa(JSON.stringify(value)).replace(/=+$/, '').replace(/\+/g, '-').replace(/\//g, '_');
/** A token shaped like the server's: `header.payload.signature`, the payload naming its owner in `sub`. */
const jwt = (sub: number | string, tag = '') => `${base64url({ alg: 'HS256' })}.${base64url({ sub: String(sub), tag })}.sig`;

const FUTURE = '2099-01-01T00:00:00Z';
const PAST = '2000-01-01T00:00:00Z';

class FakeChannel implements ChannelLike {
	static all: FakeChannel[] = [];
	onmessage: ((event: { data: unknown }) => void) | null = null;
	posted: unknown[] = [];
	closed = false;
	constructor(readonly name: string) {
		FakeChannel.all.push(this);
	}
	postMessage(data: unknown) {
		this.posted.push(data);
		for (const other of FakeChannel.all) if (other !== this && other.name === this.name) other.onmessage?.({ data });
	}
	close() {
		this.closed = true;
	}
}

describe('TokenStore', () => {
	it('keeps the token and its expiry in local storage and drops the legacy key', () => {
		const local = new MemoryStorage();
		const legacy = new MemoryStorage();
		legacy.setItem('facturador.token', 'old');
		const store = new TokenStore(local, legacy);
		expect(legacy.getItem('facturador.token')).toBeNull();
		store.save('jwt', FUTURE);
		expect(store.load()).toEqual({ token: 'jwt', expiresAt: FUTURE });
		store.clear();
		expect(store.load()).toBeNull();
	});

	it('only resumes a stored token that has not expired', () => {
		const store = new TokenStore(new MemoryStorage(), null);
		expect(store.resumable()).toBeNull();
		store.save('jwt', PAST);
		expect(store.resumable()).toBeNull();
		expect(store.load()).toBeNull();
		store.save('jwt', FUTURE);
		expect(store.resumable()).toEqual({ token: 'jwt', expiresAt: FUTURE });
	});

	it('forgets a stored token only while it is this user\'s', () => {
		const store = new TokenStore(new MemoryStorage(), null);
		store.save(jwt(2), FUTURE);
		store.clearIfOwnedBy(1);
		expect(store.load()?.token).toBe(jwt(2));
		store.save('unreadable', FUTURE);
		store.clearIfOwnedBy(1);
		expect(store.load()?.token).toBe('unreadable');
		store.save(jwt(1), FUTURE);
		store.clearIfOwnedBy(1);
		expect(store.load()).toBeNull();
		store.save(jwt(2), FUTURE);
		store.clearIfOwnedBy(null);
		expect(store.load()).toBeNull();
	});

	it('works without any storage', () => {
		const store = new TokenStore(null, null);
		store.save('jwt', FUTURE);
		expect(store.load()).toBeNull();
	});
});

describe('SessionSync', () => {
	function build(withLocks: boolean) {
		FakeChannel.all = [];
		const store = new TokenStore(new MemoryStorage(), null);
		const held: string[] = [];
		const locks = withLocks
			? { request: async <T>(name: string, cb: () => Promise<T>) => (held.push(name), cb()) }
			: null;
		const sync = new SessionSync(store, (name) => new FakeChannel(name), locks);
		return { store, sync, held };
	}

	const OLD = '2030-01-01T00:00:00Z';

	it('refreshes under the lock, stores and broadcasts the new token', async () => {
		const { store, sync, held } = build(true);
		store.save(jwt(1, 'a'), OLD);
		const peer = new FakeChannel('facturador.session');
		const seen: SessionMessage[] = [];
		peer.onmessage = (e) => seen.push(e.data as SessionMessage);
		const grant = await sync.refresh(async () => ({ token: jwt(1, 'b'), expiresAt: FUTURE }), OLD, 1);
		expect(grant).toEqual({ token: jwt(1, 'b'), expiresAt: FUTURE });
		expect(held).toEqual(['facturador.refresh']);
		expect(store.load()).toEqual({ token: jwt(1, 'b'), expiresAt: FUTURE });
		expect(seen).toEqual([{ type: 'token', token: jwt(1, 'b'), expiresAt: FUTURE }]);
	});

	it('refresh reuses a newer stored token of the same user', async () => {
		const { store, sync } = build(true);
		store.save(jwt(1, 'other-tab'), FUTURE);
		let calls = 0;
		const grant = await sync.refresh(async () => (calls++, { token: jwt(1, 'x'), expiresAt: FUTURE }), OLD, 1);
		expect(calls).toBe(0);
		expect(grant).toEqual({ token: jwt(1, 'other-tab'), expiresAt: FUTURE });
	});

	it('refresh does not reuse a stored token of another user, and leaves it in place', async () => {
		const { store, sync } = build(true);
		store.save(jwt(2), FUTURE);
		let calls = 0;
		await expect(sync.refresh(async () => (calls++, { token: jwt(1), expiresAt: FUTURE }), OLD, 1)).rejects.toBeInstanceOf(SessionUserMismatch);
		expect(calls).toBe(0);
		expect(store.load()).toEqual({ token: jwt(2), expiresAt: FUTURE });
	});

	it('does not reuse a newer stored token that names nobody', async () => {
		const { store, sync } = build(true);
		store.save('unreadable', FUTURE);
		let calls = 0;
		await expect(sync.refresh(async () => (calls++, { token: jwt(1), expiresAt: FUTURE }), OLD, 1)).rejects.toBeInstanceOf(SessionUserMismatch);
		expect(calls).toBe(0);
	});

	it('refresh rejects a grant whose owner is another user: nothing stored, nothing broadcast', async () => {
		const { store, sync } = build(true);
		store.save(jwt(1, 'mine'), OLD);
		const peer = new FakeChannel('facturador.session');
		const seen: SessionMessage[] = [];
		peer.onmessage = (e) => seen.push(e.data as SessionMessage);
		await expect(sync.refresh(async () => ({ token: jwt(2, 'theirs'), expiresAt: FUTURE }), OLD, 1)).rejects.toBeInstanceOf(SessionUserMismatch);
		expect(store.load()).toEqual({ token: jwt(1, 'mine'), expiresAt: OLD });
		expect(seen).toEqual([]);
		await expect(sync.refresh(async () => ({ token: 'unreadable', expiresAt: FUTURE }), OLD, 1)).rejects.toBeInstanceOf(SessionUserMismatch);
		expect(seen).toEqual([]);
	});

	it('works without the Web Locks API', async () => {
		const { sync } = build(false);
		const grant = await sync.refresh(async () => ({ token: jwt(1, 'b'), expiresAt: FUTURE }), PAST, 1);
		expect(grant.token).toBe(jwt(1, 'b'));
	});

	it('does not store anything when the refresh fails', async () => {
		const { store, sync } = build(true);
		store.save(jwt(1, 'a'), OLD);
		await expect(
			sync.refresh(async () => {
				throw new Error('boom');
			}, OLD, 1)
		).rejects.toThrow('boom');
		expect(store.load()?.token).toBe(jwt(1, 'a'));
	});

	it('delivers messages from other tabs and ignores malformed ones', () => {
		const { sync } = build(true);
		const got: SessionMessage[] = [];
		sync.listen((m) => got.push(m));
		const peer = new FakeChannel('facturador.session');
		peer.postMessage({ type: 'logout' });
		peer.postMessage({ type: 'token', token: 't', expiresAt: FUTURE });
		peer.postMessage({ type: 'token', token: 1 });
		peer.postMessage('junk');
		expect(got).toEqual([{ type: 'logout' }, { type: 'token', token: 't', expiresAt: FUTURE }]);
	});

	it('broadcasts logout and tolerates a missing BroadcastChannel', () => {
		const { sync } = build(true);
		const peer = new FakeChannel('facturador.session');
		sync.broadcast({ type: 'logout' });
		expect(peer.posted).toEqual([]);
		const none = new SessionSync(new TokenStore(null, null), () => null, null);
		none.listen(() => {});
		none.broadcast({ type: 'logout' });
	});
});

describe('tokenOwner', () => {
	it('reads the user id the token names', () => {
		expect(tokenOwner(jwt(42))).toBe(42);
		// base64url without padding and with the url alphabet, as the server writes it.
		const payload = base64url({ sub: '7', name: 'Ñandú ??>>' });
		expect(tokenOwner(`h.${payload}.s`)).toBe(7);
	});

	it.each([
		['not three segments', 'a.b'],
		['empty', ''],
		['bad base64', 'h.%%%.s'],
		['bad json', `h.${btoa('{nope')}.s`],
		['a payload that is not an object', `h.${btoa('"7"')}.s`],
		['no sub', `h.${base64url({ sid: 1 })}.s`],
		['a numeric sub', `h.${base64url({ sub: 7 })}.s`],
		['a non-numeric sub', `h.${base64url({ sub: 'ana' })}.s`],
		['a zero sub', `h.${base64url({ sub: '0' })}.s`],
		['a negative sub', `h.${base64url({ sub: '-3' })}.s`]
	])('answers null for %s', (_name, token) => {
		expect(tokenOwner(token)).toBeNull();
	});
});
