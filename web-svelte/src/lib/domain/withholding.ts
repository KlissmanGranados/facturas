import { roundMoney } from './money';

/** What a withholding is computed on; the wire values are the backend contract. */
export const WITHHOLDING_BASES = ['subtotal', 'taxes'] as const;
export type WithholdingBase = (typeof WITHHOLDING_BASES)[number];
export const DEFAULT_WITHHOLDING_BASE: WithholdingBase = 'subtotal';

/** Unknown or missing values read as the subtotal. */
export function parseWithholdingBase(value: string): WithholdingBase {
	const lower = value.trim().toLowerCase();
	return WITHHOLDING_BASES.find((base) => base === lower) ?? DEFAULT_WITHHOLDING_BASE;
}

export interface Withholding {
	id: number | null;
	name: string;
	rate: number;
	base: WithholdingBase;
	isDefault: boolean;
	active: boolean;
}

export function newWithholding(): Withholding {
	return { id: null, name: '', rate: 0, base: DEFAULT_WITHHOLDING_BASE, isDefault: false, active: true };
}

/** A copy of a catalog withholding stored on an invoice. */
export interface InvoiceWithholding {
	id: number | null;
	withholdingId: number | null;
	name: string;
	rate: number;
	base: WithholdingBase;
}

export function toInvoiceWithholding(withholding: Withholding): InvoiceWithholding {
	return { id: null, withholdingId: withholding.id, name: withholding.name, rate: withholding.rate, base: withholding.base };
}

/** `subtotalBase` and `taxesBase` are the invoice subtotal and taxes total. */
export function withholdingAmount(withholding: InvoiceWithholding, subtotalBase: number, taxesBase: number): number {
	const base = withholding.base === 'taxes' ? taxesBase : subtotalBase;
	return roundMoney((base * withholding.rate) / 100);
}
