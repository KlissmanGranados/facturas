import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { test } from 'node:test';

import { AesGcmCipher } from '../infrastructure/crypto/aes-gcm-cipher.ts';
import { SyncError } from '../domain/errors.ts';
import type { ExportRequest } from '../domain/export-request.ts';
import type { ExportSuccess } from '../domain/statement.ts';
import { ProcessJob, type JobMessage, type ResultMessage, type ResultPublisher, type RunStore } from './process-job.ts';

const RUN = '3f2a6c1e-8b1d-4a52-9a3e-0c5d7e9f1a2b';
const cipher = new AesGcmCipher(randomBytes(32));

const jobBody = {
	bank: 'banesco',
	credentials: {
		username: 'user01',
		password: 'pa55word-secret',
		securityAnswers: [{ question: 'heroe de su infancia', answer: 'answer-secret' }]
	},
	accountSuffix: '4508',
	from: '2026-11-24',
	to: '2026-11-27'
};

const success: ExportSuccess = {
	format: 'BANESCO_TXT',
	fileName: 'V0.txt',
	period: { from: '2026-11-24', to: '2026-11-27' },
	movements: [
		{ bookedOn: '2026-11-27', reference: '33116001069', description: 'COMPRA POS', amountCents: -2332990, balanceCents: 183053, rawLine: 'raw' }
	],
	rawText: 'raw'
};

function jobMessage(body: unknown = jobBody, runId = RUN, attempt = '1'): JobMessage {
	return { v: '1', runId, attempt, payload: cipher.encrypt(JSON.stringify(body), `job:${runId}:${attempt}`) };
}

class FakeStore implements RunStore {
	claims = new Set<string>();
	results = new Map<string, string>();
	failNext: string | undefined;
	released: string[] = [];
	async release(runId: string, attempt: number): Promise<void> {
		this.claims.delete(`${runId}:${attempt}`);
		this.released.push(`${runId}:${attempt}`);
	}
	async claim(runId: string, attempt: number): Promise<boolean> {
		this.#maybeFail('claim');
		const key = `${runId}:${attempt}`;
		if (this.claims.has(key)) return false;
		this.claims.add(key);
		return true;
	}
	async cachedResult(runId: string, attempt: number): Promise<string | undefined> {
		return this.results.get(`${runId}:${attempt}`);
	}
	async cacheResult(runId: string, attempt: number, payload: string): Promise<void> {
		this.#maybeFail('cache');
		this.results.set(`${runId}:${attempt}`, payload);
	}
	#maybeFail(step: string): void {
		if (this.failNext === step) {
			this.failNext = undefined;
			throw new Error('redis down');
		}
	}
}

class FakePublisher implements ResultPublisher {
	published: ResultMessage[] = [];
	async publish(message: ResultMessage): Promise<void> {
		this.published.push(message);
	}
}

function setup(
	execute: (request: ExportRequest, signal?: AbortSignal, owner?: string) => Promise<ExportSuccess>,
	extra: Partial<ConstructorParameters<typeof ProcessJob>[0]> = {}
) {
	const store = new FakeStore();
	const publisher = new FakePublisher();
	const logs: string[] = [];
	const calls: { request: ExportRequest; owner?: string }[] = [];
	const useCase = new ProcessJob({
		exporter: {
			execute: async (request, signal, owner) => {
				calls.push({ request, owner });
				return execute(request, signal, owner);
			}
		},
		cipher,
		store,
		publisher,
		log: (message) => logs.push(message),
		processingTtlSec: 270,
		retry: { attempts: 3, delayMs: 0 },
		...extra
	});
	return { useCase, store, publisher, logs, calls };
}

function decryptResult(message: ResultMessage): Record<string, unknown> {
	return JSON.parse(cipher.decrypt(message.payload, `result:${message.runId}:${message.attempt}`));
}

test('a valid job runs once, caches the encrypted result and publishes it', async () => {
	const { useCase, store, publisher, calls } = setup(async () => success);
	assert.equal(await useCase.handle(jobMessage()), 'processed');
	assert.equal(calls.length, 1);
	assert.equal(calls[0].owner, RUN);
	assert.equal(calls[0].request.bank, 'banesco');
	assert.equal(calls[0].request.credentials.username, 'user01');
	assert.equal(calls[0].request.accountSuffix, '4508');
	assert.equal(publisher.published.length, 1);
	assert.deepEqual(publisher.published[0], { v: '1', runId: RUN, attempt: '1', payload: store.results.get(`${RUN}:1`) });
	assert.deepEqual(decryptResult(publisher.published[0]), { status: 'succeeded', ...success });
});

test('a duplicate delivery never calls the gateway again and republishes the cached result', async () => {
	const { useCase, publisher, calls } = setup(async () => success);
	await useCase.handle(jobMessage());
	assert.equal(await useCase.handle(jobMessage()), 'republished');
	assert.equal(calls.length, 1);
	assert.equal(publisher.published.length, 2);
	assert.equal(publisher.published[1].payload, publisher.published[0].payload);
});

test('a redelivery whose claim is alive and has no result is deferred: no work, no output, never acknowledged', async () => {
	const { useCase, store, publisher, calls } = setup(async () => success);
	store.claims.add(`${RUN}:1`);
	assert.equal(await useCase.handle(jobMessage()), 'deferred');
	assert.equal(calls.length, 0);
	assert.equal(publisher.published.length, 0);
	assert.equal(store.results.size, 0);
	assert.ok(store.claims.has(`${RUN}:1`), 'the other owner keeps its marker');
});

test('a deferred job runs on the next redelivery once the stale marker has expired', async () => {
	const { useCase, store, publisher, calls } = setup(async () => success);
	store.claims.add(`${RUN}:1`);
	assert.equal(await useCase.handle(jobMessage()), 'deferred');
	store.claims.delete(`${RUN}:1`); // the dead owner's marker reached its TTL
	assert.equal(await useCase.handle(jobMessage()), 'processed');
	assert.equal(calls.length, 1);
	assert.equal(publisher.published.length, 1);
	assert.equal(store.results.size, 1);
});

test('a shutdown during the export unwinds it, publishes nothing, frees the marker and defers the job', async () => {
	const shutdown = new AbortController();
	let finished = false;
	const { useCase, store, publisher } = setup(
		(_request, signal) =>
			new Promise((_resolve, reject) => {
				signal!.addEventListener('abort', () => {
					finished = true; // the use case's finally blocks (logout, lock release) run here
					reject(new SyncError('TIMEOUT', 'Export cancelled by the caller'));
				});
				queueMicrotask(() => shutdown.abort());
			}),
		{ shutdown: shutdown.signal }
	);
	assert.equal(await useCase.handle(jobMessage()), 'deferred');
	assert.equal(finished, true);
	assert.equal(publisher.published.length, 0);
	assert.equal(store.results.size, 0);
	assert.deepEqual(store.released, [`${RUN}:1`]);
	assert.equal(store.claims.size, 0);
});

test('a shutdown abort where the exporter fails for another reason publishes the failure and keeps the claim marker', async () => {
	const shutdown = new AbortController();
	const { useCase, store, publisher } = setup(
		async () => {
			shutdown.abort();
			throw new SyncError('LOGIN_REJECTED', 'The bank rejected the login');
		},
		{ shutdown: shutdown.signal }
	);
	assert.equal(await useCase.handle(jobMessage()), 'processed');
	assert.equal(publisher.published.length, 1);
	assert.equal((decryptResult(publisher.published[0]).error as { code: string }).code, 'LOGIN_REJECTED');
	assert.deepEqual(store.released, []);
	assert.ok(store.claims.has(`${RUN}:1`));
});

test('a shutdown already in progress takes no new job', async () => {
	const shutdown = new AbortController();
	shutdown.abort();
	const { useCase, store, calls } = setup(async () => success, { shutdown: shutdown.signal });
	assert.equal(await useCase.handle(jobMessage()), 'deferred');
	assert.equal(calls.length, 0);
	assert.equal(store.claims.size, 0);
});

test('retry delays are jittered between half and the whole exponential delay', async () => {
	for (const [random, expected] of [[0, [50, 100]], [1, [100, 200]]] as const) {
		const sleeps: number[] = [];
		const { useCase, store } = setup(async () => success, {
			retry: { attempts: 3, delayMs: 100 },
			random: () => random,
			sleep: async (ms) => void sleeps.push(ms)
		});
		let failures = 2;
		const claim = store.claim.bind(store);
		store.claim = async (runId, attempt) => {
			if (failures-- > 0) throw new Error('redis down');
			return claim(runId, attempt);
		};
		assert.equal(await useCase.handle(jobMessage()), 'processed');
		assert.deepEqual(sleeps, expected);
	}
});

test('a new attempt of the same run is a new job', async () => {
	const { useCase, calls } = setup(async () => success);
	await useCase.handle(jobMessage(jobBody, RUN, '1'));
	await useCase.handle(jobMessage(jobBody, RUN, '2'));
	assert.equal(calls.length, 2);
});

test('undecryptable or malformed messages are dropped: nothing is claimed, run or published, and logs stay clean', async () => {
	const { useCase, store, publisher, calls, logs } = setup(async () => success);
	const good = jobMessage();
	const wrongAad: JobMessage = { ...good, attempt: '2' };
	const badBase64: JobMessage = { ...good, payload: '%%%' };
	const otherKey: JobMessage = {
		...good,
		payload: new AesGcmCipher(randomBytes(32)).encrypt(JSON.stringify(jobBody), `job:${RUN}:1`)
	};
	const unknownVersion: JobMessage = { ...good, v: '2' };
	const noRun: JobMessage = { ...good, runId: undefined };
	const badAttempt: JobMessage = { ...good, attempt: '0' };
	for (const message of [wrongAad, badBase64, otherKey, unknownVersion, noRun, badAttempt]) {
		assert.equal(await useCase.handle(message), 'dropped');
	}
	assert.equal(calls.length, 0);
	assert.equal(publisher.published.length, 0);
	assert.equal(store.claims.size, 0);
	assert.equal(logs.length, 6);
	for (const line of logs) {
		assert.ok(!line.includes(good.payload!));
		assert.ok(!line.includes('pa55word'));
	}
});

test('a bank failure becomes a failed result with code, message and detail', async () => {
	const { useCase, publisher } = setup(async () => {
		throw new SyncError('SECURITY_QUESTION_UNKNOWN', 'No stored answer', 'color favorito');
	});
	assert.equal(await useCase.handle(jobMessage()), 'processed');
	assert.deepEqual(decryptResult(publisher.published[0]), {
		status: 'failed',
		error: { code: 'SECURITY_QUESTION_UNKNOWN', message: 'No stored answer', detail: 'color favorito' }
	});
});

test('a failure without detail omits it; unexpected errors become EXPORT_FAILED without leaking their text', async () => {
	const none = setup(async () => {
		throw new SyncError('LOGIN_REJECTED', 'The bank rejected the login');
	});
	await none.useCase.handle(jobMessage());
	assert.deepEqual(decryptResult(none.publisher.published[0]), {
		status: 'failed',
		error: { code: 'LOGIN_REJECTED', message: 'The bank rejected the login' }
	});
	const boom = setup(async () => {
		throw new Error('secret internals pa55word');
	});
	await boom.useCase.handle(jobMessage());
	const error = (decryptResult(boom.publisher.published[0]).error ?? {}) as Record<string, string>;
	assert.equal(error.code, 'EXPORT_FAILED');
	assert.ok(!JSON.stringify(error).includes('pa55word'));
	assert.ok(boom.logs.every((line) => !line.includes('pa55word')));
});

test('an authentic job with an invalid body fails with INVALID_INPUT', async () => {
	const { useCase, publisher, calls } = setup(async () => success);
	await useCase.handle(jobMessage({ ...jobBody, accountSuffix: '12' }));
	await useCase.handle(jobMessage('not an object', RUN, '2'));
	assert.equal(calls.length, 0);
	for (const message of publisher.published) {
		assert.equal((decryptResult(message).error as { code: string }).code, 'INVALID_INPUT');
	}
	assert.equal(publisher.published.length, 2);
});

test('a lost cache write is retried; the job is never reported done until the result is durable', async () => {
	const { useCase, store, publisher, calls } = setup(async () => success);
	store.failNext = 'cache';
	assert.equal(await useCase.handle(jobMessage()), 'processed');
	assert.equal(calls.length, 1);
	assert.equal(store.results.size, 1);
	assert.equal(publisher.published.length, 1);
});

test('when Redis stays down handle throws so the caller does not acknowledge', async () => {
	const { useCase, store } = setup(async () => success);
	store.cacheResult = async () => {
		throw new Error('redis down');
	};
	await assert.rejects(useCase.handle(jobMessage()), /redis down/);
});
