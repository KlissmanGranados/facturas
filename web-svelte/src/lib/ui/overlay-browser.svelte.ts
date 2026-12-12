import { goto } from '$app/navigation';
import { navigating, page } from '$app/state';
import { tick } from 'svelte';
import { createOverlayStack, type OverlayHistory } from './overlay';

/**
 * The overlay stack wired to the browser: SvelteKit's shallow routing for the
 * history entries (the router owns `history.state`, so entries are added with
 * `goto(..., { shallow: true, state })` and read back from `page.state`), a CSS
 * class on `<html>` for the scroll lock and Svelte's `tick` for settling.
 */

const depthNow = (): number => page.state.overlays ?? 0;

/** Resolves the pending `back()` once the router reports the earlier entry. */
let arrived: (() => void) | null = null;

const BACK_TIMEOUT_MS = 1000;

const history: OverlayHistory = {
	async push(depth) {
		try {
			await goto(page.url.href, { shallow: true, state: { overlays: depth } });
		} catch {
			// The router refused; the stack notices that the depth did not move.
		}
		return depthNow();
	},
	back() {
		// The router is already at the base (the user went back first): another Back would leave the page.
		if (depthNow() <= 0) return Promise.resolve(0);
		return new Promise<number>((resolve) => {
			const done = () => {
				clearTimeout(timer);
				arrived = null;
				resolve(depthNow());
			};
			// A history that cannot go back would never answer.
			const timer = setTimeout(done, BACK_TIMEOUT_MS);
			arrived = done;
			window.history.back();
		});
	}
};

const READY_POLL_MS = 25;
const READY_GIVE_UP_MS = 5000;

/** Resolves when the router has no navigation in flight (a shallow push would replace and drop it). */
function routerReady(): Promise<void> {
	return new Promise((resolve) => {
		const started = Date.now();
		const check = () => {
			if (navigating.to === null || Date.now() - started > READY_GIVE_UP_MS) resolve();
			else setTimeout(check, READY_POLL_MS);
		};
		check();
	});
}

/** Whether any overlay is open, readable by the UI (the stack itself is not reactive): follows the stack's lock. */
export const overlayState = $state({ open: false });

/**
 * Locks or unlocks the page scroll. Hiding the root's overflow removes a classic scrollbar and would widen the
 * page: when there was one, its gutter is kept (see theme.css), so the layout width never changes.
 */
function lockScroll(locked: boolean): void {
	const root = document.documentElement;
	root.classList.toggle('overlay-gutter', locked && window.innerWidth > root.clientWidth);
	root.classList.toggle('overlay-open', locked);
	overlayState.open = locked;
}

/** The one stack of open overlays of the app. */
export const overlays = createOverlayStack({
	history,
	lock: lockScroll,
	ready: routerReady,
	settle: async () => {
		await tick();
		await tick();
	}
});

/** Call once from the root layout: follows the history entry the router is at. */
export function followOverlayHistory(): void {
	$effect(() => {
		const depth = depthNow();
		arrived?.();
		overlays.observe(depth);
	});
}

let resumed: string | null = null;

/**
 * Call from `beforeNavigate`. A real navigation must not carry the overlays along,
 * and their history entries would end up under the new page: it is cancelled, the
 * overlays and their entries are taken away, `closeDialogs` clears what the app
 * keeps in state, and the same navigation is started again from the clean history.
 * Returns true when it took the navigation over.
 */
export function interceptNavigation(navigation: { type: string; shallow: boolean; to: { url: URL } | null; cancel: () => void }, closeDialogs: () => void): boolean {
	if (navigation.shallow || !navigation.to || !['link', 'goto', 'form'].includes(navigation.type)) return false;
	const target = navigation.to.url;
	if (resumed === target.href) {
		resumed = null;
		return false;
	}
	if (!overlays.busy) return false;
	navigation.cancel();
	void (async () => {
		await overlays.unwind();
		closeDialogs();
		await tick();
		resumed = target.href;
		await goto(target);
		resumed = null;
	})();
	return true;
}

/** Runs `go` once the history entries of closing overlays are settled (a redirect must not race a Back). */
export function afterOverlays(go: () => void): void {
	if (!overlays.busy) return go();
	void overlays.idle().then(go);
}
