const TOKEN_KEY = 'facturador.token';
const EXPIRES_KEY = 'facturador.token_expires_at';
const CHANNEL_NAME = 'facturador.session';
const LOCK_NAME = 'facturador.refresh';

export interface StoredToken {
	token: string;
	expiresAt: string;
}

/** The token another tab stored (or renewed) is not this tab's user's: it must not be adopted. */
export class SessionUserMismatch extends Error {
	constructor() {
		super('The stored session belongs to another user');
		this.name = 'SessionUserMismatch';
	}
}

/**
 * The user id a JWT access token names (its `sub` claim), or null for anything else. This couples the client to the
 * token's shape on purpose: the server stays the authority on who a token belongs to, but a tab must never send a
 * request with a token that is not its own user's, so it reads the owner from the token itself instead of trusting
 * bookkeeping a tab on older code would not keep. Every unknown case (not three segments, bad base64 or JSON, a
 * missing or non-numeric `sub`) answers null, and null always counts as «not this user».
 */
export function tokenOwner(token: string): number | null {
	try {
		const parts = token.split('.');
		if (parts.length !== 3) return null;
		const base64 = parts[1].replace(/-/g, '+').replace(/_/g, '/');
		const bytes = Uint8Array.from(atob(base64.padEnd(Math.ceil(base64.length / 4) * 4, '=')), (c) => c.charCodeAt(0));
		const claims: unknown = JSON.parse(new TextDecoder().decode(bytes));
		const sub = typeof claims === 'object' && claims !== null ? (claims as Record<string, unknown>).sub : undefined;
		if (typeof sub !== 'string' || !/^[1-9][0-9]*$/.test(sub)) return null;
		const id = Number(sub);
		return Number.isSafeInteger(id) ? id : null;
	} catch {
		return null;
	}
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

	/** Forgets the stored token only while it is this user's: a token that names anyone else (or no one) is not ours to remove. */
	clearIfOwnedBy(userId: number | null): void {
		const stored = this.load();
		if (userId !== null && stored && tokenOwner(stored.token) !== userId) return;
		this.clear();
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
	 * instead of calling the API again. A token is only ever reused, stored or broadcast when it names this tab's user
	 * (`tokenOwner`): a newer stored token of anyone else, or a grant that names another user (the shared refresh cookie
	 * may already be theirs), raises `SessionUserMismatch` and nothing is stored or sent; the caller ends its session.
	 */
	async refresh(call: () => Promise<{ token: string; expiresAt: string }>, currentExpiresAt: string, userId: number): Promise<StoredToken> {
		const run = async (): Promise<StoredToken> => {
			const stored = this.store.load();
			if (stored && stored.expiresAt !== currentExpiresAt && Date.parse(stored.expiresAt) > Date.parse(currentExpiresAt || '0')) {
				if (tokenOwner(stored.token) !== userId) throw new SessionUserMismatch();
				return stored;
			}
			// Not newer, yet someone else's: refreshing would overwrite a token their tab still needs.
			const owner = stored ? tokenOwner(stored.token) : null;
			if (owner !== null && owner !== userId) throw new SessionUserMismatch();
			const grant = await call();
			if (tokenOwner(grant.token) !== userId) throw new SessionUserMismatch();
			this.store.save(grant.token, grant.expiresAt);
			this.broadcast({ type: 'token', token: grant.token, expiresAt: grant.expiresAt });
			return { token: grant.token, expiresAt: grant.expiresAt };
		};
		return this.locks ? this.locks.request(LOCK_NAME, run) : run();
	}
}
