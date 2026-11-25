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
	/** Optional amount subtracted from the withholding, in its own currency; null/0 = none. */
	subtrahend?: number | null;
	subtrahendCurrencyCode?: string | null;
	subtrahendCurrencySymbol?: string | null;
	isDefault: boolean;
	active: boolean;
}

/** Currency the catalog form starts with for a new subtrahend. */
export const DEFAULT_SUBTRAHEND_CURRENCY = ['VES', 'Bs'] as const;

export function newWithholding(): Withholding {
	return { id: null, name: '', rate: 0, base: DEFAULT_WITHHOLDING_BASE, subtrahend: null, subtrahendCurrencyCode: DEFAULT_SUBTRAHEND_CURRENCY[0], subtrahendCurrencySymbol: DEFAULT_SUBTRAHEND_CURRENCY[1], isDefault: false, active: true };
}

/** A copy of a catalog withholding stored on an invoice. */
export interface InvoiceWithholding {
	id: number | null;
	withholdingId: number | null;
	name: string;
	rate: number;
	base: WithholdingBase;
	/** Snapshot of the subtrahend in its own currency; converted with the invoice's own rate. */
	subtrahend?: number | null;
	subtrahendCurrencyCode?: string | null;
	subtrahendCurrencySymbol?: string | null;
}

export function toInvoiceWithholding(withholding: Withholding): InvoiceWithholding {
	return {
		id: null,
		withholdingId: withholding.id,
		name: withholding.name,
		rate: withholding.rate,
		base: withholding.base,
		subtrahend: withholding.subtrahend ?? null,
		subtrahendCurrencyCode: withholding.subtrahendCurrencyCode ?? null,
		subtrahendCurrencySymbol: withholding.subtrahendCurrencySymbol ?? null
	};
}

/** The invoice currencies that decide how a subtrahend converts. */
export interface RateContext {
	currencyCode: string;
	rateCurrencyCode: string;
	/** Invoice-currency units per 1 rate-currency unit. */
	exchangeRate: number;
}

type SubtrahendFields = Pick<InvoiceWithholding, 'subtrahend' | 'subtrahendCurrencyCode'>;

const sameCode = (a: string, b: string) => a.trim().toUpperCase() === b.trim().toUpperCase();

export function hasSubtrahend(withholding: Pick<InvoiceWithholding, 'subtrahend'>): boolean {
	return (withholding.subtrahend ?? 0) > 0;
}

/** The subtrahend is in the invoice currency or in its rate currency, so it converts. */
export function subtrahendConvertible(withholding: SubtrahendFields, context: RateContext): boolean {
	const code = withholding.subtrahendCurrencyCode ?? '';
	return code.trim() !== '' && (sameCode(code, context.currencyCode) || sameCode(code, context.rateCurrencyCode));
}

/** The subtrahend in the invoice currency, unrounded; null when there is none or it cannot be converted. */
export function subtrahendConvertedRaw(withholding: SubtrahendFields, context: RateContext): number | null {
	if (!hasSubtrahend(withholding) || !subtrahendConvertible(withholding, context)) return null;
	const value = withholding.subtrahend as number;
	const code = withholding.subtrahendCurrencyCode as string;
	return sameCode(code, context.currencyCode) ? value : value * context.exchangeRate;
}

/** As `subtrahendConvertedRaw`, rounded to cents (what is shown). */
export function subtrahendConverted(withholding: SubtrahendFields, context: RateContext): number | null {
	const raw = subtrahendConvertedRaw(withholding, context);
	return raw === null ? null : roundMoney(raw);
}

/**
 * `subtotalBase` and `taxesBase` are the invoice subtotal and taxes total.
 * With a `context`, the converted subtrahend is subtracted (floor 0), rounding once at the end.
 */
export function withholdingAmount(
	withholding: InvoiceWithholding,
	subtotalBase: number,
	taxesBase: number,
	context?: RateContext
): number {
	const base = withholding.base === 'taxes' ? taxesBase : subtotalBase;
	const converted = context ? (subtrahendConvertedRaw(withholding, context) ?? 0) : 0;
	return Math.max(0, roundMoney((base * withholding.rate) / 100 - converted));
}
