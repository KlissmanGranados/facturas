import { roundMoney, roundMoneyNear, type AmountsVersion } from './money';
import type { InvoiceTax } from './tax';

/** What a withholding is computed on; the wire values are the backend contract. */
export const WITHHOLDING_BASES = ['subtotal', 'taxes', 'tax'] as const;
export type WithholdingBase = (typeof WITHHOLDING_BASES)[number];
export const DEFAULT_WITHHOLDING_BASE: WithholdingBase = 'subtotal';

/** Unknown or missing values read as the subtotal. */
export function parseWithholdingBase(value: string): WithholdingBase {
	const lower = value.trim().toLowerCase();
	return WITHHOLDING_BASES.find((base) => base === lower) ?? DEFAULT_WITHHOLDING_BASE;
}

/** How a withholding's subtrahend is computed; the wire values are the backend contract. */
export const SUBTRAHEND_KINDS = ['none', 'fixed', 'tax_unit_factor'] as const;
export type SubtrahendKind = (typeof SUBTRAHEND_KINDS)[number];

/** Factor of the ISLR subtrahend: `U.T. × rate % × 83,3334`. */
export const DEFAULT_TAX_UNIT_FACTOR = 83.3334;

/** The subtrahend of a line that predates the kind: an amount is fixed, otherwise none. */
export function inferSubtrahendKind(kind: string | null | undefined, subtrahend: number | null | undefined): SubtrahendKind {
	return SUBTRAHEND_KINDS.find((item) => item === kind) ?? ((subtrahend ?? 0) > 0 ? 'fixed' : 'none');
}

/** i18n key of why the factor is invalid (it must be finite and greater than 0), or null. */
export function validateSubtrahendFactor(factor: number | null | undefined): string | null {
	return factor != null && Number.isFinite(factor) && factor > 0 ? null : 'withholdings.err_factor';
}

/** `round(U.T. × (rate / 100) × factor)`, in bolivares: the same operations, in the same order, as the server. */
export function taxUnitSubtrahend(taxUnitValue: number, rate: number, factor: number, version: AmountsVersion): number {
	return roundMoney(version, taxUnitValue * (rate / 100) * factor);
}

export interface Withholding {
	id: number | null;
	name: string;
	rate: number;
	base: WithholdingBase;
	/** The catalog tax a `tax` base points to; null when it was deleted (edit the withholding) or for the other bases. */
	baseTaxId?: number | null;
	/** Optional amount subtracted from the withholding, in its own currency; null/0 = none. */
	subtrahend?: number | null;
	subtrahendCurrencyCode?: string | null;
	subtrahendCurrencySymbol?: string | null;
	/** Missing reads as `fixed` with an amount, else `none`. */
	subtrahendKind?: SubtrahendKind;
	/** Factor of `tax_unit_factor`; null for the other kinds. */
	subtrahendFactor?: number | null;
	isDefault: boolean;
	active: boolean;
	/** How many invoices use the withholding, as the server counts them; absent on a draft. */
	invoiceCount?: number;
}

/** Currency the catalog form starts with for a new subtrahend. */
export const DEFAULT_SUBTRAHEND_CURRENCY = ['VES', 'Bs'] as const;

export function newWithholding(): Withholding {
	return { id: null, name: '', rate: 0, base: DEFAULT_WITHHOLDING_BASE, baseTaxId: null, subtrahend: null, subtrahendCurrencyCode: DEFAULT_SUBTRAHEND_CURRENCY[0], subtrahendCurrencySymbol: DEFAULT_SUBTRAHEND_CURRENCY[1], subtrahendKind: 'none', subtrahendFactor: null, isDefault: false, active: true };
}

/** A copy of a catalog withholding stored on an invoice. */
export interface InvoiceWithholding {
	id: number | null;
	withholdingId: number | null;
	name: string;
	rate: number;
	base: WithholdingBase;
	/** Key of the document tax line a `tax` base is computed on. */
	baseTaxKey?: string | null;
	/** Snapshot of the subtrahend in its own currency; converted with the invoice's own rate. */
	subtrahend?: number | null;
	subtrahendCurrencyCode?: string | null;
	subtrahendCurrencySymbol?: string | null;
	subtrahendKind?: SubtrahendKind;
	/** Factor of `tax_unit_factor`; null for the other kinds. */
	subtrahendFactor?: number | null;
	/** The U.T. (Bs) in force on the issue date, snapshotted by the server or fetched by the editor; null while unknown. */
	taxUnitValue?: number | null;
}

/**
 * The key of the document tax line a catalog withholding on a tax applies to: the line whose `taxId`
 * is the catalog `baseTaxId`. Null when there is none (or `baseTaxId` is null): it cannot be applied.
 */
export function baseTaxKeyFor(withholding: Pick<Withholding, 'base' | 'baseTaxId'>, taxes: InvoiceTax[]): string | null {
	if (withholding.base !== 'tax' || withholding.baseTaxId == null) return null;
	return taxes.find((tax) => tax.taxId === withholding.baseTaxId)?.key ?? null;
}

/** Whether the catalog withholding can be put on a document with these tax lines. */
export function withholdingApplicable(withholding: Pick<Withholding, 'base' | 'baseTaxId'>, taxes: InvoiceTax[]): boolean {
	return withholding.base !== 'tax' || baseTaxKeyFor(withholding, taxes) !== null;
}

export function toInvoiceWithholding(withholding: Withholding, taxes: InvoiceTax[] = []): InvoiceWithholding {
	const kind = inferSubtrahendKind(withholding.subtrahendKind, withholding.subtrahend);
	return {
		id: null,
		withholdingId: withholding.id,
		name: withholding.name,
		rate: withholding.rate,
		base: withholding.base,
		baseTaxKey: baseTaxKeyFor(withholding, taxes),
		subtrahend: kind === 'fixed' ? (withholding.subtrahend ?? null) : null,
		subtrahendCurrencyCode: kind === 'fixed' ? (withholding.subtrahendCurrencyCode ?? null) : null,
		subtrahendCurrencySymbol: kind === 'fixed' ? (withholding.subtrahendCurrencySymbol ?? null) : null,
		subtrahendKind: kind,
		subtrahendFactor: kind === 'tax_unit_factor' ? (withholding.subtrahendFactor ?? DEFAULT_TAX_UNIT_FACTOR) : null,
		taxUnitValue: null
	};
}

/** The invoice currencies that decide how a subtrahend converts. */
export interface RateContext {
	/** The rounding rule of the invoice the amounts belong to. */
	amountsVersion: AmountsVersion;
	currencyCode: string;
	rateCurrencyCode: string;
	/** Invoice-currency units per 1 rate-currency unit. */
	exchangeRate: number;
}

type SubtrahendFields = Pick<InvoiceWithholding, 'rate' | 'subtrahend' | 'subtrahendCurrencyCode' | 'subtrahendCurrencySymbol' | 'subtrahendKind' | 'subtrahendFactor' | 'taxUnitValue'>;

/** Currency of a subtrahend from the U.T.: always bolivares. */
export const TAX_UNIT_SUBTRAHEND_CURRENCY = DEFAULT_SUBTRAHEND_CURRENCY;

/**
 * The subtrahend a line effectively has: one from the U.T. is computed from its `taxUnitValue` (none
 * while that is unknown), any other kind uses its own amount and currency.
 */
export function effectiveSubtrahend(withholding: SubtrahendFields, version: AmountsVersion): { subtrahend: number | null; code: string | null; symbol: string | null } {
	if (withholding.subtrahendKind === 'tax_unit_factor') {
		const { taxUnitValue: value, subtrahendFactor: factor } = withholding;
		if (value == null || factor == null || !Number.isFinite(value) || !Number.isFinite(factor)) return { subtrahend: null, code: null, symbol: null };
		return { subtrahend: taxUnitSubtrahend(value, withholding.rate, factor, version), code: TAX_UNIT_SUBTRAHEND_CURRENCY[0], symbol: TAX_UNIT_SUBTRAHEND_CURRENCY[1] };
	}
	if (withholding.subtrahendKind === 'none') return { subtrahend: null, code: null, symbol: null };
	return { subtrahend: withholding.subtrahend ?? null, code: withholding.subtrahendCurrencyCode ?? null, symbol: withholding.subtrahendCurrencySymbol ?? null };
}

const sameCode = (a: string, b: string) => a.trim().toUpperCase() === b.trim().toUpperCase();

export function hasSubtrahend(withholding: SubtrahendFields, version: AmountsVersion): boolean {
	return (effectiveSubtrahend(withholding, version).subtrahend ?? 0) > 0;
}

/** The subtrahend is in the invoice currency or in its rate currency, so it converts. */
export function subtrahendConvertible(withholding: SubtrahendFields, context: RateContext): boolean {
	const code = effectiveSubtrahend(withholding, context.amountsVersion).code ?? '';
	return code.trim() !== '' && (sameCode(code, context.currencyCode) || sameCode(code, context.rateCurrencyCode));
}

/** The subtrahend in the invoice currency, unrounded; null when there is none or it cannot be converted. */
export function subtrahendConvertedRaw(withholding: SubtrahendFields, context: RateContext): number | null {
	if (!hasSubtrahend(withholding, context.amountsVersion) || !subtrahendConvertible(withholding, context)) return null;
	const { subtrahend, code: currency } = effectiveSubtrahend(withholding, context.amountsVersion);
	const value = subtrahend as number;
	const code = currency as string;
	return sameCode(code, context.currencyCode) ? value : value * context.exchangeRate;
}

/** As `subtrahendConvertedRaw`, rounded to cents (what is shown). */
export function subtrahendConverted(withholding: SubtrahendFields, context: RateContext): number | null {
	const raw = subtrahendConvertedRaw(withholding, context);
	return raw === null ? null : roundMoney(context.amountsVersion, raw);
}

/**
 * `subtotalBase` and `taxesBase` are the invoice subtotal and taxes total; `taxAmounts` holds the
 * rounded amount of each tax line by key (base `tax`; a missing key counts as 0).
 * The converted subtrahend is subtracted (floor 0), rounding once at the end, with the rule of the `context`'s invoice.
 */
export function withholdingAmount(
	withholding: InvoiceWithholding,
	subtotalBase: number,
	taxesBase: number,
	context: RateContext,
	taxAmounts?: ReadonlyMap<string, number>
): number {
	const base =
		withholding.base === 'tax'
			? roundMoney(context.amountsVersion, taxAmounts?.get(withholding.baseTaxKey ?? '') ?? 0)
			: withholding.base === 'taxes'
				? taxesBase
				: subtotalBase;
	const gross = (base * withholding.rate) / 100;
	const deduction = subtrahendConvertedRaw(withholding, context);
	if (deduction === null) return Math.max(0, roundMoney(context.amountsVersion, gross));
	// Like the server's `InvoiceWithholding::amount`: the net is clamped at 0 and then rounded, and version 2 rounds it with
	// the larger of the two operands as its magnitude (an explicit comparison, not Math.max).
	const net = gross - deduction;
	const clamped = net > 0 ? net : 0;
	const magnitude = Math.abs(deduction) > Math.abs(gross) ? Math.abs(deduction) : Math.abs(gross);
	return roundMoneyNear(context.amountsVersion, clamped, magnitude);
}
