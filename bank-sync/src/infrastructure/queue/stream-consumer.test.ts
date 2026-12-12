import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { JobMessage, JobOutcome } from '../../application/process-job.ts';
import type { RedisClient } from './redis-client.ts';
import { StreamConsumer } from './stream-consumer.ts';

type Fields = Record<string, string>;
const entry = (id: string, fields: Fields = {}) => ({ id, message: { v: '1', runId: 'run', attempt: '1', payload: 'SEALED-PAYLOAD', ...fields } });

/** Just the commands the consumer uses; reads and reclaims are scripted. */
class FakeRedis {
	isOpen = true;
	acked: string[] = [];
	added: { stream: string; fields: Fields }[] = [];
	fresh: ReturnType<typeof entry>[][] = [];
	reclaims: ReturnType<typeof entry>[][] = [];
	deliveries = new Map<string, number>();
	failReads = 0;
	async connect(): Promise<void> {}
	duplicate(): FakeRedis {
		return this;
	}
	on(): void {}
	destroy(): void {
		this.isOpen = false;
	}
	async ping(): Promise<string> {
		return 'PONG';
	}
	async xGroupCreate(): Promise<void> {}
	async xReadGroup() {
		if (!this.isOpen) throw new Error('closed');
		if (this.failReads > 0) {
			this.failReads--;
			throw new Error('boom');
		}
		await new Promise((resolve) => setTimeout(resolve, 2));
		const batch = this.fresh.shift();
		return batch ? [{ name: 'jobs', messages: batch }] : null;
	}
	async xAutoClaim() {
		return { nextId: '0-0', messages: this.reclaims.shift() ?? [], deletedMessages: [] };
	}
	async xPendingRange(_stream: string, _group: string, id: string) {
		return [{ id, consumer: 'me', millisecondsSinceLastDelivery: 1, deliveriesCounter: this.deliveries.get(id) ?? 1 }];
	}
	async xAck(_stream: string, _group: string, id: string): Promise<number> {
		this.acked.push(id);
		return 1;
	}
	async xAdd(stream: string, _id: string, fields: Fields): Promise<string> {
		this.added.push({ stream, fields });
		return '1-0';
	}
}

async function until(condition: () => boolean): Promise<void> {
	for (let i = 0; i < 500 && !condition(); i++) {
		await new Promise((resolve) => setTimeout(resolve, 2));
	}
	assert.ok(condition(), 'condition not reached');
}

function build(redis: FakeRedis, outcome: JobOutcome | (() => never), extra: Partial<ConstructorParameters<typeof StreamConsumer>[0]> = {}) {
	const handled: JobMessage[] = [];
	const logs: string[] = [];
	const consumer = new StreamConsumer({
		redis: redis as unknown as RedisClient,
		handler: {
			handle: async (message) => {
				handled.push(message);
				return typeof outcome === 'function' ? outcome() : outcome;
			}
		},
		maxJobs: 2,
		consumerName: 'me',
		reclaimIdleMs: 1,
		reclaimEveryMs: 0,
		blockMs: 1,
		maxDeliveries: 5,
		log: (message) => logs.push(message),
		...extra
	});
	return { consumer, handled, logs };
}

test('a processed, republished or dropped job is acknowledged', async () => {
	for (const outcome of ['processed', 'republished', 'dropped'] as const) {
		const redis = new FakeRedis();
		redis.fresh.push([entry('1-0')]);
		const { consumer } = build(redis, outcome);
		await consumer.start();
		await until(() => redis.acked.length === 1);
		assert.deepEqual(redis.acked, ['1-0']);
		await consumer.stop(100);
	}
});

test('a deferred job is never acknowledged, so a later reclaim can run it', async () => {
	const redis = new FakeRedis();
	redis.fresh.push([entry('1-0')]);
	const { consumer, handled } = build(redis, 'deferred');
	await consumer.start();
	await until(() => handled.length === 1);
	await new Promise((resolve) => setTimeout(resolve, 20));
	assert.deepEqual(redis.acked, []);
	await consumer.stop(100);
});

test('a job that throws stays pending', async () => {
	const redis = new FakeRedis();
	redis.fresh.push([entry('1-0')]);
	const { consumer, handled } = build(redis, () => {
		throw new Error('redis down');
	});
	await consumer.start();
	await until(() => handled.length === 1);
	await new Promise((resolve) => setTimeout(resolve, 20));
	assert.deepEqual(redis.acked, []);
	await consumer.stop(100);
});

test('a reclaimed entry past the delivery cap is dead-lettered and acknowledged, never handled, and the log carries no payload', async () => {
	const redis = new FakeRedis();
	redis.reclaims.push([entry('7-0'), entry('8-0')]);
	redis.deliveries.set('7-0', 6);
	redis.deliveries.set('8-0', 5);
	const { consumer, handled, logs } = build(redis, 'processed');
	await consumer.start();
	await until(() => redis.acked.length === 2);
	assert.deepEqual(handled.map((message) => message.attempt), ['1'], 'only the entry within the cap ran');
	assert.equal(redis.added.length, 1);
	assert.equal(redis.added[0].stream, 'bank-sync:jobs:dead');
	assert.equal(redis.added[0].fields.runId, 'run');
	assert.equal(redis.added[0].fields.payload, 'SEALED-PAYLOAD');
	assert.equal(redis.added[0].fields.deliveries, '6');
	assert.ok(redis.acked.includes('7-0'));
	assert.ok(logs.some((line) => line.includes('dead-letter')));
	for (const line of logs) {
		assert.ok(!line.includes('SEALED-PAYLOAD'));
	}
	await consumer.stop(100);
});

test('a loop error backs off with jitter', async () => {
	const redis = new FakeRedis();
	redis.failReads = 2;
	const sleeps: number[] = [];
	const { consumer } = build(redis, 'processed', {
		random: () => 0,
		sleep: async (ms) => void sleeps.push(ms)
	});
	await consumer.start();
	await until(() => sleeps.length >= 2);
	assert.deepEqual(sleeps.slice(0, 2), [250, 500]);
	await consumer.stop(100);
});
