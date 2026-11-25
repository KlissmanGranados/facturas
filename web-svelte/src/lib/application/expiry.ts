/** The warning modal opens this long before the token expires. */
export const WARN_BEFORE_MS = 5 * 60_000;
const TICK_MS = 1_000;
/** setTimeout cannot hold more than a signed 32-bit delay. */
const MAX_DELAY_MS = 2_147_483_647;

export interface Timers {
	now(): number;
	setTimeout(fn: () => void, ms: number): unknown;
	clearTimeout(handle: unknown): void;
}

export const realTimers: Timers = {
	now: () => Date.now(),
	setTimeout: (fn, ms) => setTimeout(fn, ms),
	clearTimeout: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>)
};

export interface ExpiryHandlers {
	/** Entered the warning window (also right at start when already inside). */
	onWarn(remainingMs: number): void;
	/** Every second while inside the window, until expiry. */
	onTick(remainingMs: number): void;
	onExpire(): void;
}

/** Fires the expiry warning, a countdown and the expiry of one token; clock and timers are injected. */
export class ExpiryWatcher {
	private handle: unknown = null;

	constructor(
		private readonly handlers: ExpiryHandlers,
		private readonly timers: Timers = realTimers,
		private readonly warnBeforeMs: number = WARN_BEFORE_MS
	) {}

	start(expiresAt: string): void {
		this.stop();
		const deadline = Date.parse(expiresAt);
		if (Number.isNaN(deadline)) return;
		const remaining = deadline - this.timers.now();
		if (remaining <= 0) {
			this.handlers.onExpire();
			return;
		}
		if (remaining <= this.warnBeforeMs) {
			this.warn(deadline);
			return;
		}
		this.schedule(() => this.start(expiresAt), Math.min(remaining - this.warnBeforeMs, MAX_DELAY_MS));
	}

	stop(): void {
		if (this.handle !== null) this.timers.clearTimeout(this.handle);
		this.handle = null;
	}

	private warn(deadline: number): void {
		this.handlers.onWarn(deadline - this.timers.now());
		this.schedule(() => this.tick(deadline), TICK_MS);
	}

	private tick(deadline: number): void {
		this.handle = null;
		const remaining = deadline - this.timers.now();
		if (remaining <= 0) {
			this.handlers.onExpire();
			return;
		}
		this.handlers.onTick(remaining);
		this.schedule(() => this.tick(deadline), TICK_MS);
	}

	private schedule(fn: () => void, ms: number): void {
		this.handle = this.timers.setTimeout(() => {
			this.handle = null;
			fn();
		}, ms);
	}
}

/** mm:ss of a countdown. */
export function countdownText(ms: number): string {
	const total = Math.max(0, Math.ceil(ms / 1000));
	const pad = (n: number) => String(n).padStart(2, '0');
	return `${pad(Math.floor(total / 60))}:${pad(total % 60)}`;
}
