import { describe, expect, it, vi } from 'vitest';
import { cacheLists } from './cache';

function fakeApi() {
	return {
		listThings: vi.fn(async (accountId: number) => [{ accountId, n: 1 }]),
		saveThing: vi.fn(async (_accountId: number) => {}),
		listOthers: vi.fn(async (accountId: number) => [accountId]),
		unrelated: vi.fn(async (_accountId: number) => {}),
		other: vi.fn(async () => 'x')
	};
}
const options = { reads: ['listThings', 'listOthers'], writes: { saveThing: ['listThings'] } } as const;

describe('cacheLists', () => {
	it('reuses an answer within its lifetime and asks again after it', async () => {
		const api = fakeApi();
		let now = 1000;
		const cache = cacheLists(api, { ...options, ttlMs: 30_000, now: () => now });
		await cache.api.listThings(1);
		await cache.api.listThings(1);
		expect(api.listThings).toHaveBeenCalledTimes(1);
		now += 29_999;
		await cache.api.listThings(1);
		expect(api.listThings).toHaveBeenCalledTimes(1);
		now += 2;
		await cache.api.listThings(1);
		expect(api.listThings).toHaveBeenCalledTimes(2);
	});

	it('never serves the answer of one account to another', async () => {
		const api = fakeApi();
		const cache = cacheLists(api, options);
		expect(await cache.api.listThings(1)).toEqual([{ accountId: 1, n: 1 }]);
		expect(await cache.api.listThings(2)).toEqual([{ accountId: 2, n: 1 }]);
		expect(api.listThings).toHaveBeenCalledTimes(2);
	});

	it('drops only the reads a write is mapped to', async () => {
		const api = fakeApi();
		const cache = cacheLists(api, options);
		await cache.api.listThings(1);
		await cache.api.listOthers(1);
		await cache.api.saveThing(1);
		await cache.api.listThings(1);
		await cache.api.listOthers(1);
		expect(api.listThings).toHaveBeenCalledTimes(2);
		expect(api.listOthers).toHaveBeenCalledTimes(1);
		await cache.api.unrelated(1);
		await cache.api.listThings(1);
		expect(api.listThings).toHaveBeenCalledTimes(2);
	});

	it('drops the mapped answers when a write runs, and a write that fails drops them too', async () => {
		const api = fakeApi();
		const cache = cacheLists(api, options);
		await cache.api.listThings(1);
		await cache.api.saveThing(1);
		await cache.api.listThings(1);
		expect(api.listThings).toHaveBeenCalledTimes(2);
		api.saveThing.mockRejectedValueOnce(new Error('boom'));
		await expect(cache.api.saveThing(1)).rejects.toThrow('boom');
		await cache.api.listThings(1);
		expect(api.listThings).toHaveBeenCalledTimes(3);
	});

	it('does not store an answer that was requested before a write finished', async () => {
		const api = fakeApi();
		let release!: () => void;
		api.listThings.mockImplementationOnce(() => new Promise((done) => (release = () => done([{ accountId: 1, n: 0 }]))));
		const cache = cacheLists(api, options);
		const early = cache.api.listThings(1);
		await cache.api.saveThing(1);
		release();
		await early;
		await cache.api.listThings(1);
		expect(api.listThings).toHaveBeenCalledTimes(2);
	});

	it('drops everything on clear (an account switch or a sign-out)', async () => {
		const api = fakeApi();
		const cache = cacheLists(api, options);
		await cache.api.listThings(1);
		cache.clear();
		await cache.api.listThings(1);
		expect(api.listThings).toHaveBeenCalledTimes(2);
	});

	it('shares one request between concurrent callers, hands out copies and does not keep failures', async () => {
		const api = fakeApi();
		const cache = cacheLists(api, options);
		const [a, b] = await Promise.all([cache.api.listThings(1), cache.api.listThings(1)]);
		expect(api.listThings).toHaveBeenCalledTimes(1);
		expect(a).not.toBe(b);
		a[0].n = 99;
		expect((await cache.api.listThings(1))[0].n).toBe(1);
		api.listThings.mockRejectedValueOnce(new Error('down'));
		await expect(cache.api.listThings(2)).rejects.toThrow('down');
		await cache.api.listThings(2);
		expect(api.listThings).toHaveBeenCalledTimes(3);
	});

	it('leaves other methods untouched', async () => {
		const api = fakeApi();
		const cache = cacheLists(api, options);
		await cache.api.other();
		await cache.api.other();
		expect(api.other).toHaveBeenCalledTimes(2);
	});

	it('a fresh read ignores a cached answer and replaces it', async () => {
		const api = fakeApi();
		const cache = cacheLists(api, options);
		await cache.api.listThings(1);
		api.listThings.mockResolvedValueOnce([{ accountId: 1, n: 2 }]);
		expect(await cache.fresh(() => cache.api.listThings(1))).toEqual([{ accountId: 1, n: 2 }]);
		expect(api.listThings).toHaveBeenCalledTimes(2);
	});

	it('a consulting read after a fresh read reuses the fresh answer', async () => {
		const api = fakeApi();
		const cache = cacheLists(api, options);
		await cache.api.listThings(1);
		api.listThings.mockResolvedValueOnce([{ accountId: 1, n: 2 }]);
		await cache.fresh(() => cache.api.listThings(1));
		expect(await cache.api.listThings(1)).toEqual([{ accountId: 1, n: 2 }]);
		expect(api.listThings).toHaveBeenCalledTimes(2);
	});
});
