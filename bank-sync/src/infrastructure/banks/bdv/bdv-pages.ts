// How far to read BDV's last-movements table, kept apart from the browser so
// the rule is testable: stop at the page that holds the last reference the
// backend already stored, otherwise read to the end.

import type { BdvRow } from './bdv-format.ts';

/** The movements table as pages, newest movement first. */
export interface Pager {
	/** Rows on the page shown now. */
	current(): Promise<BdvRow[]>;
	/** Whether rows exist beyond the current page. */
	hasMore(): Promise<boolean>;
	/** Switches to the largest page size (back on page one) and returns its rows. */
	enlarge(): Promise<BdvRow[]>;
	/** Moves to the next page and returns its rows; undefined on the last page. */
	next(): Promise<BdvRow[] | undefined>;
}

export interface Collected {
	rows: BdvRow[];
	/** True when every row was read (the reference was not found or not given). */
	reachedEnd: boolean;
}

const DEFAULT_MAX_PAGES = 20;

/**
 * Whole pages are returned: a reference can repeat (a payment and its fee),
 * so the rest of the page that holds it is kept and the backend's
 * fingerprints drop what it already has.
 */
export async function collectUntil(
	pager: Pager,
	lastReference: string | undefined,
	maxPages = DEFAULT_MAX_PAGES
): Promise<Collected> {
	const holds = (rows: BdvRow[]): boolean =>
		lastReference !== undefined && rows.some((row) => row.reference === lastReference);

	const first = await pager.current();
	if (holds(first)) {
		return { rows: first, reachedEnd: false };
	}
	if (!(await pager.hasMore())) {
		return { rows: first, reachedEnd: true };
	}
	let page = await pager.enlarge();
	const rows = [...page];
	for (let pages = 1; !holds(page); pages++) {
		if (pages >= maxPages) {
			throw new Error(`The movements table has more than ${maxPages} pages`);
		}
		const next = await pager.next();
		if (!next) {
			return { rows, reachedEnd: true };
		}
		page = next;
		rows.push(...page);
	}
	return { rows, reachedEnd: false };
}

/**
 * Runs `load` until it yields a value, waiting `delaysMs[n]` before each new
 * try; undefined when every try came back empty. Errors are not retried.
 */
export async function loadWithRetries<T>(
	load: (attempt: number) => Promise<T | undefined>,
	delaysMs: readonly number[],
	sleep: (ms: number) => Promise<void>
): Promise<T | undefined> {
	for (let attempt = 1; ; attempt++) {
		const loaded = await load(attempt);
		if (loaded !== undefined || attempt > delaysMs.length) {
			return loaded;
		}
		await sleep(delaysMs[attempt - 1]);
	}
}
