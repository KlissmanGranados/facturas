export const MAX_GAZETTE_LENGTH = 200;

export type TaxUnitSource = 'seed' | 'manual';

/** One value of the Venezuelan Unidad Tributaria (Bs) and the date it starts to apply. */
export interface TaxUnit {
	id: number;
	/** `YYYY-MM-DD` calendar date. */
	validFrom: string;
	value: number;
	gazetteRef: string | null;
	source: TaxUnitSource;
	createdAt: string;
}

/** What an administrator enters; the value is null while the field is empty. */
export interface NewTaxUnit {
	validFrom: string;
	value: number | null;
	gazetteRef: string;
}

/** Server error codes of an invalid entry, shown next to the form. */
export const TAX_UNIT_FORM_CODES = ['tax_unit.date_duplicated', 'tax_unit.value_invalid', 'tax_unit.gazette_too_long'] as const;

/** Values are added or deleted from the Administration context only; business accounts just read the history. */
export function canManageTaxUnits(context: 'business' | 'admin' | undefined): boolean {
	return context === 'admin';
}

/** i18n key of the first problem the server would reject, or null. */
export function validateTaxUnit(draft: NewTaxUnit): string | null {
	if (draft.validFrom.trim() === '') return 'tax_units.err_date';
	if (draft.value === null || !Number.isFinite(draft.value) || draft.value <= 0) return 'tax_units.err_value';
	if ([...draft.gazetteRef.trim()].length > MAX_GAZETTE_LENGTH) return 'tax_units.err_gazette';
	return null;
}

/** The entry with the greatest `validFrom` not after `date`, or null (never a made-up zero). */
export function currentTaxUnit(units: TaxUnit[], date: string): TaxUnit | null {
	let best: TaxUnit | null = null;
	for (const unit of units) {
		if (unit.validFrom <= date && (best === null || unit.validFrom > best.validFrom)) best = unit;
	}
	return best;
}
