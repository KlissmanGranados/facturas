import { describe, expect, it } from 'vitest';
import { Selection } from './selection.svelte';

const loaded = (ids: number[]) => {
	const selection = new Selection();
	selection.reset(ids);
	return selection;
};

describe('invoice selection', () => {
	it('toggles rows and the master state follows', () => {
		const selection = loaded([1, 2, 3]);
		expect(selection.state).toBe('none');
		selection.toggle(2);
		expect(selection.state).toBe('partial');
		expect(selection.count).toBe(1);
		selection.toggle(1);
		selection.toggle(3);
		expect(selection.state).toBe('all');
		selection.toggle(3);
		expect(selection.isSelected(3)).toBe(false);
	});

	it('selects every result with the master, then none', () => {
		const selection = loaded([1, 2]);
		selection.toggleAll();
		expect(selection.ids()).toEqual([1, 2]);
		selection.toggleAll();
		expect(selection.count).toBe(0);
	});

	it('keeps result order, drops vanished ids on sync and clears on reset', () => {
		const selection = loaded([3, 1, 2]);
		selection.toggle(2);
		selection.toggle(3);
		expect(selection.ids()).toEqual([3, 2]);
		selection.sync([2, 4]);
		expect(selection.ids()).toEqual([2]);
		selection.reset([2]);
		expect(selection.count).toBe(0);
	});

	it('ignores unknown ids and is never "all" when empty', () => {
		const selection = loaded([]);
		selection.toggle(9);
		expect(selection.count).toBe(0);
		expect(selection.state).toBe('none');
	});
});
