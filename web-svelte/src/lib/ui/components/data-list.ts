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

/** What a tap on a phone card does: taps that start on a control inside it (such as the "⋯" menu) are left to that control. */
export function cardTap(state: { phone: boolean; selecting: boolean; hasRowClick: boolean; fromControl: boolean }): 'toggle' | 'open' | 'none' {
	if (state.fromControl) return 'none';
	return rowTap(state);
}

export type SortDirection = 'asc' | 'desc';
/** The active sort of a list: null keeps the order the rows came in. */
export type SortState = { id: string; direction: SortDirection } | null;

/** Header click cycle of a column: ascending, descending, then back to the original order. */
export function nextSort(state: SortState, id: string): SortState {
	if (!state || state.id !== id) return { id, direction: 'asc' };
	return state.direction === 'asc' ? { id, direction: 'desc' } : null;
}

export type SortValue = string | number | null | undefined;

/** Stable sort of a copy of the rows; empty values go last in both directions. Without a sort the same array comes back. */
export function sortRows<R>(rows: R[], state: SortState, value: (row: R) => SortValue): R[] {
	if (!state) return rows;
	const sign = state.direction === 'asc' ? 1 : -1;
	const empty = (v: SortValue) => v === null || v === undefined || v === '';
	return rows
		.map((row, index) => ({ row, index, v: value(row) }))
		.sort((a, b) => {
			if (empty(a.v) || empty(b.v)) return empty(a.v) === empty(b.v) ? a.index - b.index : empty(a.v) ? 1 : -1;
			const order =
				typeof a.v === 'number' && typeof b.v === 'number' ? a.v - b.v : String(a.v).localeCompare(String(b.v), undefined, { numeric: true, sensitivity: 'base' });
			return order !== 0 ? order * sign : a.index - b.index;
		})
		.map((entry) => entry.row);
}

/** Sorts the full result set by the column of the active sort; the order given is kept without a sort or when the column is not sortable. */
export function sortByColumn<R>(rows: R[], state: SortState, columns: { id: string; sortValue?: (row: R) => SortValue }[]): R[] {
	const column = state ? columns.find((candidate) => candidate.id === state.id) : undefined;
	return column?.sortValue ? sortRows(rows, state, column.sortValue) : rows;
}
