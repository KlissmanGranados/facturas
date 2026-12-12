import { SyncError, type SyncErrorCode } from '../domain/errors.ts';
import { parseJobRequest, type ExportRequest } from '../domain/export-request.ts';
import type { ExportSuccess } from '../domain/statement.ts';
import type { ExportMovements } from './export-movements.ts';
import { jitter } from './jitter.ts';
import type { PayloadCipher } from './ports.ts';

/** Fields of a job message (contract C2); anything may be missing on a bad message. */
export interface JobMessage {
	v?: string;
	runId?: string;
	attempt?: string;
	payload?: string;
}

export interface ResultMessage {
	v: '1';
	runId: string;
	attempt: string;
	/** Encrypted result (contract C2, AAD `result:{runId}:{attempt}`). */
	payload: string;
}

/** Contract C4 idempotency keys. */
export interface RunStore {
	/** `SET bank-sync:run:{runId}:{attempt} processing NX EX ttl`; false when already set. */
	claim(runId: string, attempt: number, ttlSec: number): Promise<boolean>;
	cachedResult(runId: string, attempt: number): Promise<string | undefined>;
	/** `SET bank-sync:result:{runId}:{attempt} <payload> EX 604800`. */
	cacheResult(runId: string, attempt: number, payload: string): Promise<void>;
	/** Deletes the claim marker this consumer set, so a later delivery may run the job at once. */
	release(runId: string, attempt: number): Promise<void>;
}

export interface ResultPublisher {
	publish(message: ResultMessage): Promise<void>;
}

export interface RetryPolicy {
	attempts: number;
	/** Base delay, doubled after every failure and capped at 8 s. */
	delayMs: number;
}

export interface ProcessJobOptions {
	exporter: Pick<ExportMovements, 'execute'>;
	cipher: PayloadCipher;
	store: RunStore;
	publisher: ResultPublisher;
	/** Never receives credentials, payloads or statement text. */
	log: (message: string) => void;
	/** Lifetime of the "processing" marker: export timeout + 120 s. */
	processingTtlSec: number;
	retry?: RetryPolicy;
	/** Aborts when the process is shutting down: running exports close their browser (no bank logout) and the job stays pending. */
	shutdown?: AbortSignal;
	/** Test seams for the retry delay. */
	random?: () => number;
	sleep?: (ms: number) => Promise<void>;
}

/**
 * - processed: the job ran and its result is cached and published;
 * - republished: a duplicate delivery; the cached result was published again;
 * - deferred: the job has no result yet and was not run by this call (another
 *   consumer holds its claim, or the process is shutting down); nothing was
 *   done and the caller must NOT acknowledge, so a later reclaim, once the
 *   claim expired, runs it;
 * - dropped: invalid or undecryptable message; nothing was done.
 * Every outcome but `deferred` means the caller may acknowledge the message.
 * When Redis stays unreachable `handle` throws and the message must stay pending.
 */
export type JobOutcome = 'processed' | 'republished' | 'deferred' | 'dropped';

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const ATTEMPT = /^[1-9]\d{0,8}$/;
const MAX_DELAY_MS = 8_000;
const DEFAULT_RETRY: RetryPolicy = { attempts: 8, delayMs: 250 };

function failure(error: unknown, log: (message: string) => void): Record<string, unknown> {
	if (error instanceof SyncError) {
		return { status: 'failed', error: { code: error.code, message: error.message, detail: error.detail } };
	}
	// Unknown failures may carry internals (even typed text): log only the class.
	log(`unexpected error: ${error instanceof Error ? error.name : typeof error}`);
	const code: SyncErrorCode = 'EXPORT_FAILED';
	return { status: 'failed', error: { code, message: 'Unexpected failure while exporting' } };
}

/**
 * Use case: handle one job message end to end with the idempotency of
 * contract C4. It is transport-agnostic; a queue adapter feeds it.
 */
export class ProcessJob {
	readonly #options: ProcessJobOptions;

	constructor(options: ProcessJobOptions) {
		this.#options = options;
	}

	async handle(message: JobMessage): Promise<JobOutcome> {
		const { cipher, store, log } = this.#options;
		const { runId, payload } = message;
		if (message.v !== '1' || runId === undefined || !UUID.test(runId) || payload === undefined || !ATTEMPT.test(message.attempt ?? '')) {
			log('dropped a malformed job message');
			return 'dropped';
		}
		const attemptText = message.attempt as string;
		const attempt = Number(attemptText);
		let plaintext: string;
		try {
			plaintext = cipher.decrypt(payload, `job:${runId}:${attemptText}`);
		} catch {
			log(`dropped an undecryptable job message (run ${runId}, attempt ${attemptText})`);
			return 'dropped';
		}

		if (this.#options.shutdown?.aborted) {
			return 'deferred';
		}
		const claimed = await this.#retry(() => store.claim(runId, attempt, this.#options.processingTtlSec));
		if (!claimed) {
			const cached = await this.#retry(() => store.cachedResult(runId, attempt));
			if (cached === undefined) {
				// A redelivery only arrives after the entry sat idle, so the claim may belong to a
				// dead consumer: acknowledging would lose the job. Leave it pending; once the
				// claim expires a later reclaim runs it.
				log(`job ${runId}/${attemptText} is claimed by another consumer: left pending`);
				return 'deferred';
			}
			await this.#retry(() => this.#options.publisher.publish({ v: '1', runId, attempt: attemptText, payload: cached }));
			log(`job ${runId}/${attemptText} was already done: result republished`);
			return 'republished';
		}

		const result = await this.#run(plaintext, runId);
		if (this.#options.shutdown?.aborted && result.status === 'failed' && this.#cancelled(result)) {
			// Interrupted by the shutdown, not a verdict on the account: free the marker and leave the job pending.
			await this.#retry(() => store.release(runId, attempt)).catch(() => undefined);
			log(`job ${runId}/${attemptText} interrupted by shutdown: left pending`);
			return 'deferred';
		}
		const encrypted = cipher.encrypt(JSON.stringify(result), `result:${runId}:${attemptText}`);
		await this.#retry(() => store.cacheResult(runId, attempt, encrypted));
		await this.#retry(() => this.#options.publisher.publish({ v: '1', runId, attempt: attemptText, payload: encrypted }));
		log(`job ${runId}/${attemptText} ${result.status}`);
		return 'processed';
	}

	async #run(plaintext: string, runId: string): Promise<Record<string, unknown>> {
		const { exporter, log } = this.#options;
		let request: ExportRequest;
		try {
			request = parseJobRequest(JSON.parse(plaintext));
		} catch (error) {
			return failure(error instanceof SyncError ? error : new SyncError('INVALID_INPUT', 'The job is not valid JSON'), log);
		}
		try {
			const success: ExportSuccess = await exporter.execute(request, this.#options.shutdown, runId);
			return { status: 'succeeded', ...success };
		} catch (error) {
			return failure(error, log);
		}
	}

	/** The use case reports an abort as TIMEOUT; during shutdown that is the interruption itself. */
	#cancelled(result: Record<string, unknown>): boolean {
		return (result.error as { code?: string } | undefined)?.code === 'TIMEOUT';
	}

	async #retry<T>(step: () => Promise<T>): Promise<T> {
		const { attempts, delayMs } = this.#options.retry ?? DEFAULT_RETRY;
		const sleep = this.#options.sleep ?? ((ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms)));
		for (let tried = 1; ; tried++) {
			try {
				return await step();
			} catch (error) {
				if (tried >= attempts) {
					throw error;
				}
				await sleep(jitter(Math.min(delayMs * 2 ** (tried - 1), MAX_DELAY_MS), this.#options.random));
			}
		}
	}
}
