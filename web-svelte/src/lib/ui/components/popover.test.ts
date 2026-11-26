import { describe, expect, it } from 'vitest';
import { placePopover } from './popover';

const viewport = { width: 400, height: 600 };
const size = { width: 200, height: 150 };

describe('placePopover', () => {
	it('opens below, right-aligned to the trigger', () => {
		const result = placePopover({ top: 100, bottom: 130, left: 300, right: 340 }, size, viewport);
		expect(result).toMatchObject({ top: 134, left: 140, openUp: false });
	});

	it('flips upwards when there is no room below', () => {
		const result = placePopover({ top: 500, bottom: 530, left: 300, right: 340 }, size, viewport);
		expect(result.openUp).toBe(true);
		expect(result.top).toBe(500 - 4 - 150);
	});

	it('limits the height to the side with more room', () => {
		const result = placePopover({ top: 100, bottom: 130, left: 300, right: 340 }, { width: 200, height: 900 }, viewport);
		expect(result.openUp).toBe(false);
		expect(result.maxHeight).toBe(600 - 130 - 4 - 8);
	});

	it('uses the left edge when right-aligning would overflow to the left', () => {
		const result = placePopover({ top: 100, bottom: 130, left: 10, right: 50 }, size, viewport);
		expect(result.left).toBe(10);
	});

	it('clamps inside the viewport horizontally', () => {
		const result = placePopover({ top: 100, bottom: 130, left: 390, right: 430 }, size, viewport);
		expect(result.left).toBe(400 - 200 - 8);
		const narrow = placePopover({ top: 0, bottom: 20, left: 0, right: 20 }, { width: 500, height: 50 }, viewport);
		expect(narrow.left).toBe(8);
	});
});
