import { describe, expect, it } from 'vitest';
import { countdownText, ExpiryWatcher, WARN_BEFORE_MS, type Timers } from './expiry';

function fakeClock(start: number) {
	let now = start;
	let seq = 0;
	const pending = new Map<number, { at: number; fn: () => void }>();
	const timers: Timers = {
		now: () => now,
		setTimeout: (fn, ms) => {
			const id = ++seq;
			pending.set(id, { at: now + ms, fn });
			return id;
		},
		clearTimeout: (id) => void pending.delete(id as number)
	};
	function advance(ms: number) {
		const target = now + ms;
		for (;;) {
			const due = [...pending.entries()].filter(([, p]) => p.at <= target).sort((a, b) => a[1].at - b[1].at)[0];
			if (!due) break;
			pending.delete(due[0]);
			now = due[1].at;
			due[1].fn();
		}
		now = target;
	}
	return { timers, advance, pending };
}

function setup(expiresInMs: number) {
	const clock = fakeClock(1_000_000);
	const events: string[] = [];
	const watcher = new ExpiryWatcher(
		{
			onWarn: (ms) => events.push(`warn:${ms}`),
			onTick: (ms) => events.push(`tick:${ms}`),
			onExpire: () => events.push('expire')
		},
		clock.timers
	);
	const expiresAt = new Date(1_000_000 + expiresInMs).toISOString();
	return { clock, events, watcher, expiresAt };
}

describe('ExpiryWatcher', () => {
	it('warns five minutes before the expiry', () => {
		const { clock, events, watcher, expiresAt } = setup(3_600_000);
		watcher.start(expiresAt);
		clock.advance(3_600_000 - WARN_BEFORE_MS - 1);
		expect(events).toEqual([]);
		clock.advance(1);
		expect(events).toEqual([`warn:${WARN_BEFORE_MS}`]);
	});

	it('warns immediately when already inside the window', () => {
		const { events, watcher, expiresAt } = setup(120_000);
		watcher.start(expiresAt);
		expect(events).toEqual(['warn:120000']);
	});

	it('counts down every second and expires at zero', () => {
		const { clock, events, watcher, expiresAt } = setup(3_000);
		watcher.start(expiresAt);
		clock.advance(3_000);
		expect(events).toEqual(['warn:3000', 'tick:2000', 'tick:1000', 'expire']);
		expect(clock.pending.size).toBe(0);
	});

	it('expires at once when the time already passed', () => {
		const { events, watcher, expiresAt } = setup(-1);
		watcher.start(expiresAt);
		expect(events).toEqual(['expire']);
	});

	it('restarting reschedules and stop cancels everything', () => {
		const { clock, events, watcher, expiresAt } = setup(120_000);
		watcher.start(expiresAt);
		watcher.start(new Date(1_000_000 + 7_200_000).toISOString());
		clock.advance(130_000);
		expect(events).toEqual(['warn:120000']);
		watcher.stop();
		expect(clock.pending.size).toBe(0);
	});

	it('ignores an unparseable expiry', () => {
		const { clock, events, watcher } = setup(0);
		watcher.start('');
		expect(events).toEqual([]);
		expect(clock.pending.size).toBe(0);
	});
});

describe('countdownText', () => {
	it('formats mm:ss rounding up', () => {
		expect(countdownText(299_001)).toBe('05:00');
		expect(countdownText(61_000)).toBe('01:01');
		expect(countdownText(-5)).toBe('00:00');
	});
});
