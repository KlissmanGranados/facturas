import { roundMoney } from './money';

export interface Tax {
	id: number | null;
	name: string;
	rate: number;
	isDefault: boolean;
	active: boolean;
}

export function newTax(): Tax {
	return { id: null, name: '', rate: 0, isDefault: false, active: true };
}

/** A copy of a catalog tax stored on an invoice. */
export interface InvoiceTax {
	id: number | null;
	taxId: number | null;
	name: string;
	rate: number;
}

export function toInvoiceTax(tax: Tax): InvoiceTax {
	return { id: null, taxId: tax.id, name: tax.name, rate: tax.rate };
}

export function taxAmount(tax: InvoiceTax, base: number): number {
	return roundMoney((base * tax.rate) / 100);
}
