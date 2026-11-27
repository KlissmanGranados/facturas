// Service entry point: Redis stream consumer plus a minimal /health endpoint.

import { hostname } from 'node:os';

import { ProcessJob } from './application/process-job.ts';
import { buildExporter } from './composition.ts';
import { loadConfig } from './config.ts';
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
let cipher;
try {
	config = loadConfig(process.env);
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
const redis = createRedisClient(config.redisUrl, log);
const exporter = buildExporter({
	...config,
	log,
	sessions: new RedisKeyedLock(redis, exportTimeoutSec + 60)
});
const consumer = new StreamConsumer({
	redis,
	handler: new ProcessJob({
		exporter,
		cipher,
		store: new RedisRunStore(redis),
		publisher: new RedisResultPublisher(redis),
		log,
		processingTtlSec: exportTimeoutSec + 120
	}),
	maxJobs: config.maxBrowsers,
	consumerName: `${hostname()}-${process.pid}`,
	reclaimIdleMs: (exportTimeoutSec + 60) * 1000,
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
		// Stop reading, let running jobs finish for a few seconds; the rest stays pending.
		consumer.stop(10_000).finally(() => process.exit(0));
	});
}
