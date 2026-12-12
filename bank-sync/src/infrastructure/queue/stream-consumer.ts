// Driving adapter: reads jobs from the Redis stream (contract C1) and hands
// each to ProcessJob. A message is acknowledged only when its result is
// durable (or it can never be processed), so a crash or an outage leaves it
// pending and XAUTOCLAIM hands it to a live consumer later.

import { jitter } from '../../application/jitter.ts';
import type { JobMessage, ProcessJob } from '../../application/process-job.ts';
import type { RedisClient } from './redis-client.ts';

export const JOBS_STREAM = 'bank-sync:jobs';
export const JOBS_GROUP = 'bank-sync';
/** Entries delivered more often than the cap are moved here (the original is acknowledged). */
export const DEAD_LETTER_STREAM = 'bank-sync:jobs:dead';
const DEAD_LETTER_MAXLEN = 1_000;
export const DEFAULT_MAX_DELIVERIES = 5;

const BLOCK_MS = 5_000;
const RECLAIM_EVERY_MS = 30_000;
const MAX_BACKOFF_MS = 30_000;
/** The loop beats at least every BLOCK_MS; past this it is considered stuck. */
const STALE_AFTER_MS = 30_000;

export interface StreamConsumerOptions {
	/** Commands (ack, claim, ping); the blocking read gets its own connection. */
	redis: RedisClient;
	handler: Pick<ProcessJob, 'handle'>;
	/** Concurrent jobs: one per browser slot. */
	maxJobs: number;
	consumerName: string;
	/** Pending entries idle longer than this are taken over (export timeout + 60 s). */
	reclaimIdleMs: number;
	log: (message: string) => void;
	stream?: string;
	group?: string;
	blockMs?: number;
	reclaimEveryMs?: number;
	/** A pending entry delivered more than this many times is dead-lettered instead of reclaimed again. */
	maxDeliveries?: number;
	deadLetterStream?: string;
	/** Test seams for the loop backoff. */
	random?: () => number;
	sleep?: (ms: number) => Promise<void>;
}

const errorName = (error: unknown): string => (error instanceof Error ? error.name : typeof error);
const errorText = (error: unknown): string => (error instanceof Error ? error.message : '');
const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

export class StreamConsumer {
	readonly #o: StreamConsumerOptions;
	readonly #stream: string;
	readonly #group: string;
	readonly #sleep: (ms: number) => Promise<void>;
	readonly #running = new Set<Promise<void>>();
	#reader?: RedisClient;
	#loop?: Promise<void>;
	#stopping = false;
	#beat = 0;

	constructor(options: StreamConsumerOptions) {
		this.#o = options;
		this.#stream = options.stream ?? JOBS_STREAM;
		this.#group = options.group ?? JOBS_GROUP;
		this.#sleep = options.sleep ?? sleep;
	}

	/** Connects the clients and starts the loop; resolves once reading has begun. */
	async start(): Promise<void> {
		const { redis } = this.#o;
		if (!redis.isOpen) {
			await redis.connect();
		}
		this.#reader = redis.duplicate();
		this.#reader.on('error', (error: unknown) => this.#o.log(`redis error: ${errorName(error)}`));
		await this.#reader.connect();
		this.#beat = Date.now();
		this.#loop = this.#run();
	}

	/** Redis answers and the loop is making progress. */
	async healthy(): Promise<boolean> {
		if (this.#stopping || !this.#loop || Date.now() - this.#beat > STALE_AFTER_MS) {
			return false;
		}
		try {
			return (await Promise.race([this.#o.redis.ping(), sleep(2_000).then(() => 'timeout')])) === 'PONG';
		} catch {
			return false;
		}
	}

	/** Stops reading and waits up to `graceMs` for the running jobs. */
	async stop(graceMs: number): Promise<void> {
		this.#stopping = true;
		// Destroying the reader interrupts the blocking read without taking new jobs.
		this.#reader?.destroy();
		await Promise.race([Promise.allSettled([...this.#running, this.#loop]), sleep(graceMs)]);
		if (this.#o.redis.isOpen) {
			this.#o.redis.destroy();
		}
	}

	async #ensureGroup(): Promise<void> {
		try {
			await this.#o.redis.xGroupCreate(this.#stream, this.#group, '0', { MKSTREAM: true });
		} catch (error) {
			if (!errorText(error).includes('BUSYGROUP')) {
				throw error;
			}
		}
	}

	async #run(): Promise<void> {
		let backoff = 500;
		let groupReady = false;
		let lastReclaim = 0;
		while (!this.#stopping) {
			this.#beat = Date.now();
			try {
				if (!groupReady) {
					await this.#ensureGroup();
					groupReady = true;
				}
				const free = this.#o.maxJobs - this.#running.size;
				if (free <= 0) {
					await Promise.race([...this.#running, sleep(1_000)]);
					backoff = 500;
					continue;
				}
				if (Date.now() - lastReclaim >= (this.#o.reclaimEveryMs ?? RECLAIM_EVERY_MS)) {
					lastReclaim = Date.now();
					const reclaimed = await this.#reclaim(free);
					if (reclaimed > 0) {
						continue;
					}
				}
				const reply = await this.#reader!.xReadGroup(
					this.#group,
					this.#o.consumerName,
					{ key: this.#stream, id: '>' },
					{ COUNT: free, BLOCK: this.#o.blockMs ?? BLOCK_MS }
				);
				for (const stream of reply ?? []) {
					for (const entry of stream.messages) {
						this.#dispatch(entry.id, entry.message);
					}
				}
				backoff = 500;
			} catch (error) {
				if (this.#stopping) {
					return;
				}
				if (errorText(error).includes('NOGROUP')) {
					groupReady = false;
				}
				this.#o.log(`consumer loop error (${errorName(error)}); retrying in ${backoff} ms`);
				await this.#sleep(jitter(backoff, this.#o.random));
				backoff = Math.min(backoff * 2, MAX_BACKOFF_MS);
			}
		}
	}

	/** Takes over entries whose consumer died; returns how many were dispatched. */
	async #reclaim(free: number): Promise<number> {
		const claimed = await this.#o.redis.xAutoClaim(
			this.#stream,
			this.#group,
			this.#o.consumerName,
			this.#o.reclaimIdleMs,
			'0-0',
			{ COUNT: free }
		);
		let count = 0;
		for (const entry of claimed.messages) {
			if (entry) {
				if (await this.#deadLetterIfExhausted(entry.id, entry.message)) {
					continue;
				}
				this.#dispatch(entry.id, entry.message);
				count++;
			}
		}
		if (count > 0) {
			this.#o.log(`reclaimed ${count} stale job(s)`);
		}
		return count;
	}

	/**
	 * A poison message must not be reclaimed forever. XAUTOCLAIM counts each
	 * delivery; past the cap the entry is copied to the dead-letter stream and
	 * acknowledged. The log line names the entry id and the count, never the payload.
	 */
	async #deadLetterIfExhausted(id: string, fields: Record<string, string>): Promise<boolean> {
		const max = this.#o.maxDeliveries ?? DEFAULT_MAX_DELIVERIES;
		let deliveries: number;
		try {
			const [pending] = await this.#o.redis.xPendingRange(this.#stream, this.#group, id, id, 1);
			deliveries = pending?.deliveriesCounter ?? 0;
		} catch (error) {
			this.#o.log(`could not read the delivery count of ${id} (${errorName(error)})`);
			return false;
		}
		if (deliveries <= max) {
			return false;
		}
		try {
			await this.#o.redis.xAdd(
				this.#o.deadLetterStream ?? DEAD_LETTER_STREAM,
				'*',
				{ ...fields, deliveries: String(deliveries), originalId: id },
				{ TRIM: { strategy: 'MAXLEN', strategyModifier: '~', threshold: DEAD_LETTER_MAXLEN } }
			);
			await this.#o.redis.xAck(this.#stream, this.#group, id);
		} catch (error) {
			// Not moved: stay pending and try again at the next reclaim.
			this.#o.log(`could not dead-letter ${id} (${errorName(error)})`);
			return true;
		}
		this.#o.log(`dead-letter: entry ${id} (run ${fields.runId ?? '?'}) moved after ${deliveries} deliveries`);
		return true;
	}

	#dispatch(id: string, fields: Record<string, string>): void {
		const message: JobMessage = { v: fields.v, runId: fields.runId, attempt: fields.attempt, payload: fields.payload };
		const task: Promise<void> = this.#process(id, message).finally(() => this.#running.delete(task));
		this.#running.add(task);
	}

	async #process(id: string, message: JobMessage): Promise<void> {
		try {
			if ((await this.#o.handler.handle(message)) === 'deferred') {
				// No result and not run here (claimed by someone else, or shutting down):
				// acknowledging would lose the job. A later reclaim picks it up.
				this.#o.log(`job ${message.runId ?? '?'} deferred, left pending`);
				return;
			}
		} catch (error) {
			// The result is not durable: leave the entry pending for XAUTOCLAIM.
			this.#o.log(`job ${message.runId ?? '?'} not acknowledged (${errorName(error)})`);
			return;
		}
		try {
			await this.#o.redis.xAck(this.#stream, this.#group, id);
		} catch (error) {
			// Worst case the job is delivered again and answered from the cached result.
			this.#o.log(`could not acknowledge ${id} (${errorName(error)})`);
		}
	}
}
