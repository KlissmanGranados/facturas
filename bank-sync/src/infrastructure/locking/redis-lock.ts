// Contract C4 bank-session lock shared by every replica:
//   SET bank-sync:lock:{bank}:{sha256(username) hex} {owner} NX EX <ttl>
// released only by its owner. Usernames never reach Redis in clear.

import { createHash, randomUUID } from 'node:crypto';

import type { AsyncRelease, KeyedLock } from '../../application/ports.ts';
import { SyncError } from '../../domain/errors.ts';
import type { RedisClient } from '../queue/redis-client.ts';

const RELEASE_IF_OWNER = `if redis.call('get', KEYS[1]) == ARGV[1] then return redis.call('del', KEYS[1]) else return 0 end`;

export function lockKey(key: string): string {
	// The key is `{bank}:{username}`; banks never contain a colon.
	const colon = key.indexOf(':');
	const bank = key.slice(0, colon);
	const username = key.slice(colon + 1);
	return `bank-sync:lock:${bank}:${createHash('sha256').update(username).digest('hex')}`;
}

export class RedisKeyedLock implements KeyedLock {
	readonly #redis: RedisClient;
	readonly #ttlSec: number;

	/** `ttlSec` is the export timeout plus 60 s: a crashed holder cannot block the user for long. */
	constructor(redis: RedisClient, ttlSec: number) {
		this.#redis = redis;
		this.#ttlSec = ttlSec;
	}

	async tryAcquire(key: string, owner: string = randomUUID()): Promise<AsyncRelease | undefined> {
		const redisKey = lockKey(key);
		try {
			const reply = await this.#redis.set(redisKey, owner, { condition: 'NX', expiration: { type: 'EX', value: this.#ttlSec } });
			if (reply !== 'OK') {
				return undefined;
			}
		} catch {
			// Without the lock a second login could start: treat it as busy (retryable).
			throw new SyncError('SESSION_BUSY', 'The session lock could not be checked');
		}
		let released = false;
		return async () => {
			if (released) {
				return;
			}
			released = true;
			try {
				await this.#redis.eval(RELEASE_IF_OWNER, { keys: [redisKey], arguments: [owner] });
			} catch {
				// The lock expires on its own; a failed release must not fail the export.
			}
		};
	}
}
