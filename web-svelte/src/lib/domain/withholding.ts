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
	/** Optional amount in VES subtracted from the withholding; null/0 = none. */
	subtrahend?: number | null;
	isDefault: boolean;
	active: boolean;
}

export function newWithholding(): Withholding {
	return { id: null, name: '', rate: 0, base: DEFAULT_WITHHOLDING_BASE, subtrahend: null, isDefault: false, active: true };
}

/** A copy of a catalog withholding stored on an invoice. */
export interface InvoiceWithholding {
	id: number | null;
	withholdingId: number | null;
	name: string;
	rate: number;
	base: WithholdingBase;
	/** VES amount snapshot; converted with the invoice's own rate. */
	subtrahend?: number | null;
}

export function toInvoiceWithholding(withholding: Withholding): InvoiceWithholding {
	return {
		id: null,
		withholdingId: withholding.id,
		name: withholding.name,
		rate: withholding.rate,
		base: withholding.base,
		subtrahend: withholding.subtrahend ?? null
	};
}

/** The currency the subtrahend is stated in; the backend contract. */
export const SUBTRAHEND_CURRENCY = 'VES';

/** The invoice currencies that decide how the VES subtrahend converts. */
export interface RateContext {
	currencyCode: string;
	rateCurrencyCode: string;
	/** Invoice-currency units per 1 rate-currency unit. */
	exchangeRate: number;
}

const isVes = (code: string) => code.trim().toUpperCase() === SUBTRAHEND_CURRENCY;

export function hasSubtrahend(withholding: Pick<InvoiceWithholding, 'subtrahend'>): boolean {
	return (withholding.subtrahend ?? 0) > 0;
}

/** The invoice has VES as its currency or as its rate currency, so a subtrahend converts. */
export function subtrahendConvertible(context: RateContext): boolean {
	return isVes(context.currencyCode) || isVes(context.rateCurrencyCode);
}

/** The subtrahend in the invoice currency, unrounded; null when there is none or it cannot be converted. */
export function subtrahendConvertedRaw(withholding: Pick<InvoiceWithholding, 'subtrahend'>, context: RateContext): number | null {
	if (!hasSubtrahend(withholding)) return null;
	const value = withholding.subtrahend as number;
	if (isVes(context.currencyCode)) return value;
	if (isVes(context.rateCurrencyCode)) return value * context.exchangeRate;
	return null;
}

/** As `subtrahendConvertedRaw`, rounded to cents (what is shown). */
export function subtrahendConverted(withholding: Pick<InvoiceWithholding, 'subtrahend'>, context: RateContext): number | null {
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
