import { describe, expect, it } from 'vitest';
import { createOverlayStack, type OverlayEntry, type OverlayHandle, type OverlayStack } from './overlay';

/** A history that records what the stack asks of it and can be moved by the "user". */
function setup() {
	const log: string[] = [];
	const locks: boolean[] = [];
	let depth = 0;
	let stack!: OverlayStack;
	const tick = () => Promise.resolve();
	// A navigation of the router that has not finished: nothing may be pushed until it does.
	let navigating: (() => void)[] | null = null;
	const ready = () => (navigating ? new Promise<void>((resolve) => navigating!.push(resolve)) : Promise.resolve());
	const history = {
		async push(to: number) {
			await tick();
			log.push(`push${to}`);
			depth = to;
			return depth;
		},
		async back() {
			await tick();
			log.push('back');
			depth--;
			return depth;
		}
	};
	// Two ticks: what a Svelte flush after a state change takes, roughly.
	const settle = async () => {
		await tick();
		await tick();
	};
	stack = createOverlayStack({ history, lock: (locked) => locks.push(locked), settle, ready });
	return {
		stack,
		log,
		locks,
		depth: () => depth,
		startNavigation() {
			navigating = [];
		},
		finishNavigation() {
			const waiting = navigating ?? [];
			navigating = null;
			waiting.forEach((resolve) => resolve());
		},
		/** The system Back button: the router moves, then reports where it is. */
		async userBack() {
			depth--;
			stack.observe(depth);
			await stack.idle();
		},
		async forward() {
			depth++;
			stack.observe(depth);
			await stack.idle();
		}
	};
}

type Env = ReturnType<typeof setup>;

/** An overlay that closes itself (unregisters) when asked, like a modal driven by store state. */
function overlay(env: Env, options: { layer?: number; dismissable?: () => boolean; onDismiss?: () => void } = {}) {
	let entry!: OverlayEntry;
	const handle: OverlayHandle & { dismissed: number } = {
		layer: options.layer,
		dismissed: 0,
		canDismiss: options.dismissable ?? (() => true),
		dismiss() {
			handle.dismissed++;
			if (options.onDismiss) options.onDismiss();
			else queueMicrotask(() => entry.release());
		}
	};
	entry = env.stack.open(handle);
	return { handle, get entry() { return entry; } };
}

describe('the overlay stack and the history', () => {
	it('opening adds one entry and closing by code takes exactly that entry out', async () => {
		const env = setup();
		const a = overlay(env);
		await env.stack.idle();
		expect(env.depth()).toBe(1);
		a.entry.release();
		await env.stack.idle();
		expect(env.depth()).toBe(0);
		expect(env.log).toEqual(['push1', 'back']);
	});

	it('Back closes the topmost overlay only, and a second Back closes the next', async () => {
		const env = setup();
		const lower = overlay(env);
		const upper = overlay(env);
		await env.stack.idle();
		expect(env.depth()).toBe(2);

		await env.userBack();
		expect(upper.handle.dismissed).toBe(1);
		expect(lower.handle.dismissed).toBe(0);
		expect(env.stack.depth).toBe(1);
		expect(env.depth()).toBe(1);

		await env.userBack();
		expect(lower.handle.dismissed).toBe(1);
		expect(env.stack.depth).toBe(0);
		expect(env.depth()).toBe(0);
		// Back itself popped the entries: the stack pushed no extra one and popped none.
		expect(env.log).toEqual(['push1', 'push2']);
	});

	it('closing the lower overlay by code keeps one entry per remaining overlay', async () => {
		const env = setup();
		const lower = overlay(env);
		const upper = overlay(env);
		await env.stack.idle();
		lower.entry.release();
		await env.stack.idle();
		expect(env.depth()).toBe(1);
		await env.userBack();
		expect(upper.handle.dismissed).toBe(1);
		expect(env.depth()).toBe(0);
	});

	it('closing every overlay by code leaves the history as it was', async () => {
		const env = setup();
		const a = overlay(env);
		const b = overlay(env);
		await env.stack.idle();
		b.entry.release();
		a.entry.release();
		await env.stack.idle();
		expect(env.depth()).toBe(0);
	});

	it('rapid open and close ends with no entry left behind', async () => {
		const env = setup();
		for (let i = 0; i < 5; i++) overlay(env).entry.release();
		await env.stack.idle();
		expect(env.depth()).toBe(0);
		expect(env.stack.depth).toBe(0);
		expect(env.locks).toEqual([true, false, true, false, true, false, true, false, true, false]);
	});

	it('an overlay that is closed by code while the user pressed Back is not popped twice', async () => {
		const env = setup();
		const a = overlay(env, { onDismiss: () => undefined });
		await env.stack.idle();
		// The overlay closes by itself in the same turn as the Back arrives.
		const back = env.userBack();
		a.entry.release();
		await back;
		await env.stack.idle();
		// The user's Back was the only pop: the stack issued no `back` of its own and no push.
		expect(env.depth()).toBe(0);
		expect(env.log).toEqual(['push1']);
		expect(env.stack.depth).toBe(0);
	});

	it('a navigation closes every overlay and takes their entries out', async () => {
		const env = setup();
		const a = overlay(env);
		const b = overlay(env);
		await env.stack.idle();
		expect(env.stack.busy).toBe(true);
		await env.stack.unwind();
		// Their entries are gone; the overlays themselves stay until their components unmount.
		expect(env.stack.depth).toBe(2);
		expect(env.depth()).toBe(0);
		expect(env.stack.busy).toBe(false);
		// They are still mounted: the lock stays until they are released.
		expect(env.locks).toEqual([true]);
		// The components unmount later: no history operation happens a second time.
		a.entry.release();
		b.entry.release();
		await env.stack.idle();
		expect(env.locks).toEqual([true, false]);
		expect(env.depth()).toBe(0);
		expect(env.log.filter((entry) => entry === 'back')).toHaveLength(2);
	});

	it('an overlay that must stay open (busy confirmation) is not closed by Back and keeps its entry', async () => {
		const env = setup();
		const busy = overlay(env, { dismissable: () => false });
		await env.stack.idle();
		await env.userBack();
		expect(busy.handle.dismissed).toBe(0);
		expect(env.stack.depth).toBe(1);
		// Its entry was pushed again: Back is answered, the user stays where they were.
		expect(env.depth()).toBe(1);
		expect(env.log).toEqual(['push1', 'push1']);
	});

	it('an overlay that asks before closing keeps its entry and the question gets its own', async () => {
		const env = setup();
		let question: OverlayEntry | undefined;
		const form = overlay(env, {
			onDismiss: () => {
				// The form opens a confirmation instead of closing.
				question = env.stack.open({ layer: 10, canDismiss: () => true, dismiss: () => undefined });
			}
		});
		await env.stack.idle();
		await env.userBack();
		expect(form.handle.dismissed).toBe(1);
		expect(env.stack.depth).toBe(2);
		expect(env.depth()).toBe(2);
		// «Keep editing»: the question closes, the form stays with its single entry.
		question?.release();
		await env.stack.idle();
		expect(env.stack.depth).toBe(1);
		expect(env.depth()).toBe(1);
	});

	it('going Forward into an entry no overlay owns goes back again', async () => {
		const env = setup();
		await env.forward();
		expect(env.depth()).toBe(0);
		expect(env.log).toEqual(['back']);
	});

	it('locks the scroll while any overlay is open, once for nested ones', async () => {
		const env = setup();
		const a = overlay(env);
		const b = overlay(env);
		expect(env.locks).toEqual([true]);
		b.entry.release();
		expect(env.locks).toEqual([true]);
		a.entry.release();
		expect(env.locks).toEqual([true, false]);
		await env.stack.idle();
	});

	it('the highest layer is on top whatever the order they opened in', async () => {
		const env = setup();
		const confirm = overlay(env, { layer: 60 });
		const form = overlay(env, { layer: 50 });
		expect(confirm.entry.isTop()).toBe(true);
		expect(form.entry.isTop()).toBe(false);
		confirm.entry.release();
		expect(form.entry.isTop()).toBe(true);
		await env.stack.idle();
	});

	it('an overlay still mounted through an unwind keeps the lock and the keyboard, without an entry', async () => {
		const env = setup();
		const confirm = overlay(env, { layer: 60 });
		const form = overlay(env, { layer: 50 });
		await env.stack.idle();
		await env.stack.unwind();
		expect(env.depth()).toBe(0);
		expect(env.locks).toEqual([true]);
		expect(env.stack.depth).toBe(2);
		expect(confirm.entry.isTop()).toBe(true);
		// Back does not reach it: it has no entry.
		expect(env.stack.busy).toBe(false);
		form.entry.release();
		expect(env.locks).toEqual([true]);
		confirm.entry.release();
		expect(env.locks).toEqual([true, false]);
		await env.stack.idle();
		expect(env.depth()).toBe(0);
		// A new overlay after the unwind owns an entry again.
		const next = overlay(env);
		await env.stack.idle();
		expect(env.depth()).toBe(1);
		next.entry.release();
		await env.stack.idle();
		expect(env.depth()).toBe(0);
	});

	it('an overlay opened while a navigation is in flight pushes its entry only once it settled', async () => {
		const env = setup();
		env.startNavigation();
		const a = overlay(env);
		await new Promise((resolve) => setTimeout(resolve, 5));
		// Shown at once (locked), but the router was not touched.
		expect(env.locks).toEqual([true]);
		expect(env.log).toEqual([]);
		env.finishNavigation();
		await env.stack.idle();
		expect(env.log).toEqual(['push1']);
		a.entry.release();
		await env.stack.idle();
		expect(env.depth()).toBe(0);
	});

	it('a back that resolves late while the router reports one entry fewer ends with one entry per overlay', async () => {
		const env = setup();
		const a = overlay(env);
		const b = overlay(env);
		await env.stack.idle();
		b.entry.release();
		// The pop is reported before `back` resolves (macrotask).
		env.stack.observe(1);
		await new Promise((resolve) => setTimeout(resolve, 5));
		await env.stack.idle();
		expect(env.depth()).toBe(1);
		expect(env.log.filter((entry) => entry === 'back')).toHaveLength(1);
		a.entry.release();
		await env.stack.idle();
		expect(env.depth()).toBe(0);
	});

	it('does not spin when the history cannot move', async () => {
		const stack = createOverlayStack({
			history: { push: async () => 0, back: async () => 0 },
			lock: () => undefined,
			settle: () => Promise.resolve(),
			ready: () => Promise.resolve()
		});
		stack.open({ canDismiss: () => true, dismiss: () => undefined });
		await stack.idle();
		expect(stack.depth).toBe(1);
	});
});
