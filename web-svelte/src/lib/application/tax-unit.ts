import { validateTaxUnit, type NewTaxUnit, type TaxUnit } from '#lib/domain';
import type { TaxUnitPort } from './ports';

/** A draft the client already knows the server would reject; `message` is the i18n key. */
export class TaxUnitDraftError extends Error {
	constructor(readonly key: string) {
		super(key);
		this.name = 'TaxUnitDraftError';
	}
}

/** The Unidad Tributaria registry: anyone reads it, writes are administrator only (the server enforces it). */
export class TaxUnitService {
	constructor(private readonly port: TaxUnitPort) {}

	all(): Promise<TaxUnit[]> {
		return this.port.listTaxUnits();
	}

	/** The value in force on `date` (`YYYY-MM-DD`); rejected when the date precedes the first entry. */
	taxUnitOn(date: string): Promise<TaxUnit> {
		return this.port.taxUnitOn(date);
	}

	async add(draft: NewTaxUnit): Promise<TaxUnit> {
		const problem = validateTaxUnit(draft);
		if (problem) throw new TaxUnitDraftError(problem);
		return this.port.createTaxUnit(draft);
	}

	remove(taxUnitId: number): Promise<void> {
		return this.port.deleteTaxUnit(taxUnitId);
	}
}
