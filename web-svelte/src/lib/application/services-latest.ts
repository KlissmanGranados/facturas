/**
 * A search that waits for the user to pause and shows only the answer of the latest request. Starting a request aborts
 * the one still running (its signal is handed to `load`), and an answer or a failure that is no longer the latest is
 * dropped without a trace: it never reaches `onResult` or `onError`.
 */
export interface LatestSearch {
	/** Runs the search after `delay` ms without another `schedule`/`now`. */
	schedule(): void;
	/** Runs the search at once (the first load, Enter, a retry). */
	now(): void;
	/** Drops the pending run and the one in flight (the view is going away). */
	cancel(): void;
}

export interface LatestSearchOptions<T> {
	delay: number;
	load: (signal: AbortSignal) => Promise<T>;
	/** A request started: the view shows its loading state. */
	onStart: () => void;
	onResult: (value: T) => void;
	onError: (error: unknown) => void;
	/** The latest request ended, with a result or a failure. */
	onSettled: () => void;
}

export function latestSearch<T>(options: LatestSearchOptions<T>): LatestSearch {
	let timer: ReturnType<typeof setTimeout> | undefined;
	let generation = 0;
	let running: AbortController | null = null;

	function stop(): void {
		clearTimeout(timer);
		timer = undefined;
		running?.abort();
		running = null;
	}

	async function run(): Promise<void> {
		stop();
		const mine = ++generation;
		const controller = new AbortController();
		running = controller;
		options.onStart();
		try {
			const value = await options.load(controller.signal);
			if (mine === generation) options.onResult(value);
		} catch (error) {
			if (mine === generation && !controller.signal.aborted) options.onError(error);
		} finally {
			if (mine === generation) {
				running = null;
				options.onSettled();
			}
		}
	}

	return {
		schedule() {
			stop();
			timer = setTimeout(() => void run(), options.delay);
		},
		now() {
			void run();
		},
		cancel() {
			generation++;
			stop();
		}
	};
}
