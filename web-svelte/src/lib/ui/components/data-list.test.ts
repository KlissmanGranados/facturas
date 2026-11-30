import { describe, expect, it } from 'vitest';
import { cardLayout, rowTap, type CardColumn } from './data-list';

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
