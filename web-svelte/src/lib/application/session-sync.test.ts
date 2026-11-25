import { describe, expect, it } from 'vitest';
import { SessionSync, TokenStore, type ChannelLike, type SessionMessage } from './session-sync';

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

	it('refreshes under the lock, stores and broadcasts the new token', async () => {
		const { store, sync, held } = build(true);
		store.save('a', '2030-01-01T00:00:00Z');
		const peer = new FakeChannel('facturador.session');
		const seen: SessionMessage[] = [];
		peer.onmessage = (e) => seen.push(e.data as SessionMessage);
		const grant = await sync.refresh(async () => ({ token: 'b', expiresAt: FUTURE }), '2030-01-01T00:00:00Z');
		expect(grant).toEqual({ token: 'b', expiresAt: FUTURE });
		expect(held).toEqual(['facturador.refresh']);
		expect(store.load()).toEqual({ token: 'b', expiresAt: FUTURE });
		expect(seen).toEqual([{ type: 'token', token: 'b', expiresAt: FUTURE }]);
	});

	it('skips the API call when another tab already refreshed', async () => {
		const { store, sync } = build(true);
		store.save('other-tab', FUTURE);
		let calls = 0;
		const grant = await sync.refresh(async () => (calls++, { token: 'x', expiresAt: FUTURE }), '2030-01-01T00:00:00Z');
		expect(calls).toBe(0);
		expect(grant).toEqual({ token: 'other-tab', expiresAt: FUTURE });
	});

	it('works without the Web Locks API', async () => {
		const { sync } = build(false);
		const grant = await sync.refresh(async () => ({ token: 'b', expiresAt: FUTURE }), PAST);
		expect(grant.token).toBe('b');
	});

	it('does not store anything when the refresh fails', async () => {
		const { store, sync } = build(true);
		store.save('a', '2030-01-01T00:00:00Z');
		await expect(
			sync.refresh(async () => {
				throw new Error('boom');
			}, '2030-01-01T00:00:00Z')
		).rejects.toThrow('boom');
		expect(store.load()?.token).toBe('a');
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
