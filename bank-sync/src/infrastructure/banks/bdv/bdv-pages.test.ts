import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { BdvRow } from './bdv-format.ts';
import { collectUntil, type Pager, loadWithRetries } from './bdv-pages.ts';

const row = (reference: string): BdvRow => ({
	date: '27-11-2026 10:00',
	reference,
	description: 'X',
	indicator: 'CREDITO',
	amount: '1,00 Bs.',
	balance: '1,00 Bs.'
});

/** A table of references, newest first, shown `small` per page until enlarged to `large`. */
function fakePager(references: string[], small = 2, large = 3) {
	const calls: string[] = [];
	let size = small;
	let offset = 0;
	const page = (): BdvRow[] => references.slice(offset, offset + size).map(row);
	const pager: Pager = {
		async current() {
			calls.push('current');
			return page();
		},
		async hasMore() {
			return offset + size < references.length;
		},
		async enlarge() {
			calls.push('enlarge');
			size = large;
			offset = 0;
			return page();
		},
		async next() {
			if (offset + size >= references.length) {
				return undefined;
			}
			calls.push('next');
			offset += size;
			return page();
		}
	};
	return { pager, calls };
}

const refs = (rows: BdvRow[]): string[] => rows.map((item) => item.reference);

test('stops at the first page when the last stored reference is on it', async () => {
	const { pager, calls } = fakePager(['9', '8', '7', '6', '5', '4', '3']);
	const result = await collectUntil(pager, '8');
	assert.deepEqual(refs(result.rows), ['9', '8']);
	assert.equal(result.reachedEnd, false);
	assert.deepEqual(calls, ['current']);
});

test('otherwise enlarges the page and goes on until it finds the reference', async () => {
	const { pager, calls } = fakePager(['9', '8', '7', '6', '5', '4', '3']);
	const result = await collectUntil(pager, '5');
	assert.deepEqual(refs(result.rows), ['9', '8', '7', '6', '5', '4']);
	assert.equal(result.reachedEnd, false);
	assert.deepEqual(calls, ['current', 'enlarge', 'next']);
});

test('reads to the end when the reference never shows up', async () => {
	const { pager } = fakePager(['9', '8', '7', '6', '5', '4', '3']);
	const result = await collectUntil(pager, '1');
	assert.deepEqual(refs(result.rows), ['9', '8', '7', '6', '5', '4', '3']);
	assert.equal(result.reachedEnd, true);
});

test('reads to the end without a reference', async () => {
	const { pager } = fakePager(['9', '8', '7', '6', '5']);
	const result = await collectUntil(pager, undefined);
	assert.deepEqual(refs(result.rows), ['9', '8', '7', '6', '5']);
	assert.equal(result.reachedEnd, true);
});

test('a single page is read once, without enlarging', async () => {
	const { pager, calls } = fakePager(['9', '8']);
	const result = await collectUntil(pager, '1');
	assert.deepEqual(refs(result.rows), ['9', '8']);
	assert.equal(result.reachedEnd, true);
	assert.deepEqual(calls, ['current']);
});

test('gives up after too many pages', async () => {
	const { pager } = fakePager(Array.from({ length: 100 }, (_, index) => String(index)), 1, 1);
	await assert.rejects(collectUntil(pager, undefined, 5), /more than 5 pages/);
});

test('an unanswered load is tried again after each delay until it yields a value', async () => {
	const waits: number[] = [];
	const attempts: number[] = [];
	const loaded = await loadWithRetries(
		async (attempt) => {
			attempts.push(attempt);
			return attempt === 3 ? 'rows' : undefined;
		},
		[5, 10, 15],
		async (ms) => void waits.push(ms)
	);
	assert.equal(loaded, 'rows');
	assert.deepEqual(attempts, [1, 2, 3]);
	assert.deepEqual(waits, [5, 10]);
});

test('a load that answers at once is not repeated and one that never does ends undefined', async () => {
	const waits: number[] = [];
	const sleep = async (ms: number): Promise<void> => void waits.push(ms);
	assert.equal(await loadWithRetries(async () => 'rows', [5], sleep), 'rows');
	assert.deepEqual(waits, []);
	let calls = 0;
	assert.equal(await loadWithRetries(async () => void calls++, [5, 10], sleep), undefined);
	assert.equal(calls, 3);
	assert.deepEqual(waits, [5, 10]);
});

test('an error while loading is not retried', async () => {
	let calls = 0;
	await assert.rejects(
		loadWithRetries(async () => { calls++; throw new Error('closed'); }, [5, 10], async () => undefined),
		/closed/
	);
	assert.equal(calls, 1);
});
