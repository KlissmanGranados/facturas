import { describe, expect, it } from 'vitest';
import { cardLayout, type CardColumn } from './data-list';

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
