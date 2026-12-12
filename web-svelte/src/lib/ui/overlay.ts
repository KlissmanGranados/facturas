/**
 * The stack of open overlays (modals, bottom sheets): the one owner of which
 * overlay is on top, of the page scroll lock and of the history entries that let
 * the system Back button close an overlay.
 *
 * History model. Every open overlay owns one history entry, anonymous and
 * positional: the entry at depth `n` belongs to the n-th overlay of the stack
 * whoever that is at the moment. So the stack only has to keep the number of
 * entries equal to the number of overlays:
 *   - opening pushes one entry, closing by any other means than Back pops one;
 *   - Back pops one entry by itself, and the overlay on top is asked to close;
 *     one that stays open (busy, undismissable, asking «discard?») gets its
 *     entry pushed again;
 *   - a navigation unwinds every entry before it goes on.
 * A single worker applies the difference between the two numbers one history
 * operation at a time, so rapid open/close, nested overlays and a Back that
 * arrives while code closes an overlay all settle on a truthful history.
 *
 * Known limits (not handled here):
 *   - After a reload with an overlay open one stale entry for the same page is left in the history,
 *     because the router does not restore shallow state: the first Back seems to do nothing.
 *   - On iOS Safari the scroll lock relies on `overflow: hidden` on the root plus
 *     `overscroll-behavior: contain` on the overlay bodies; it has not been tested on a device.
 *
 * The unit knows nothing about the browser: the history, the scroll lock and
 * the "wait for the UI to apply a change" step are injected (see overlay-browser).
 */

export interface OverlayHandle {
	/**
	 * Higher layers sit above lower ones whatever the order they opened in (a
	 * confirmation over a form). Defaults to 0.
	 */
	layer?: number;
	/** False while the overlay must stay open (undismissable, or busy). */
	canDismiss(): boolean;
	/** Asks the overlay to close the way the user would (it may ask first). */
	dismiss(): void;
}

export interface OverlayEntry {
	/** Whether this overlay is the one the keyboard belongs to. */
	isTop(): boolean;
	/** The overlay is gone (unmounted): frees its history entry. Idempotent. */
	release(): void;
}

export interface OverlayHistory {
	/** Adds the entry of depth `depth`. Resolves with the depth the router is at afterwards. */
	push(depth: number): Promise<number>;
	/** Goes back one entry. Resolves with the depth the router is at afterwards. */
	back(): Promise<number>;
}

export interface OverlayEnv {
	history: OverlayHistory;
	/** Called with true when the first overlay opens and false when the last one is gone. */
	lock(locked: boolean): void;
	/** Resolves once the UI applied what the last call changed (for example a Svelte tick). */
	settle(): Promise<void>;
	/**
	 * Resolves once the router has no navigation in flight. A shallow push replaces the router's
	 * navigation, so an entry is never pushed before this resolves (the overlay itself shows at once).
	 */
	ready(): Promise<void>;
}

export interface OverlayStack {
	open(handle: OverlayHandle): OverlayEntry;
	/** Number of open overlays. */
	readonly depth: number;
	/** The router reports the depth of the history entry it is at (page state). */
	observe(depth: number): void;
	/** Resolves when no history operation is pending. */
	idle(): Promise<void>;
	/** A navigation is starting: forgets every overlay and takes their entries out of the history. */
	unwind(): Promise<void>;
	/** Whether a navigation should wait for `unwind`: overlays open or history entries pending. */
	readonly busy: boolean;
}

export function createOverlayStack(env: OverlayEnv): OverlayStack {
	interface Item {
		handle: OverlayHandle;
		layer: number;
		/** False once a navigation took the history entry: the overlay stays (lock, keyboard) without one. */
		owns: boolean;
	}

	const items: Item[] = [];
	/** History entries that exist for overlays: where the router is. */
	let actual = 0;
	/** The router went somewhere the overlays did not ask for (Back, Forward). */
	let moved = false;
	let working: Promise<void> | null = null;

	/** The overlays that own a history entry. */
	const owners = () => items.filter((item) => item.owns);

	function lockChanged(before: number) {
		if (before === 0 && items.length > 0) env.lock(true);
		if (before > 0 && items.length === 0) env.lock(false);
	}

	async function closeAbove(): Promise<void> {
		await env.settle();
		// The user went back over the entries above `actual`: their overlays are asked to close, topmost first.
		while (owners().length > actual) {
			const top = owners().pop()!;
			if (!top.handle.canDismiss()) return;
			const count = owners().length;
			top.handle.dismiss();
			await env.settle();
			// It stayed (asking, refusing): its entry is pushed again below.
			if (owners().length >= count) return;
		}
	}

	async function pump(): Promise<void> {
		let stalled = 0;
		for (;;) {
			if (moved) {
				moved = false;
				await closeAbove();
				continue;
			}
			const before = actual;
			try {
				const wanted = owners().length;
				if (actual < wanted) {
					await env.ready();
					// What changed while the router was busy decides again.
					if (owners().length <= actual) continue;
					actual = await env.history.push(actual + 1);
				} else if (actual > wanted) actual = await env.history.back();
				else return;
			} catch {
				return;
			}
			// A history that does not move would spin: give up and let the next change retry.
			stalled = actual === before ? stalled + 1 : 0;
			if (stalled >= 2) return;
		}
	}

	function kick(): void {
		if (working) return;
		working = pump().finally(() => {
			working = null;
		});
	}

	return {
		open(handle) {
			const item: Item = { handle, layer: handle.layer ?? 0, owns: true };
			const before = items.length;
			// After the last item of the same or a lower layer.
			let at = items.length;
			while (at > 0 && items[at - 1].layer > item.layer) at--;
			items.splice(at, 0, item);
			lockChanged(before);
			kick();
			return {
				isTop: () => items[items.length - 1] === item,
				release() {
					const index = items.indexOf(item);
					if (index < 0) return;
					const count = items.length;
					items.splice(index, 1);
					lockChanged(count);
					kick();
				}
			};
		},
		get depth() {
			return items.length;
		},
		get busy() {
			return owners().length > 0 || actual > 0 || working !== null;
		},
		observe(depth) {
			// While the worker runs, its own operations report where the router is.
			if (working || depth === actual) return;
			actual = depth;
			moved = true;
			kick();
		},
		async idle() {
			while (working) await working;
		},
		async unwind() {
			// Still mounted overlays keep the lock and the keyboard until they release; only their entries go.
			for (const item of items) item.owns = false;
			kick();
			while (working) await working;
		}
	};
}
