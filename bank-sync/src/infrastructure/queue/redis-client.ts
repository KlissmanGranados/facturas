import { createClient } from 'redis';

const connect = (url: string) => createClient({ url });

export type RedisClient = ReturnType<typeof connect>;

/** A node-redis client that reconnects with backoff; the URL (with its password) is never logged. */
export function createRedisClient(url: string, onError: (message: string) => void): RedisClient {
	const client = connect(url);
	// Without a listener node-redis would throw on connection errors; log only the class.
	client.on('error', (error: unknown) => onError(`redis error: ${error instanceof Error ? error.name : 'unknown'}`));
	return client;
}
