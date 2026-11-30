import { SvelteSet } from 'svelte/reactivity';

export type MasterState = 'none' | 'partial' | 'all';

/** Invoices checked in the current results (every page), kept in result order. */
export class Selection {
	private available = $state<number[]>([]);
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
	reset(ids: Iterable<number> = []): void {
		this.available = [...ids];
		this.selected.clear();
		this.selecting = false;
	}

	/** The same search reloaded: keeps the selected ids that are still present. */
	sync(ids: Iterable<number>): void {
		this.available = [...ids];
		const present = new Set(this.available);
		for (const id of [...this.selected]) if (!present.has(id)) this.selected.delete(id);
	}

	toggle(id: number): void {
		if (this.selected.has(id)) this.selected.delete(id);
		else if (this.available.includes(id)) this.selected.add(id);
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
		return this.selected.size === this.available.length ? 'all' : 'partial';
	}

	/** Selected ids in result order. */
	ids(): number[] {
		return this.available.filter((id) => this.selected.has(id));
	}
}
