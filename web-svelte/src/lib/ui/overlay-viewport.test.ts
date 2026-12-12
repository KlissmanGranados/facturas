import { describe, expect, it } from 'vitest';
import { createWidthChange } from './overlay-viewport';

describe('createWidthChange', () => {
	it('ignores a resize that only changes the height (address bar, virtual keyboard)', () => {
		const changed = createWidthChange(390);
		expect(changed(390)).toBe(false);
		expect(changed(390)).toBe(false);
	});

	it('reports a change of width once and compares the next call with the new width', () => {
		const changed = createWidthChange(390);
		expect(changed(844)).toBe(true);
		expect(changed(844)).toBe(false);
		expect(changed(390)).toBe(true);
	});
});
