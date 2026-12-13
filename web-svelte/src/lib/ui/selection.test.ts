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

describe('selection of a capped id list', () => {
	it('ticks a row outside the ids, and it survives syncs of the same capped set', () => {
		const selection = loaded([1, 2, 3]);
		selection.sync([1, 2, 3], true);
		selection.toggle(900);
		expect(selection.isSelected(900)).toBe(true);
		selection.sync([2, 3, 4], true);
		selection.sync([3, 4, 5], true);
		expect(selection.isSelected(900)).toBe(true);
		expect(selection.count).toBe(1);
		selection.toggle(900);
		expect(selection.isSelected(900)).toBe(false);
	});

	it('without a cap a selected id missing from the new ids is dropped', () => {
		const selection = loaded([1, 2, 3]);
		selection.sync([1, 2, 3], false);
		selection.toggle(2);
		selection.sync([1, 3], false);
		expect(selection.count).toBe(0);
	});

	it('select all takes exactly the ids it was given, and the extras stay listed after them', () => {
		const selection = loaded([]);
		selection.sync([5, 4], true);
		selection.toggleAll();
		expect(selection.ids()).toEqual([5, 4]);
		selection.toggle(900);
		expect(selection.ids()).toEqual([5, 4, 900]);
		expect(selection.state).toBe('all');
	});

	it('a deleted note leaves the selection even when the ids are capped', () => {
		const selection = loaded([]);
		selection.sync([1], true);
		selection.toggle(900);
		selection.remove(900);
		expect(selection.count).toBe(0);
	});

	it('still ignores unknown ids when the list is complete', () => {
		const selection = loaded([1]);
		selection.sync([1], false);
		selection.toggle(9);
		expect(selection.count).toBe(0);
	});
});

describe('selection mode', () => {
	it('starts off, enters and exits keeping nothing selected on exit', () => {
		const selection = loaded([1, 2]);
		expect(selection.selecting).toBe(false);
		selection.enter();
		expect(selection.selecting).toBe(true);
		selection.toggle(1);
		expect(selection.count).toBe(1);
		selection.exit();
		expect(selection.selecting).toBe(false);
		expect(selection.count).toBe(0);
	});

	it('a new search leaves the selection mode', () => {
		const selection = loaded([1, 2]);
		selection.enter();
		selection.reset([3]);
		expect(selection.selecting).toBe(false);
	});

	it('a reload keeps the selection mode', () => {
		const selection = loaded([1, 2]);
		selection.enter();
		selection.sync([1, 2, 3]);
		expect(selection.selecting).toBe(true);
	});
});
