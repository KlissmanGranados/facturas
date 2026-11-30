/** Where a column goes in the compact phone card of a DataList. */
export type CardSlot = 'title' | 'subtitle' | 'meta' | 'amount' | 'badge' | 'hidden';

export interface CardColumn {
	id: string;
	cardSlot?: CardSlot;
}

export interface CardLayout<C extends CardColumn> {
	/** True when at least one column opted in; otherwise the card keeps one row per column. */
	compact: boolean;
	title: C[];
	subtitle: C[];
	badge: C[];
	meta: C[];
	amount: C[];
}

/** Groups the columns by card slot (column order kept); `hidden` and unslotted columns are dropped. */
export function cardLayout<C extends CardColumn>(columns: C[]): CardLayout<C> {
	const pick = (slot: CardSlot) => columns.filter((column) => column.cardSlot === slot);
	return {
		compact: columns.some((column) => column.cardSlot !== undefined),
		title: pick('title'),
		subtitle: pick('subtitle'),
		badge: pick('badge'),
		meta: pick('meta'),
		amount: pick('amount')
	};
}

/** What tapping a row does: toggle it in phone selection mode, open it when the list has a row handler. */
export function rowTap(state: { phone: boolean; selecting: boolean; hasRowClick: boolean }): 'toggle' | 'open' | 'none' {
	if (state.phone && state.selecting) return 'toggle';
	return state.hasRowClick ? 'open' : 'none';
}
