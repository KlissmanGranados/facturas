import { describe, expect, it } from 'vitest';
import { cardLayout, cardTap, nextSort, rowTap, sortByColumn, sortRows, type CardColumn, type SortState } from './data-list';

const col = (id: string, extra: Partial<CardColumn> = {}): CardColumn => ({ id, ...extra });

describe('cardLayout', () => {
	it('is not compact when no column declares a card slot', () => {
		expect(cardLayout([col('a'), col('b')]).compact).toBe(false);
	});

	it('groups columns by slot keeping column order', () => {
		const layout = cardLayout([
			col('date', { cardSlot: 'meta' }),
			col('number', { cardSlot: 'title' }),
			col('client', { cardSlot: 'subtitle' }),
			col('status', { cardSlot: 'badge' }),
			col('total', { cardSlot: 'amount' }),
			col('extra', { cardSlot: 'meta' })
		]);
		expect(layout.compact).toBe(true);
		expect(layout.title.map((c) => c.id)).toEqual(['number']);
		expect(layout.subtitle.map((c) => c.id)).toEqual(['client']);
		expect(layout.badge.map((c) => c.id)).toEqual(['status']);
		expect(layout.meta.map((c) => c.id)).toEqual(['date', 'extra']);
		expect(layout.amount.map((c) => c.id)).toEqual(['total']);
	});

	it('drops hidden columns and columns without a slot', () => {
		const layout = cardLayout([col('a', { cardSlot: 'title' }), col('b', { cardSlot: 'hidden' }), col('c')]);
		expect(layout.title.map((c) => c.id)).toEqual(['a']);
		expect(layout.meta).toEqual([]);
		expect(layout.subtitle).toEqual([]);
	});
});

describe('rowTap', () => {
	it('toggles the row while selecting on a phone, whatever the row click does', () => {
		expect(rowTap({ phone: true, selecting: true, hasRowClick: true })).toBe('toggle');
		expect(rowTap({ phone: true, selecting: true, hasRowClick: false })).toBe('toggle');
	});

	it('opens the row otherwise when it has a click handler', () => {
		expect(rowTap({ phone: true, selecting: false, hasRowClick: true })).toBe('open');
		expect(rowTap({ phone: false, selecting: true, hasRowClick: true })).toBe('open');
	});

	it('does nothing without a handler outside selection mode', () => {
		expect(rowTap({ phone: false, selecting: false, hasRowClick: false })).toBe('none');
	});
});

describe('cardTap', () => {
	const base = { phone: true, selecting: false, hasRowClick: true, fromControl: false };

	it('ignores taps that come from a control inside the card, such as the more menu', () => {
		expect(cardTap({ ...base, fromControl: true })).toBe('none');
		expect(cardTap({ ...base, selecting: true, fromControl: true })).toBe('none');
	});

	it('opens the card from its body and toggles it in selection mode', () => {
		expect(cardTap(base)).toBe('open');
		expect(cardTap({ ...base, selecting: true })).toBe('toggle');
	});

	it('does nothing on a card without an open handler', () => {
		expect(cardTap({ ...base, hasRowClick: false })).toBe('none');
	});
});

describe('nextSort', () => {
	it('cycles a column ascending, descending, none', () => {
		let state: SortState = null;
		state = nextSort(state, 'total');
		expect(state).toEqual({ id: 'total', direction: 'asc' });
		state = nextSort(state, 'total');
		expect(state).toEqual({ id: 'total', direction: 'desc' });
		expect(nextSort(state, 'total')).toBeNull();
	});

	it('starts another column ascending', () => {
		expect(nextSort({ id: 'total', direction: 'desc' }, 'date')).toEqual({ id: 'date', direction: 'asc' });
	});
});

describe('sortRows', () => {
	const rows = [
		{ id: 1, name: 'Zeta', total: 30, date: '2026-03-01' },
		{ id: 2, name: 'alfa', total: 10, date: '2026-01-15' },
		{ id: 3, name: 'Álamo', total: 30, date: '2026-02-10' },
		{ id: 4, name: 'beta', total: null, date: '2026-02-10' }
	];

	it('keeps the original order when there is no sort', () => {
		expect(sortRows(rows, null, () => 0)).toBe(rows);
		expect(sortRows(rows, null, () => 0).map((r) => r.id)).toEqual([1, 2, 3, 4]);
	});

	it('sorts numbers ascending and descending, empty values last, stable on ties', () => {
		const asc = sortRows(rows, { id: 'total', direction: 'asc' }, (r) => r.total);
		expect(asc.map((r) => r.id)).toEqual([2, 1, 3, 4]);
		const desc = sortRows(rows, { id: 'total', direction: 'desc' }, (r) => r.total);
		expect(desc.map((r) => r.id)).toEqual([1, 3, 2, 4]);
	});

	it('sorts dates as text and names with locale compare', () => {
		expect(sortRows(rows, { id: 'date', direction: 'asc' }, (r) => r.date).map((r) => r.id)).toEqual([2, 3, 4, 1]);
		expect(sortRows(rows, { id: 'name', direction: 'asc' }, (r) => r.name).map((r) => r.id)).toEqual([3, 2, 4, 1]);
	});

	it('does not mutate the input', () => {
		const copy = [...rows];
		sortRows(rows, { id: 'total', direction: 'desc' }, (r) => r.total);
		expect(rows).toEqual(copy);
	});
});

describe('sortByColumn', () => {
	const all = Array.from({ length: 30 }, (_, index) => ({ id: index, n: (index * 7) % 30 }));
	const columns = [{ id: 'n', sortValue: (r: { n: number }) => r.n }, { id: 'plain' }];

	it('orders the whole result set, so a later page slice holds the right rows', () => {
		const ordered = sortByColumn(all, { id: 'n', direction: 'asc' }, columns);
		expect(ordered.slice(25, 30).map((r) => r.n)).toEqual([25, 26, 27, 28, 29]);
		expect(sortByColumn(all, { id: 'n', direction: 'desc' }, columns).slice(0, 3).map((r) => r.n)).toEqual([29, 28, 27]);
	});

	it('keeps the order given without a sort or for a column that is not sortable', () => {
		expect(sortByColumn(all, null, columns)).toBe(all);
		expect(sortByColumn(all, { id: 'plain', direction: 'asc' }, columns)).toBe(all);
		expect(sortByColumn(all, { id: 'gone', direction: 'asc' }, columns)).toBe(all);
	});
});
