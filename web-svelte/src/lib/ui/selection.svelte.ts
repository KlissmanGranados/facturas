import { SvelteSet } from 'svelte/reactivity';

export type MasterState = 'none' | 'partial' | 'all';

/** Invoices checked in the current results (every page), kept in result order. */
export class Selection {
	private available = $state<number[]>([]);
	/** The ids in `available` are the first of a longer set (the server's cap): any id may be ticked, and none is judged gone. */
	private capped = $state(false);
	private readonly selected = new SvelteSet<number>();
	/** Phone selection mode: cards show their checkbox and a tap toggles them. */
	selecting = $state(false);

	enter(): void {
		this.selecting = true;
	}

	/** Leaves the selection mode and drops what was selected. */
	exit(): void {
		this.selecting = false;
		this.selected.clear();
	}

	/** New results from a new search: nothing stays selected. */
	reset(ids: Iterable<number> = [], capped = false): void {
		this.available = [...ids];
		this.capped = capped;
		this.selected.clear();
		this.selecting = false;
	}

	/**
	 * The same search, read again (another page, a refresh): keeps the selected ids that are still present. When `capped` the
	 * ids are only the first of the set, so an id outside them is not known to be gone and stays selected (`remove` drops one
	 * that is known to be).
	 */
	sync(ids: Iterable<number>, capped = false): void {
		this.available = [...ids];
		this.capped = capped;
		if (capped) return;
		const present = new Set(this.available);
		for (const id of [...this.selected]) if (!present.has(id)) this.selected.delete(id);
	}

	/** Drops an id known to be gone (a deleted note). */
	remove(id: number): void {
		this.selected.delete(id);
	}

	toggle(id: number): void {
		if (this.selected.has(id)) this.selected.delete(id);
		else if (this.capped || this.available.includes(id)) this.selected.add(id);
	}

	/** Selects every result, or none when all of them were already selected. */
	toggleAll(): void {
		if (this.state === 'all') this.selected.clear();
		else for (const id of this.available) this.selected.add(id);
	}

	isSelected(id: number): boolean {
		return this.selected.has(id);
	}

	get count(): number {
		return this.selected.size;
	}

	get state(): MasterState {
		if (this.selected.size === 0) return 'none';
		return this.available.length > 0 && this.available.every((id) => this.selected.has(id)) ? 'all' : 'partial';
	}

	/** Selected ids in result order, then the ones ticked outside a capped list. */
	ids(): number[] {
		const listed = new Set(this.available);
		return [...this.available.filter((id) => this.selected.has(id)), ...[...this.selected].filter((id) => !listed.has(id))];
	}
}
