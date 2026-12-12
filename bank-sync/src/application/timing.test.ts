import assert from 'node:assert/strict';
import { test } from 'node:test';

import { claimTimings } from './timing.ts';

test('the reclaim idle is longer than the claim marker TTL, and the session lock expires before either', () => {
	for (const exportTimeoutSec of [1, 150, 600]) {
		const t = claimTimings(exportTimeoutSec);
		assert.equal(t.processingTtlSec, exportTimeoutSec + 120);
		assert.equal(t.reclaimIdleMs, (t.processingTtlSec + 5) * 1000);
		assert.ok(t.reclaimIdleMs > t.processingTtlSec * 1000, 'the first redelivery finds the marker expired');
		assert.ok(t.sessionLockTtlSec * 1000 < t.reclaimIdleMs, 'the lock is gone before a redelivery can run');
		assert.ok(t.sessionLockTtlSec > exportTimeoutSec, 'the lock outlives the export deadline');
	}
});
