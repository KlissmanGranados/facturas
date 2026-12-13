import { describe, expect, it, vi } from 'vitest';
import { AppError } from '#lib/application/errors';
import type { AccountAccess } from '#lib/domain';
import { AppStore } from './app.svelte';
import { emptySummary, pageOf } from './invoice-page.support';

const account = { owner: { id: 1, username: 'owner', name: 'Owner' }, permission: 'read' } as unknown as AccountAccess;

function deferred<T>() {
	let resolve!: (value: T) => void;
	const promise = new Promise<T>((done) => (resolve = done));
	return { promise, resolve };
}

function storeWith(gate: Promise<unknown[]>) {
	const store = new AppStore();
	store.account = account;
	vi.spyOn(store.clientService, 'all').mockImplementation(async () => (await gate) as never);
	vi.spyOn(store.invoiceService, 'summary').mockResolvedValue(emptySummary());
	vi.spyOn(store.invoiceService, 'page').mockResolvedValue(pageOf([]));
	vi.spyOn(store.taxService, 'all').mockResolvedValue([]);
	vi.spyOn(store.withholdingService, 'all').mockResolvedValue([]);
	return store;
}

describe('collection loading flags', () => {
	it('start not loaded, so views show a skeleton instead of an empty state', () => {
		const store = new AppStore();
		expect(store.dataLoaded).toBe(false);
		expect(store.invoicesLoaded).toBe(false);
		expect(store.sharingLoaded).toBe(false);
	});

	it('turn loaded only once the fetch resolved, even when it resolved empty', async () => {
		const gate = deferred<unknown[]>();
		const store = storeWith(gate.promise);
		const pending = store.reload();
		expect(store.dataLoaded).toBe(false);
		gate.resolve([]);
		await pending;
		expect(store.dataLoaded).toBe(true);
		expect(store.summary?.issued.count).toBe(0);
	});

	it('a later reload keeps the data on screen instead of flashing a skeleton', async () => {
		const gate = deferred<unknown[]>();
		gate.resolve([]);
		const store = storeWith(gate.promise);
		await store.reload();
		const again = store.reload();
		expect(store.dataLoaded).toBe(true);
		await again;
	});

	it('a failed first load is an error state, not loaded data, and retry recovers', async () => {
		const store = storeWith(Promise.resolve([]));
		const clients = vi.spyOn(store.clientService, 'all').mockRejectedValueOnce(new Error('boom'));
		await store.reload();
		expect(store.dataStatus).toBe('error');
		expect(store.dataLoaded).toBe(false);
		clients.mockResolvedValue([]);
		await store.retryLoad();
		expect(store.dataStatus).toBe('ready');
		expect(store.dataLoaded).toBe(true);
	});

	it('a failed refresh keeps data already on screen', async () => {
		const store = storeWith(Promise.resolve([]));
		await store.reload();
		vi.spyOn(store.clientService, 'all').mockRejectedValueOnce(new Error('boom'));
		await store.reload();
		expect(store.dataStatus).toBe('ready');
	});

	it('sharing is loaded after its fetch resolves', async () => {
		const store = new AppStore();
		store.account = account;
		vi.spyOn(store.accountService, 'grants').mockResolvedValue([]);
		const pending = store.loadSharing();
		expect(store.sharingLoaded).toBe(false);
		await pending;
		expect(store.sharingLoaded).toBe(true);
	});
});

describe('session restore flags', () => {
	function restoring(stored: { token: string; expiresAt: string } | null, resume?: Promise<unknown>) {
		const store = new AppStore();
		const internals = store as unknown as { tokens: { resumable: () => unknown; clear: () => void }; auth: { resume: () => Promise<unknown> } };
		vi.spyOn(internals.tokens, 'resumable').mockReturnValue(stored);
		vi.spyOn(internals.auth, 'resume').mockImplementation(() => resume ?? Promise.reject(new Error('unused')));
		return store;
	}

	it('a stored token shows the app frame (restoring) while the session loads', async () => {
		const gate = deferred<unknown>();
		// The server refuses the token (401): the stored session is discarded and login takes over.
		const refused = gate.promise.then(() => Promise.reject(new AppError({ kind: 'unauthorized', message: 'refused' })));
		const store = restoring({ token: 't', expiresAt: '2999-01-01T00:00:00Z' }, refused);
		const pending = store.restore();
		expect(store.restoring).toBe(true);
		expect(store.ready).toBe(false);
		gate.resolve({ session: null, settings: null });
		await pending.catch(() => undefined);
		expect(store.restoring).toBe(false);
		expect(store.ready).toBe(true);
	});

	it('without a stored token there is nothing to restore, so the shell never shows and login takes over', async () => {
		const store = restoring(null);
		const pending = store.restore();
		expect(store.restoring).toBe(false);
		await pending;
		expect(store.ready).toBe(true);
		expect(store.signedIn).toBe(false);
	});
});
