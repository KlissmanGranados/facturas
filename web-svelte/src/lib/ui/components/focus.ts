/** Elements a keyboard user can tab to inside a dialog. */
export const FOCUSABLE_SELECTOR = [
	'a[href]',
	'button:not([disabled])',
	'input:not([disabled]):not([type="hidden"])',
	'select:not([disabled])',
	'textarea:not([disabled])',
	'[tabindex]:not([tabindex="-1"])'
].join(',');

/**
 * Index to focus after a Tab (or Shift+Tab) press so focus cycles inside a
 * container. `current` is the index of the focused element, or -1 when focus
 * is outside the list. Returns -1 when there is nothing focusable.
 */
export function nextFocusIndex(count: number, current: number, backwards: boolean): number {
	if (count <= 0) return -1;
	if (current < 0) return backwards ? count - 1 : 0;
	return backwards ? (current - 1 + count) % count : (current + 1) % count;
}
