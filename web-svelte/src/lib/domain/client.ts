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
	phone: string;
	address: string;
	city: string;
}

export function newClient(): Client {
	return {
		id: null,
		name: '',
		documentType: DOCUMENT_TYPE_RIF,
		documentNumber: '',
		email: '',
		phone: '',
		address: '',
		city: ''
	};
}
