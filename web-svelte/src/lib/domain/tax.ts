import { roundMoney, type AmountsVersion } from './money';

export interface Tax {
	id: number | null;
	name: string;
	rate: number;
	isDefault: boolean;
	active: boolean;
	/** How many invoices use the tax, as the server counts them; absent on a draft. */
	invoiceCount?: number;
}

export function newTax(): Tax {
	return { id: null, name: '', rate: 0, isDefault: false, active: true };
}

/** A copy of a catalog tax stored on an invoice. */
export interface InvoiceTax {
	id: number | null;
	taxId: number | null;
	/** Document-local key (t1, t2...), unique per document; withholdings on one tax point to it. */
	key: string;
	name: string;
	rate: number;
}

/** The first `t<n>` (n from 1) not used by `taxes`. */
export function nextTaxKey(taxes: Pick<InvoiceTax, 'key'>[]): string {
	const used = new Set(taxes.map((tax) => tax.key));
	let n = 1;
	while (used.has(`t${n}`)) n++;
	return `t${n}`;
}

/** The catalog tax as a document line; `existing` are the lines already on the document. */
export function toInvoiceTax(tax: Tax, existing: Pick<InvoiceTax, 'key'>[] = []): InvoiceTax {
	return { id: null, taxId: tax.id, key: nextTaxKey(existing), name: tax.name, rate: tax.rate };
}

export function taxAmount(tax: InvoiceTax, base: number, version: AmountsVersion): number {
	return roundMoney(version, (base * tax.rate) / 100);
}

/** Rounded amount of each tax line by key, on the subtotal `base`. */
export function taxAmountsByKey(taxes: InvoiceTax[], base: number, version: AmountsVersion): Map<string, number> {
	return new Map(taxes.map((tax) => [tax.key, taxAmount(tax, base, version)]));
}
