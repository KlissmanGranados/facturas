import { describe, expect, it, vi } from 'vitest';
import type { AccountAccess } from '#lib/domain';
import { AppStore } from './app.svelte';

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
	vi.spyOn(store.invoiceService, 'all').mockResolvedValue([]);
	vi.spyOn(store.invoiceService, 'search').mockResolvedValue([]);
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
		expect(store.invoicesLoaded).toBe(true);
		expect(store.invoices).toEqual([]);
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
