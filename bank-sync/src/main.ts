// Service entry point: Redis stream consumer plus a minimal /health endpoint.

import { hostname } from 'node:os';

import { ProcessJob } from './application/process-job.ts';
import { claimTimings } from './application/timing.ts';
import { buildExporter } from './composition.ts';
import { loadConfig, loadRuntimeLimits } from './config.ts';
import { AesGcmCipher } from './infrastructure/crypto/aes-gcm-cipher.ts';
import { createHealthServer } from './infrastructure/http/health-server.ts';
import { RedisKeyedLock } from './infrastructure/locking/redis-lock.ts';
import { createRedisClient } from './infrastructure/queue/redis-client.ts';
import { RedisResultPublisher, RedisRunStore } from './infrastructure/queue/redis-run-store.ts';
import { StreamConsumer } from './infrastructure/queue/stream-consumer.ts';

const log = (message: string): void => {
	process.stdout.write(`${new Date().toISOString()} ${message}\n`);
};

let config;
let limits;
let cipher;
try {
	config = loadConfig(process.env);
	limits = loadRuntimeLimits(process.env);
	cipher = new AesGcmCipher(config.payloadKey);
} catch (error) {
	process.stderr.write(`bank-sync: ${error instanceof Error ? error.message : String(error)}\n`);
	process.exit(1);
}

// Last line of defence: one stray rejection must not take down every running export.
process.on('unhandledRejection', (reason) => {
	log(`unhandled rejection: ${reason instanceof Error ? reason.name : typeof reason}`);
});

const exportTimeoutSec = Math.ceil(config.exportTimeoutMs / 1000);
const timings = claimTimings(exportTimeoutSec);
const redis = createRedisClient(config.redisUrl, log);
const exporter = buildExporter({
	...config,
	log,
	sessions: new RedisKeyedLock(redis, timings.sessionLockTtlSec)
});
// Aborted on SIGTERM: running exports unwind (logout, lock release) and their jobs stay pending.
const shutdown = new AbortController();
const consumer = new StreamConsumer({
	redis,
	handler: new ProcessJob({
		exporter,
		cipher,
		store: new RedisRunStore(redis),
		publisher: new RedisResultPublisher(redis),
		log,
		processingTtlSec: timings.processingTtlSec,
		shutdown: shutdown.signal
	}),
	maxJobs: config.maxBrowsers,
	consumerName: `${hostname()}-${process.pid}`,
	reclaimIdleMs: timings.reclaimIdleMs,
	maxDeliveries: limits.maxDeliveries,
	log
});
const server = createHealthServer({ banks: () => exporter.banks(), healthy: () => consumer.healthy() });

server.listen(config.port, () => {
	log(`bank-sync health on :${config.port} (banks: ${exporter.banks().join(', ')})`);
});
consumer.start().then(
	() => log('queue consumer started'),
	(error: unknown) => {
		log(`queue consumer failed to start: ${error instanceof Error ? error.name : 'unknown'}`);
		process.exit(1);
	}
);

let closing = false;
for (const signal of ['SIGTERM', 'SIGINT'] as const) {
	process.on(signal, () => {
		if (closing) {
			return;
		}
		closing = true;
		log(`${signal} received, closing`);
		server.close();
		// Stop reading first (no new job starts), then abort the running exports and wait,
		// bounded, for them to unwind: each closes its browser context (WITHOUT logging out of
		// the bank, as for a deadline; see decision D8) and releases the session lock.
		// Interrupted jobs are not answered: their claim marker is deleted and they stay pending.
		const stopped = consumer.stop(limits.shutdownGraceMs);
		shutdown.abort(new Error('shutdown'));
		stopped.finally(() => process.exit(0));
	});
}
