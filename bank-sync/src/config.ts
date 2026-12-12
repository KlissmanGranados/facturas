// Runtime configuration from environment variables. Bank credentials never
// come from here: each job carries the ones the caller read from its database.

import { keyFromBase64 } from './infrastructure/crypto/aes-gcm-cipher.ts';

export interface Config {
	port: number;
	/** Redis holding the job and result streams, locks and idempotency keys. */
	redisUrl: string;
	/** AES-256 key (32 bytes) that seals job and result payloads. Never logged. */
	payloadKey: Buffer;
	profilesDir: string;
	maxBrowsers: number;
	stepTimeoutMs: number;
	/** Deadline for a whole export, login included. */
	exportTimeoutMs: number;
	headless: boolean;
}

function positiveInt(env: NodeJS.ProcessEnv, key: string, fallback: number): number {
	const raw = env[key];
	if (raw === undefined || raw === '') {
		return fallback;
	}
	const value = Number(raw);
	if (!Number.isInteger(value) || value < 1) {
		throw new Error(`${key} must be a positive integer`);
	}
	return value;
}

export function loadConfig(env: NodeJS.ProcessEnv): Config {
	const redisUrl = env.REDIS_URL ?? '';
	if (redisUrl === '') {
		throw new Error('REDIS_URL must be set');
	}
	const payloadKey = keyFromBase64(env.BANK_SYNC_PAYLOAD_KEY ?? '');
	return {
		port: positiveInt(env, 'PORT', 8090),
		redisUrl,
		payloadKey,
		profilesDir: env.PROFILES_DIR || '/data/profiles',
		maxBrowsers: positiveInt(env, 'MAX_BROWSERS', 2),
		stepTimeoutMs: positiveInt(env, 'STEP_TIMEOUT_MS', 20_000),
		exportTimeoutMs: positiveInt(env, 'EXPORT_TIMEOUT_MS', 150_000),
		headless: env.HEADLESS !== 'false'
	};
}

/** Queue and shutdown limits; kept apart from `Config` so its shape stays as is. */
export interface RuntimeLimits {
	/** A pending job delivered more often than this is moved to the dead-letter stream. */
	maxDeliveries: number;
	/** On SIGTERM: how long running exports get to log out and release their lock before the process exits. */
	shutdownGraceMs: number;
}

export function loadRuntimeLimits(env: NodeJS.ProcessEnv): RuntimeLimits {
	return {
		maxDeliveries: positiveInt(env, 'MAX_DELIVERIES', 5),
		shutdownGraceMs: positiveInt(env, 'SHUTDOWN_GRACE_MS', 25_000)
	};
}
