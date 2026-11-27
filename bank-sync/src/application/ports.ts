import type { ExportRequest } from '../domain/export-request.ts';
import type { Movement, StatementFile } from '../domain/statement.ts';

/**
 * Driven port: one adapter per bank. Adding a bank means implementing this
 * interface and registering it in the composition root (src/composition.ts).
 */
export interface BankGateway {
	/** Request key, e.g. "banesco". Lowercase, no colons. */
	readonly bank: string;
	/**
	 * When `signal` aborts (deadline or caller gone) the adapter must stop and
	 * release its browser promptly; the use case reports the outcome.
	 */
	exportMovements(request: ExportRequest, signal: AbortSignal): Promise<StatementFile>;
}

/**
 * Driven port: reads one statement format into movements. It must produce
 * exactly what the backend's parser for the same format produces.
 */
export interface StatementParser {
	/** The backend's StatementFormat code, e.g. "BANESCO_TXT". */
	readonly format: string;
	/** Throws SyncError `PARSE_FAILED` (detail names the line) on an unreadable line. */
	parse(text: string): Movement[];
}

/** Releases what an acquire took; calling it more than once is harmless. */
export type Release = () => void;
export type AsyncRelease = () => Promise<void>;

/**
 * Exclusive, non-blocking locks by key, shared across replicas when the
 * adapter is. Banks allow one session per user, so two exports for the same
 * user must never run at once. The key is `{bank}:{username}`.
 */
export interface KeyedLock {
	/** `owner` identifies the holder (a run id); adapters may generate one. */
	tryAcquire(key: string, owner?: string): Promise<AsyncRelease | undefined>;
}

/** A bounded pool of concurrent browser sessions (per process). */
export interface SlotPool {
	tryAcquire(): Release | undefined;
}

/** Authenticated encryption of queue payloads (contract C2). */
export interface PayloadCipher {
	/** Returns base64(nonce ‖ ciphertext ‖ tag). */
	encrypt(plaintext: string, aad: string): string;
	/** Throws when the key, the AAD or the bytes do not match. */
	decrypt(wire: string, aad: string): string;
}
