import assert from 'node:assert/strict';
import type { AddressInfo } from 'node:net';
import { test } from 'node:test';

import { createHealthServer } from './health-server.ts';

async function withServer<T>(healthy: () => Promise<boolean>, run: (base: string) => Promise<T>): Promise<T> {
	const server = createHealthServer({ banks: () => ['banesco'], healthy });
	await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
	try {
		return await run(`http://127.0.0.1:${(server.address() as AddressInfo).port}`);
	} finally {
		await new Promise((resolve) => server.close(resolve));
	}
}

test('GET /health is 200 with the banks when the consumer is healthy, no auth needed', async () => {
	await withServer(async () => true, async (base) => {
		const response = await fetch(`${base}/health`);
		assert.equal(response.status, 200);
		assert.deepEqual(await response.json(), { status: 'ok', banks: ['banesco'] });
	});
});

test('GET /health is 503 when unhealthy or when the probe throws', async () => {
	await withServer(async () => false, async (base) => {
		const response = await fetch(`${base}/health`);
		assert.equal(response.status, 503);
		assert.deepEqual(await response.json(), { status: 'unavailable', banks: ['banesco'] });
	});
	await withServer(
		async () => {
			throw new Error('boom');
		},
		async (base) => assert.equal((await fetch(`${base}/health`)).status, 503)
	);
});

test('only GET /health exists: other routes are 404 and other methods 405 is allowed on /health', async () => {
	await withServer(async () => true, async (base) => {
		assert.equal((await fetch(`${base}/banesco/anything`, { method: 'POST', body: '{}' })).status, 404);
		assert.equal((await fetch(`${base}/health`, { method: 'POST' })).status, 405);
	});
});
