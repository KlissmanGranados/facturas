// Driving adapter: the only HTTP route left.
//   GET /health   200 when the queue consumer is healthy, 503 otherwise (no auth)
// The service takes no jobs over HTTP; they arrive through the Redis stream.

import { createServer, type Server } from 'node:http';

export interface HealthServerOptions {
	banks: () => string[];
	/** True when Redis is reachable and the consumer loop is alive. */
	healthy: () => Promise<boolean>;
}

export function createHealthServer(options: HealthServerOptions): Server {
	return createServer((request, response) => {
		const send = (status: number, body: unknown): void => {
			const payload = JSON.stringify(body);
			response.writeHead(status, {
				'content-type': 'application/json; charset=utf-8',
				'content-length': Buffer.byteLength(payload),
				'cache-control': 'no-store'
			});
			response.end(payload);
		};
		let path: string;
		try {
			path = new URL(request.url ?? '/', 'http://localhost').pathname;
		} catch {
			path = '';
		}
		if (path !== '/health') {
			send(404, { error: { code: 'NOT_FOUND', message: 'No such route' } });
			return;
		}
		if (request.method !== 'GET') {
			send(405, { error: { code: 'METHOD_NOT_ALLOWED', message: 'Use GET' } });
			return;
		}
		options
			.healthy()
			.catch(() => false)
			.then((ok) => send(ok ? 200 : 503, { status: ok ? 'ok' : 'unavailable', banks: options.banks() }))
			.catch(() => undefined);
	});
}
