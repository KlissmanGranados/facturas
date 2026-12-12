/** The longest wait between two polls, however many failed in a row. */
export const POLL_MAX_DELAY_MS = 60_000;
/** The shortest wait after a failure, so a poll due "now" does not hammer a server that just failed. */
const FAILURE_FLOOR_MS = 1_000;

/** Whether the page is on screen; injectable so a test can hide it. */
export interface Visibility {
	hidden(): boolean;
	/** Calls back whenever the page is shown or hidden; returns the way to stop listening. */
	onChange(listener: () => void): () => void;
}

export function documentVisibility(): Visibility {
	if (typeof document === 'undefined') return { hidden: () => false, onChange: () => () => {} };
	return {
		hidden: () => document.hidden,
		onChange: (listener) => {
			document.addEventListener('visibilitychange', listener);
			return () => document.removeEventListener('visibilitychange', listener);
		}
	};
}

export interface PollerOptions {
	/** One poll; true when it worked. A rejection counts as a failure. */
	run: () => Promise<boolean>;
	/** The normal wait before the next poll, read each time one is scheduled; null when there is nothing to poll. */
	interval: () => number | null;
	visibility?: Visibility;
}

export interface Poller {
	/** (Re)arms the next poll from `interval()`; call it whenever what is being waited for may have changed. */
	schedule(): void;
	/** Clears the timer and the listener for good: nothing is scheduled afterwards, not even by a poll still in flight. */
	stop(): void;
}

/**
 * Polls while there is something to wait for. It makes no request while the page is hidden (one runs at once when it is
 * shown again), doubles the wait after each failed poll up to `POLL_MAX_DELAY_MS`, and goes back to the normal wait after
 * a success.
 */
export function createPoller(options: PollerOptions): Poller {
	const visibility = options.visibility ?? documentVisibility();
	let timer: ReturnType<typeof setTimeout> | undefined;
	let stopped = false;
	let running = false;
	let waitingForVisible = false;
	let failures = 0;

	const unlisten = visibility.onChange(() => {
		if (stopped || !waitingForVisible || visibility.hidden()) return;
		waitingForVisible = false;
		clearTimeout(timer);
		timer = undefined;
		void tick();
	});

	async function tick(): Promise<void> {
		if (stopped || running) return;
		if (visibility.hidden()) {
			waitingForVisible = true;
			return;
		}
		running = true;
		let ok: boolean;
		try {
			ok = await options.run();
		} catch {
			ok = false;
		}
		running = false;
		if (stopped) return;
		failures = ok ? 0 : failures + 1;
		schedule();
	}

	function schedule(): void {
		if (stopped) return;
		clearTimeout(timer);
		timer = undefined;
		waitingForVisible = false;
		const base = options.interval();
		if (base === null) return;
		if (visibility.hidden()) {
			waitingForVisible = true;
			return;
		}
		const delay = failures === 0 ? base : Math.min(POLL_MAX_DELAY_MS, Math.max(base, FAILURE_FLOOR_MS) * 2 ** failures);
		timer = setTimeout(() => void tick(), delay);
	}

	return {
		schedule,
		stop() {
			stopped = true;
			clearTimeout(timer);
			timer = undefined;
			unlisten();
		}
	};
}
