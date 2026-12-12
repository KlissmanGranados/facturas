import assert from 'node:assert/strict';
import { test } from 'node:test';

import { MAX_EMPTY_WAITS, nextBatchStep } from './mercantil-gateway.ts';

// The scroll loop itself needs a real browser; the decision taken after a full
// batch is a pure function and is pinned here.

test('a batch that arrived, or rows that grew, continue the loop and reset the timeout count', () => {
	assert.equal(nextBatchStep({ responded: true, rowsGrew: false }, 0), 'continue');
	assert.equal(nextBatchStep({ responded: true, rowsGrew: true }, 0), 'continue');
	assert.equal(nextBatchStep({ responded: false, rowsGrew: true }, 0), 'continue');
});

test('a timeout after a full batch scrolls and waits again, up to two more times, then takes the list as complete', () => {
	assert.equal(MAX_EMPTY_WAITS, 2);
	assert.equal(nextBatchStep({ responded: false, rowsGrew: false }, 1), 'retry');
	assert.equal(nextBatchStep({ responded: false, rowsGrew: false }, 2), 'retry');
	assert.equal(nextBatchStep({ responded: false, rowsGrew: false }, 3), 'complete');
});

test('an exact multiple of the batch size completes: three silent waits end the list without failing', () => {
	let timeouts = 0;
	const steps: string[] = [];
	for (;;) {
		timeouts++;
		const step = nextBatchStep({ responded: false, rowsGrew: false }, timeouts);
		steps.push(step);
		if (step !== 'retry') break;
	}
	assert.deepEqual(steps, ['retry', 'retry', 'complete']);
});

test('rows that arrive on the second wait continue the loop instead of ending the list', () => {
	assert.equal(nextBatchStep({ responded: false, rowsGrew: false }, 1), 'retry');
	assert.equal(nextBatchStep({ responded: false, rowsGrew: true }, 2), 'continue');
});
