import { AppError } from '#lib/application/errors';
import { parseDate, type InvoiceWithholding } from '#lib/domain';

export type TaxUnitResult = { status: 'ok'; value: number } | { status: 'unavailable' } | { status: 'failed' };

/** Fetches the U.T. in force on a date, once per date; a date without one is `unavailable`, never 0. */
export class TaxUnitResolver {
	private readonly cache = new Map<string, TaxUnitResult>();

	constructor(private readonly lookup: (date: string) => Promise<{ value: number }>) {}

	async resolve(date: string): Promise<TaxUnitResult> {
		const known = this.cache.get(date);
		if (known) return known;
		try {
			const result: TaxUnitResult = { status: 'ok', value: (await this.lookup(date)).value };
			this.cache.set(date, result);
			return result;
		} catch (error) {
			if (error instanceof AppError && error.hasCode('tax_unit.unavailable')) {
				const result: TaxUnitResult = { status: 'unavailable' };
				this.cache.set(date, result);
				return result;
			}
			return { status: 'failed' };
		}
	}
}

/** Whether the date is a real calendar date the U.T. can be asked for. */
export const lookupDate = (date: string): boolean => parseDate(date) !== null;

const fromTaxUnit = (item: InvoiceWithholding) => item.subtrahendKind === 'tax_unit_factor';

/**
 * Whether the preview must resolve the U.T.: always for a draft or a changed date, and for a loaded
 * document only for a line that has no stored value (one just ticked).
 */
export function needsTaxUnit(withholdings: InvoiceWithholding[], keepStored: boolean): boolean {
	return withholdings.some((item) => fromTaxUnit(item) && (!keepStored || item.taxUnitValue == null));
}

/**
 * The lines with the U.T. the preview uses (null clears it). With `keepStored` (the document is loaded
 * and its date is unchanged) a line keeps the value the server stored: the one it holds, or the one
 * recorded in `stored` by line id after the date was changed and put back. Returns the same list when
 * nothing changes.
 */
export function applyTaxUnit(withholdings: InvoiceWithholding[], value: number | null, keepStored: boolean, stored: ReadonlyMap<number, number | null> = new Map()): InvoiceWithholding[] {
	let changed = false;
	const next = withholdings.map((item) => {
		if (!fromTaxUnit(item)) return item;
		const saved = keepStored && item.id != null ? stored.get(item.id) : undefined;
		const target = saved !== undefined ? saved : keepStored && item.taxUnitValue != null ? item.taxUnitValue : value;
		if ((item.taxUnitValue ?? null) === target) return item;
		changed = true;
		return { ...item, taxUnitValue: target };
	});
	return changed ? next : withholdings;
}
