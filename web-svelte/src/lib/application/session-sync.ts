const TOKEN_KEY = 'facturador.token';
const EXPIRES_KEY = 'facturador.token_expires_at';
const CHANNEL_NAME = 'facturador.session';
const LOCK_NAME = 'facturador.refresh';

export interface StoredToken {
	token: string;
	expiresAt: string;
}

/** The JWT and its expiry kept in localStorage (the refresh token lives in an HttpOnly cookie). */
export class TokenStore {
	constructor(
		private readonly local: Storage | null,
		legacy: Storage | null
	) {
		try {
			legacy?.removeItem(TOKEN_KEY);
		} catch {
			/* storage unavailable */
		}
	}

	load(): StoredToken | null {
		try {
			const token = this.local?.getItem(TOKEN_KEY);
			const expiresAt = this.local?.getItem(EXPIRES_KEY);
			return token && expiresAt ? { token, expiresAt } : null;
		} catch {
			return null;
		}
	}

	/** The stored token when it has not expired yet; an expired one is forgotten. */
	resumable(now: number = Date.now()): StoredToken | null {
		const stored = this.load();
		if (!stored) return null;
		if (Date.parse(stored.expiresAt) > now) return stored;
		this.clear();
		return null;
	}

	save(token: string, expiresAt: string): void {
		try {
			this.local?.setItem(TOKEN_KEY, token);
			this.local?.setItem(EXPIRES_KEY, expiresAt);
		} catch {
			/* storage unavailable */
		}
	}

	clear(): void {
		try {
			this.local?.removeItem(TOKEN_KEY);
			this.local?.removeItem(EXPIRES_KEY);
		} catch {
			/* storage unavailable */
		}
	}
}

export type SessionMessage = { type: 'token'; token: string; expiresAt: string } | { type: 'logout' };

export interface ChannelLike {
	onmessage: ((event: { data: unknown }) => void) | null;
	postMessage(data: unknown): void;
	close(): void;
}

export interface LockRunner {
	request<T>(name: string, callback: () => Promise<T>): Promise<T>;
}

export function browserChannel(name: string): ChannelLike | null {
	return typeof BroadcastChannel === 'undefined' ? null : (new BroadcastChannel(name) as unknown as ChannelLike);
}

export function browserLocks(): LockRunner | null {
	return typeof navigator !== 'undefined' && navigator.locks ? (navigator.locks as unknown as LockRunner) : null;
}

function parse(data: unknown): SessionMessage | null {
	if (typeof data !== 'object' || data === null) return null;
	const m = data as Record<string, unknown>;
	if (m.type === 'logout') return { type: 'logout' };
	if (m.type === 'token' && typeof m.token === 'string' && typeof m.expiresAt === 'string') {
		return { type: 'token', token: m.token, expiresAt: m.expiresAt };
	}
	return null;
}

/** Keeps the tabs of one browser in step: shared storage, broadcasts and a lock around refresh. */
export class SessionSync {
	private channel: ChannelLike | null = null;

	constructor(
		private readonly store: TokenStore,
		private readonly open: (name: string) => ChannelLike | null = browserChannel,
		private readonly locks: LockRunner | null = browserLocks()
	) {}

	listen(handler: (message: SessionMessage) => void): void {
		this.channel?.close();
		this.channel = this.open(CHANNEL_NAME);
		if (!this.channel) return;
		this.channel.onmessage = (event) => {
			const message = parse(event.data);
			if (message) handler(message);
		};
	}

	broadcast(message: SessionMessage): void {
		try {
			(this.channel ??= this.open(CHANNEL_NAME))?.postMessage(message);
		} catch {
			/* a closed channel only loses the sync */
		}
	}

	/**
	 * Refreshes once across tabs: the backend revokes a session on a refresh-token
	 * mismatch, so under the lock a token another tab already renewed is reused
	 * instead of calling the API again.
	 */
	async refresh(call: () => Promise<StoredToken>, currentExpiresAt: string): Promise<StoredToken> {
		const run = async (): Promise<StoredToken> => {
			const stored = this.store.load();
			if (stored && stored.expiresAt !== currentExpiresAt && Date.parse(stored.expiresAt) > Date.parse(currentExpiresAt || '0')) {
				return stored;
			}
			const grant = await call();
			this.store.save(grant.token, grant.expiresAt);
			this.broadcast({ type: 'token', token: grant.token, expiresAt: grant.expiresAt });
			return { token: grant.token, expiresAt: grant.expiresAt };
		};
		return this.locks ? this.locks.request(LOCK_NAME, run) : run();
	}
}
