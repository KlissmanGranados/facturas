// Runs only with REDIS_TEST_URL (a throwaway Redis), e.g.
//   docker run -d --rm --name bank-sync-test-redis -p 127.0.0.1:56399:6379 redis:7.4-alpine
//   REDIS_TEST_URL=redis://127.0.0.1:56399 pnpm test

import assert from 'node:assert/strict';
import { createHash, randomBytes, randomUUID } from 'node:crypto';
import { after, before, describe, test } from 'node:test';

import { ProcessJob } from '../application/process-job.ts';
import { SyncError } from '../domain/errors.ts';
import type { ExportRequest } from '../domain/export-request.ts';
import type { ExportSuccess } from '../domain/statement.ts';
import { AesGcmCipher } from './crypto/aes-gcm-cipher.ts';
import { RedisKeyedLock } from './locking/redis-lock.ts';
import { createRedisClient, type RedisClient } from './queue/redis-client.ts';
import { RedisResultPublisher, RedisRunStore, resultKey, runKey } from './queue/redis-run-store.ts';
import { StreamConsumer } from './queue/stream-consumer.ts';

const url = process.env.REDIS_TEST_URL;

const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

async function until(condition: () => Promise<boolean>, what: string): Promise<void> {
	for (let i = 0; i < 100; i++) {
		if (await condition()) {
			return;
		}
		await sleep(50);
	}
	throw new Error(`timed out waiting for ${what}`);
}

describe('redis adapters', { skip: url === undefined ? 'REDIS_TEST_URL is not set' : false }, () => {
	let redis: RedisClient;
	const cipher = new AesGcmCipher(randomBytes(32));
	const jobs = `bank-sync:test:jobs:${randomUUID()}`;
	const results = `bank-sync:test:results:${randomUUID()}`;
	const cleanup: string[] = [jobs, results];

	before(async () => {
		redis = createRedisClient(url as string, () => undefined);
		await redis.connect();
	});
	after(async () => {
		await redis.del(cleanup);
		redis.destroy();
	});

	test('the session lock uses the contract key, is exclusive, TTL-bound and released only by its owner', async () => {
		const lock = new RedisKeyedLock(redis, 210);
		const username = `user-${randomUUID()}`;
		const key = `bank-sync:lock:banesco:${createHash('sha256').update(username).digest('hex')}`;
		cleanup.push(key);
		const release = await lock.tryAcquire(`banesco:${username}`, 'run-1');
		assert.ok(release);
		assert.equal(await redis.get(key), 'run-1');
		const ttl = await redis.ttl(key);
		assert.ok(ttl > 200 && ttl <= 210, `ttl ${ttl}`);
		assert.ok(!key.includes(username));
		assert.equal(await lock.tryAcquire(`banesco:${username}`, 'run-2'), undefined);
		// A stranger's release does nothing; the owner's frees it, twice harmlessly.
		await redis.set(key, 'someone-else', { expiration: { type: 'EX', value: 60 } });
		await release();
		assert.equal(await redis.get(key), 'someone-else');
		await redis.set(key, 'run-1', { expiration: { type: 'EX', value: 60 } });
		const again = await lock.tryAcquire(`banesco:${username}`, 'run-3');
		assert.equal(again, undefined);
		await redis.del(key);
		const fresh = await lock.tryAcquire(`banesco:${username}`, 'run-4');
		assert.ok(fresh);
		await fresh();
		await fresh();
		assert.equal(await redis.get(key), null);
	});

	test('the run marker is NX with a TTL and the result cache lives seven days', async () => {
		const store = new RedisRunStore(redis);
		const runId = randomUUID();
		cleanup.push(runKey(runId, 1), resultKey(runId, 1));
		assert.equal(await store.claim(runId, 1, 270), true);
		assert.equal(await store.claim(runId, 1, 270), false);
		assert.equal(await redis.get(runKey(runId, 1)), 'processing');
		assert.ok((await redis.ttl(runKey(runId, 1))) > 260);
		assert.equal(await store.cachedResult(runId, 1), undefined);
		await store.cacheResult(runId, 1, 'sealed');
		assert.equal(await store.cachedResult(runId, 1), 'sealed');
		const ttl = await redis.ttl(resultKey(runId, 1));
		assert.ok(ttl > 604_700 && ttl <= 604_800);
	});

	test('stream round trip: processes once, republishes duplicates, drops undecryptable and acknowledges everything', async () => {
		const calls: ExportRequest[] = [];
		const success: ExportSuccess = {
			format: 'BANESCO_TXT',
			fileName: 'V0.txt',
			period: { from: '2026-11-24', to: '2026-11-27' },
			movements: [],
			rawText: ''
		};
		const handler = new ProcessJob({
			exporter: {
				execute: async (request) => {
					calls.push(request);
					if (request.credentials.username === 'rejected') {
						throw new SyncError('LOGIN_REJECTED', 'The bank rejected the login', 'alert text');
					}
					return success;
				}
			},
			cipher,
			store: new RedisRunStore(redis),
			publisher: new RedisResultPublisher(redis, results),
			log: () => undefined,
			processingTtlSec: 270
		});
		const consumer = new StreamConsumer({
			redis: createRedisClient(url as string, () => undefined),
			handler,
			maxJobs: 2,
			consumerName: 'test-1',
			reclaimIdleMs: 60_000,
			log: () => undefined,
			stream: jobs,
			blockMs: 200
		});

		const job = (username: string) => ({
			bank: 'banesco',
			credentials: { username, password: 'pw', securityAnswers: [] },
			accountSuffix: '4508',
			from: '2026-11-24',
			to: '2026-11-27'
		});
		const publish = (runId: string, attempt: number, body: unknown, key = cipher) =>
			redis.xAdd(jobs, '*', {
				v: '1',
				runId,
				attempt: String(attempt),
				payload: key.encrypt(JSON.stringify(body), `job:${runId}:${attempt}`)
			});
		const readResults = async () =>
			((await redis.xRange(results, '-', '+')) ?? []).map((entry) => {
				const { runId, attempt, payload } = entry.message;
				return { runId, attempt, body: JSON.parse(cipher.decrypt(payload, `result:${runId}:${attempt}`)) };
			});

		await consumer.start();
		try {
			assert.equal(await consumer.healthy(), true);
			const runA = randomUUID();
			const runB = randomUUID();
			cleanup.push(runKey(runA, 1), resultKey(runA, 1), runKey(runB, 1), resultKey(runB, 1));
			await publish(runA, 1, job('user01'));
			await until(async () => (await readResults()).length === 1, 'first result');
			// Duplicate delivery of the same job, then an authentic failure and a foreign-key message.
			await publish(runA, 1, job('user01'));
			await publish(runB, 1, job('rejected'));
			await publish(randomUUID(), 1, job('user01'), new AesGcmCipher(randomBytes(32)));
			await until(async () => (await readResults()).length === 3, 'republish and failure');

			const out = await readResults();
			assert.deepEqual(out.map((entry) => entry.runId).sort(), [runA, runA, runB].sort());
			assert.deepEqual(out.filter((entry) => entry.runId === runA).map((entry) => entry.body.status), ['succeeded', 'succeeded']);
			assert.deepEqual(out.find((entry) => entry.runId === runB)?.body, {
				status: 'failed',
				error: { code: 'LOGIN_REJECTED', message: 'The bank rejected the login', detail: 'alert text' }
			});
			assert.equal(calls.length, 2, 'the duplicate and the undecryptable job never reached the gateway');
			// Everything was acknowledged: nothing pending for the group.
			await until(async () => {
				const pending = await redis.xPending(jobs, 'bank-sync');
				return pending.pending === 0;
			}, 'all jobs acknowledged');
		} finally {
			await consumer.stop(1_000);
		}
	});

	test('a pending entry whose consumer died is reclaimed and answered', async () => {
		const stream = `bank-sync:test:jobs:${randomUUID()}`;
		const out = `bank-sync:test:results:${randomUUID()}`;
		cleanup.push(stream, out);
		const runId = randomUUID();
		cleanup.push(runKey(runId, 1), resultKey(runId, 1));
		await redis.xGroupCreate(stream, 'bank-sync', '0', { MKSTREAM: true });
		await redis.xAdd(stream, '*', {
			v: '1',
			runId,
			attempt: '1',
			payload: cipher.encrypt(
				JSON.stringify({
					bank: 'banesco',
					credentials: { username: 'u', password: 'p', securityAnswers: [] },
					accountSuffix: '4508',
					from: '2026-11-24',
					to: '2026-11-27'
				}),
				`job:${runId}:1`
			)
		});
		// A dead consumer read it and never acknowledged.
		await redis.xReadGroup('bank-sync', 'dead-1', { key: stream, id: '>' }, { COUNT: 1 });
		await sleep(150);
		const consumer = new StreamConsumer({
			redis: createRedisClient(url as string, () => undefined),
			handler: new ProcessJob({
				exporter: {
					execute: async () => ({ format: 'F', fileName: 'f', period: { from: 'a', to: 'b' }, movements: [], rawText: '' })
				},
				cipher,
				store: new RedisRunStore(redis),
				publisher: new RedisResultPublisher(redis, out),
				log: () => undefined,
				processingTtlSec: 270
			}),
			maxJobs: 1,
			consumerName: 'test-2',
			reclaimIdleMs: 100,
			log: () => undefined,
			stream,
			blockMs: 100,
			reclaimEveryMs: 50
		});
		await consumer.start();
		try {
			await until(async () => (await redis.xLen(out)) === 1, 'reclaimed result');
			await until(async () => (await redis.xPending(stream, 'bank-sync')).pending === 0, 'acknowledgement');
		} finally {
			await consumer.stop(1_000);
		}
	});
	test('a job whose consumer died with its claim alive is deferred, then run by the next reclaim once the marker is gone', async () => {
		const stream = `bank-sync:test:jobs:${randomUUID()}`;
		const out = `bank-sync:test:results:${randomUUID()}`;
		const runId = randomUUID();
		cleanup.push(stream, out, runKey(runId, 1), resultKey(runId, 1));
		await redis.xGroupCreate(stream, 'bank-sync', '0', { MKSTREAM: true });
		await redis.xAdd(stream, '*', {
			v: '1',
			runId,
			attempt: '1',
			payload: cipher.encrypt(
				JSON.stringify({
					bank: 'banesco',
					credentials: { username: 'u', password: 'p', securityAnswers: [] },
					accountSuffix: '4508',
					from: '2026-11-24',
					to: '2026-11-27'
				}),
				`job:${runId}:1`
			)
		});
		// The dead consumer read the job and left its claim marker behind.
		await redis.xReadGroup('bank-sync', 'dead-1', { key: stream, id: '>' }, { COUNT: 1 });
		const store = new RedisRunStore(redis);
		assert.equal(await store.claim(runId, 1, 270), true);
		let runs = 0;
		const logs: string[] = [];
		const consumer = new StreamConsumer({
			redis: createRedisClient(url as string, () => undefined),
			handler: new ProcessJob({
				exporter: {
					execute: async () => {
						runs++;
						return { format: 'F', fileName: 'f', period: { from: 'a', to: 'b' }, movements: [], rawText: '' };
					}
				},
				cipher,
				store,
				publisher: new RedisResultPublisher(redis, out),
				log: () => undefined,
				processingTtlSec: 270
			}),
			maxJobs: 1,
			consumerName: 'test-3',
			reclaimIdleMs: 100,
			maxDeliveries: 100,
			log: (message) => logs.push(message),
			stream,
			blockMs: 100,
			reclaimEveryMs: 50
		});
		await sleep(150);
		await consumer.start();
		try {
			await until(async () => logs.some((line) => line.includes('deferred')), 'deferral');
			assert.equal(runs, 0);
			assert.equal(await redis.xLen(out), 0);
			assert.equal((await redis.xPending(stream, 'bank-sync')).pending, 1, 'not acknowledged');
			await redis.del(runKey(runId, 1)); // the dead owner's marker reached its TTL
			await until(async () => (await redis.xLen(out)) === 1, 'result after the marker expired');
			await until(async () => (await redis.xPending(stream, 'bank-sync')).pending === 0, 'acknowledgement');
			assert.equal(runs, 1);
		} finally {
			await consumer.stop(1_000);
		}
	});

	test('with maxDeliveries 3 an entry that keeps failing is handled three times and dead-lettered on the fourth delivery', async () => {
		const stream = `bank-sync:test:jobs:${randomUUID()}`;
		const dead = `bank-sync:test:dead:${randomUUID()}`;
		cleanup.push(stream, dead);
		await redis.xGroupCreate(stream, 'bank-sync', '0', { MKSTREAM: true });
		const id = await redis.xAdd(stream, '*', { v: '1', runId: randomUUID(), attempt: '1', payload: 'SEALED' });
		let handled = 0;
		const logs: string[] = [];
		const consumer = new StreamConsumer({
			redis: createRedisClient(url as string, () => undefined),
			handler: {
				handle: async () => {
					handled++;
					throw new Error('redis down');
				}
			},
			maxJobs: 1,
			consumerName: 'test-4',
			reclaimIdleMs: 50,
			maxDeliveries: 3,
			deadLetterStream: dead,
			log: (message) => logs.push(message),
			stream,
			blockMs: 50,
			reclaimEveryMs: 20
		});
		await consumer.start();
		try {
			await until(async () => (await redis.xLen(dead)) === 1, 'dead-letter');
			await until(async () => (await redis.xPending(stream, 'bank-sync')).pending === 0, 'original acknowledged');
			assert.equal(handled, 3);
			const entry = (await redis.xRange(dead, '-', '+'))![0];
			assert.equal(entry.message.deliveries, '4');
			assert.equal(entry.message.originalId, id);
			assert.equal(entry.message.payload, 'SEALED');
			assert.ok(logs.every((line) => !line.includes('SEALED')));
		} finally {
			await consumer.stop(1_000);
		}
	});
});
