/**
 * Mobile browsers fire `resize` when the address bar collapses or the keyboard opens, and only the height changes
 * then. Returns a function that, given the current window width, says whether it differs from the last one seen.
 */
export function createWidthChange(initial: number): (width: number) => boolean {
	let last = initial;
	return (width) => {
		if (width === last) return false;
		last = width;
		return true;
	};
}
