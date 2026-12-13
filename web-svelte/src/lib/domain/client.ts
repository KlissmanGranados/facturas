export const DOCUMENT_TYPE_RIF = 'RIF';
export const DOCUMENT_TYPE_ID_CARD = 'Cédula';
export const DOCUMENT_TYPE_NIT = 'NIT';
export const DOCUMENT_TYPE_PASSPORT = 'Pasaporte';
export const DOCUMENT_TYPES = [
	DOCUMENT_TYPE_RIF,
	DOCUMENT_TYPE_ID_CARD,
	DOCUMENT_TYPE_NIT,
	DOCUMENT_TYPE_PASSPORT
] as const;

export interface Client {
	id: number | null;
	name: string;
	documentType: string;
	documentNumber: string;
	email: string;
	billingEmail: string;
	phone: string;
	address: string;
	city: string;
	/** How many invoices the client has, as the server counts them; absent on a draft. */
	invoiceCount?: number;
}

export function newClient(): Client {
	return {
		id: null,
		name: '',
		documentType: DOCUMENT_TYPE_RIF,
		documentNumber: '',
		email: '',
		billingEmail: '',
		phone: '',
		address: '',
		city: ''
	};
}

/** Mirrors the backend `is_plausible_email`: `user@domain.tld`, no whitespace. */
export function isPlausibleEmail(email: string): boolean {
	const at = email.indexOf('@');
	if (at < 1) return false;
	const domain = email.slice(at + 1);
	return domain.includes('.') && !domain.startsWith('.') && !domain.endsWith('.') && !/\s/.test(email);
}

/** The billing email is optional; when filled it must be plausible. */
export function isBillingEmailValid(value: string): boolean {
	const email = value.trim();
	return email === '' || isPlausibleEmail(email);
}
