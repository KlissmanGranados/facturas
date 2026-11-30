import type { NewTaxUnit, TaxUnit } from '#lib/domain';

/* Wire shapes of the tax unit (U.T.) endpoints (snake_case JSON). */

export interface TaxUnitDto {
	id: number;
	valid_from: string;
	value: number;
	gazette_ref?: string | null;
	source: string;
	created_at: string;
}

export interface NewTaxUnitDto {
	valid_from: string;
	value: number;
	gazette_ref?: string;
}

export function toTaxUnit(dto: TaxUnitDto): TaxUnit {
	return {
		id: dto.id,
		validFrom: dto.valid_from,
		value: dto.value,
		gazetteRef: dto.gazette_ref ?? null,
		source: dto.source === 'seed' ? 'seed' : 'manual',
		createdAt: dto.created_at
	};
}

export function fromNewTaxUnit(draft: NewTaxUnit): NewTaxUnitDto {
	const gazette = draft.gazetteRef.trim();
	return { valid_from: draft.validFrom, value: draft.value ?? 0, ...(gazette ? { gazette_ref: gazette } : {}) };
}
