import assert from 'node:assert/strict';
import { test } from 'node:test';

import { loadRuntimeLimits } from '../config.ts';

test('runtime limits default to 5 deliveries and a 25 s shutdown grace, and reject non-positive values', () => {
	assert.deepEqual(loadRuntimeLimits({}), { maxDeliveries: 5, shutdownGraceMs: 25_000 });
	assert.deepEqual(loadRuntimeLimits({ MAX_DELIVERIES: '3', SHUTDOWN_GRACE_MS: '40000' }), {
		maxDeliveries: 3,
		shutdownGraceMs: 40_000
	});
	assert.throws(() => loadRuntimeLimits({ MAX_DELIVERIES: '0' }), /MAX_DELIVERIES/);
	assert.throws(() => loadRuntimeLimits({ SHUTDOWN_GRACE_MS: 'x' }), /SHUTDOWN_GRACE_MS/);
});
