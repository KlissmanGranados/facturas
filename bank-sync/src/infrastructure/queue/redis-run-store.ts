// Contract C4: idempotency keys, a cache of results and the result stream.

import type { ResultMessage, ResultPublisher, RunStore } from '../../application/process-job.ts';
import type { RedisClient } from './redis-client.ts';

export const RESULTS_STREAM = 'bank-sync:results';
export const RESULT_TTL_SEC = 604_800;
export const STREAM_MAXLEN = 10_000;

export const runKey = (runId: string, attempt: number): string => `bank-sync:run:${runId}:${attempt}`;
export const resultKey = (runId: string, attempt: number): string => `bank-sync:result:${runId}:${attempt}`;

export class RedisRunStore implements RunStore {
	readonly #redis: RedisClient;

	constructor(redis: RedisClient) {
		this.#redis = redis;
	}

	async claim(runId: string, attempt: number, ttlSec: number): Promise<boolean> {
		const reply = await this.#redis.set(runKey(runId, attempt), 'processing', {
			condition: 'NX',
			expiration: { type: 'EX', value: ttlSec }
		});
		return reply === 'OK';
	}

	async release(runId: string, attempt: number): Promise<void> {
		await this.#redis.del(runKey(runId, attempt));
	}

	async cachedResult(runId: string, attempt: number): Promise<string | undefined> {
		return (await this.#redis.get(resultKey(runId, attempt))) ?? undefined;
	}

	async cacheResult(runId: string, attempt: number, payload: string): Promise<void> {
		await this.#redis.set(resultKey(runId, attempt), payload, { expiration: { type: 'EX', value: RESULT_TTL_SEC } });
	}
}

export class RedisResultPublisher implements ResultPublisher {
	readonly #redis: RedisClient;
	readonly #stream: string;

	constructor(redis: RedisClient, stream: string = RESULTS_STREAM) {
		this.#redis = redis;
		this.#stream = stream;
	}

	async publish(message: ResultMessage): Promise<void> {
		await this.#redis.xAdd(
			this.#stream,
			'*',
			{ v: message.v, runId: message.runId, attempt: message.attempt, payload: message.payload },
			{ TRIM: { strategy: 'MAXLEN', strategyModifier: '~', threshold: STREAM_MAXLEN } }
		);
	}
}
