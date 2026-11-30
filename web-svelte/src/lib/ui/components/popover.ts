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

/** Context key under which `Menu` tells its items whether they render inside the phone bottom sheet. */
export const SHEET_CONTEXT = Symbol('menu-sheet');

/** Viewport width below which row menus become a bottom sheet (matches the 640px layout break). */
export const PHONE_QUERY = 'max-width: 639px';

export interface SheetContext {
	readonly active: boolean;
}

/**
 * Best-effort heading for a row's action sheet when the caller gave none: the
 * row's `data-row-title`, else its main link and first bold text (for a note,
 * its number and client).
 */
export function rowTitle(trigger: Element | null | undefined): string {
	const row = trigger?.closest('[data-row-title], tr, li, article');
	if (!row) return '';
	const explicit = row.getAttribute('data-row-title');
	if (explicit) return explicit;
	const pieces = [row.querySelector('.btn-link')?.textContent, row.querySelector('strong')?.textContent];
	return [...new Set(pieces.map((text) => (text ?? '').replace(/\s+/g, ' ').trim()).filter(Boolean))].join(' · ');
}
