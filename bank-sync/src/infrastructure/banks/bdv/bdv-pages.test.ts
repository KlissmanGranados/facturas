import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { BdvRow } from './bdv-format.ts';
import { collectUntil, type Pager } from './bdv-pages.ts';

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
