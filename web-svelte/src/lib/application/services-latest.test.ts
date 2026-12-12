import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { latestSearch } from './services-latest';

function deferred<T>() {
	let resolve!: (value: T) => void;
	let reject!: (reason: unknown) => void;
	const promise = new Promise<T>((done, fail) => ((resolve = done), (reject = fail)));
	return { promise, resolve, reject };
}

function harness() {
	const gates: ReturnType<typeof deferred<string>>[] = [];
	const signals: AbortSignal[] = [];
	const events: string[] = [];
	const search = latestSearch<string>({
		delay: 300,
		load: (signal) => {
			signals.push(signal);
			const gate = deferred<string>();
			gates.push(gate);
			return gate.promise;
		},
		onStart: () => events.push('start'),
		onResult: (value) => events.push(`result:${value}`),
		onError: (error) => events.push(`error:${String(error)}`),
		onSettled: () => events.push('settled')
	});
	return { search, gates, signals, events };
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('latestSearch', () => {
	it('waits for the user to pause: a burst of keystrokes makes one request', async () => {
		const { search, gates } = harness();
		search.schedule();
		await vi.advanceTimersByTimeAsync(200);
		search.schedule();
		await vi.advanceTimersByTimeAsync(200);
		search.schedule();
		expect(gates).toHaveLength(0);
		await vi.advanceTimersByTimeAsync(300);
		expect(gates).toHaveLength(1);
	});

	it('now() runs at once and replaces a pending scheduled run', async () => {
		const { search, gates } = harness();
		search.schedule();
		search.now();
		expect(gates).toHaveLength(1);
		await vi.advanceTimersByTimeAsync(1000);
		expect(gates).toHaveLength(1);
	});

	it('shows only the latest answer, even when an older one arrives last', async () => {
		const { search, gates, events } = harness();
		search.now();
		search.now();
		gates[1].resolve('new');
		await vi.advanceTimersByTimeAsync(0);
		gates[0].resolve('old');
		await vi.advanceTimersByTimeAsync(0);
		expect(events.filter((event) => event.startsWith('result'))).toEqual(['result:new']);
		expect(events.filter((event) => event === 'settled')).toHaveLength(1);
	});

	it('aborts the request a newer one replaced, and its failure is silent', async () => {
		const { search, gates, signals, events } = harness();
		search.now();
		search.now();
		expect(signals[0].aborted).toBe(true);
		expect(signals[1].aborted).toBe(false);
		gates[0].reject(new Error('aborted'));
		await vi.advanceTimersByTimeAsync(0);
		expect(events.some((event) => event.startsWith('error'))).toBe(false);
		gates[1].reject(new Error('boom'));
		await vi.advanceTimersByTimeAsync(0);
		expect(events.filter((event) => event.startsWith('error'))).toEqual(['error:Error: boom']);
	});

	it('cancel drops the pending run and the answer in flight', async () => {
		const { search, gates, signals, events } = harness();
		search.schedule();
		search.cancel();
		await vi.advanceTimersByTimeAsync(1000);
		expect(gates).toHaveLength(0);
		search.now();
		search.cancel();
		expect(signals[0].aborted).toBe(true);
		gates[0].resolve('late');
		await vi.advanceTimersByTimeAsync(0);
		expect(events).toEqual(['start']);
	});
});
