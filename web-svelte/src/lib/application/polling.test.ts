import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPoller, POLL_MAX_DELAY_MS } from './polling';

let hidden = false;
let listeners: (() => void)[] = [];
const visibility = {
	hidden: () => hidden,
	onChange: (listener: () => void) => {
		listeners.push(listener);
		return () => (listeners = listeners.filter((item) => item !== listener));
	}
};
const show = () => {
	hidden = false;
	[...listeners].forEach((listener) => listener());
};

beforeEach(() => {
	vi.useFakeTimers();
	hidden = false;
	listeners = [];
});
afterEach(() => vi.useRealTimers());

function poller(results: boolean[], base: number | null = 3000) {
	const run = vi.fn(async () => results.shift() ?? true);
	const instance = createPoller({ run, interval: () => base, visibility });
	return { run, instance };
}

describe('createPoller', () => {
	it('asks no more often than the normal delay and keeps going after a success', async () => {
		const { run, instance } = poller([true, true]);
		instance.schedule();
		await vi.advanceTimersByTimeAsync(2999);
		expect(run).not.toHaveBeenCalled();
		await vi.advanceTimersByTimeAsync(1);
		expect(run).toHaveBeenCalledTimes(1);
		await vi.advanceTimersByTimeAsync(3000);
		expect(run).toHaveBeenCalledTimes(2);
		instance.stop();
	});

	it('makes no request while the document is hidden and one at once when it is visible again', async () => {
		const { run, instance } = poller([true]);
		instance.schedule();
		hidden = true;
		await vi.advanceTimersByTimeAsync(60_000);
		expect(run).not.toHaveBeenCalled();
		show();
		await vi.advanceTimersByTimeAsync(0);
		expect(run).toHaveBeenCalledTimes(1);
		instance.stop();
	});

	it('does not request when scheduled while hidden', async () => {
		hidden = true;
		const { run, instance } = poller([true]);
		instance.schedule();
		await vi.advanceTimersByTimeAsync(60_000);
		expect(run).not.toHaveBeenCalled();
		instance.stop();
	});

	it('grows the delay after consecutive failures up to a ceiling and returns to normal after a success', async () => {
		const { run, instance } = poller([false, false, false, false, false, false, false, true, true], 3000);
		instance.schedule();
		const gaps: number[] = [];
		let last = 0;
		let elapsed = 0;
		for (let step = 0; step < 9; step++) {
			const before = run.mock.calls.length;
			while (run.mock.calls.length === before && elapsed < 600_000) {
				await vi.advanceTimersByTimeAsync(500);
				elapsed += 500;
			}
			gaps.push(elapsed - last);
			last = elapsed;
		}
		// 3s, then doubling after each failure, never above the ceiling.
		expect(gaps[0]).toBe(3000);
		expect(gaps[1]).toBeGreaterThanOrEqual(6000);
		expect(gaps[2]).toBeGreaterThan(gaps[1]);
		expect(Math.max(...gaps)).toBeLessThanOrEqual(POLL_MAX_DELAY_MS);
		expect(gaps[6]).toBe(POLL_MAX_DELAY_MS);
		// After the success at index 7 the next gap is the normal one again.
		expect(gaps[8]).toBe(3000);
		instance.stop();
	});

	it('treats a throwing run as a failure', async () => {
		const run = vi.fn(async () => {
			throw new Error('x');
		});
		const instance = createPoller({ run, interval: () => 1000, visibility });
		instance.schedule();
		await vi.advanceTimersByTimeAsync(1000);
		await vi.advanceTimersByTimeAsync(1999);
		expect(run).toHaveBeenCalledTimes(1);
		await vi.advanceTimersByTimeAsync(1);
		expect(run).toHaveBeenCalledTimes(2);
		instance.stop();
	});

	it('stays idle while there is nothing to poll', async () => {
		const { run, instance } = poller([true], null);
		instance.schedule();
		await vi.advanceTimersByTimeAsync(60_000);
		expect(run).not.toHaveBeenCalled();
		instance.stop();
	});

	it('schedules nothing once stopped, not even for a run still in flight', async () => {
		let finish!: (ok: boolean) => void;
		const run = vi.fn(() => new Promise<boolean>((done) => (finish = done)));
		const instance = createPoller({ run, interval: () => 1000, visibility });
		instance.schedule();
		await vi.advanceTimersByTimeAsync(1000);
		instance.stop();
		finish(true);
		await vi.advanceTimersByTimeAsync(60_000);
		expect(run).toHaveBeenCalledTimes(1);
		expect(vi.getTimerCount()).toBe(0);
		expect(listeners).toHaveLength(0);
		instance.schedule();
		expect(vi.getTimerCount()).toBe(0);
	});
});
