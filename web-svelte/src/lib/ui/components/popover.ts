export interface Box {
	top: number;
	left: number;
	right: number;
	bottom: number;
}

export interface Size {
	width: number;
	height: number;
}

export interface PopoverPlacement {
	top: number;
	left: number;
	/** Height the list may use; scrolls when its content is taller. */
	maxHeight: number;
	openUp: boolean;
}

/**
 * Position of a fixed popover against its trigger, kept inside the viewport:
 * it opens below, flips upwards when there is more room above, aligns its
 * right edge to the trigger and falls back to the left edge (then clamps)
 * when it would overflow horizontally.
 */
export function placePopover(anchor: Box, size: Size, viewport: Size, gap = 4, margin = 8): PopoverPlacement {
	const below = Math.max(viewport.height - anchor.bottom - gap - margin, 0);
	const above = Math.max(anchor.top - gap - margin, 0);
	const openUp = size.height > below && above > below;
	const maxHeight = openUp ? above : below;
	const height = Math.min(size.height, maxHeight);
	const top = openUp ? anchor.top - gap - height : anchor.bottom + gap;

	const width = Math.min(size.width, viewport.width - margin * 2);
	let left = anchor.right - width;
	if (left < margin) left = anchor.left;
	left = Math.min(Math.max(left, margin), viewport.width - width - margin);
	return { top, left, maxHeight, openUp };
}
