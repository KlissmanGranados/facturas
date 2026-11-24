import { describe, expect, it } from 'vitest';
import { newClient, type Client } from '#lib/domain';
import { dash, filterClients, pageRange } from './clients';

const client = (fields: Partial<Client>): Client => ({ ...newClient(), ...fields });

const clients = [
	client({ id: 1, name: 'Acme', documentType: 'RIF', documentNumber: 'J-1', email: 'info@acme.com', city: 'Maracaibo', phone: '0414' }),
	client({ id: 2, name: 'Beta', documentType: 'Cédula', documentNumber: 'V-22', email: '', city: 'Caracas', phone: '0261-555' })
];

describe('client list', () => {
	it('searches name, document, email, city and phone ignoring case', () => {
		expect(filterClients(clients, '  ACME ', '').map((c) => c.id)).toEqual([1]);
		expect(filterClients(clients, 'v-22', '').map((c) => c.id)).toEqual([2]);
		expect(filterClients(clients, '@acme', '').map((c) => c.id)).toEqual([1]);
		expect(filterClients(clients, 'caracas', '').map((c) => c.id)).toEqual([2]);
		expect(filterClients(clients, '555', '').map((c) => c.id)).toEqual([2]);
		expect(filterClients(clients, '', '').map((c) => c.id)).toEqual([1, 2]);
	});

	it('filters by document type', () => {
		expect(filterClients(clients, '', 'Cédula').map((c) => c.id)).toEqual([2]);
		expect(filterClients(clients, 'acme', 'Cédula')).toEqual([]);
	});

	it('clamps the page to the last one', () => {
		expect(pageRange(0, 3, 25)).toEqual({ page: 0, start: 0, end: 0 });
		expect(pageRange(60, 0, 25)).toEqual({ page: 0, start: 0, end: 25 });
		expect(pageRange(60, 9, 25)).toEqual({ page: 2, start: 50, end: 60 });
		expect(pageRange(50, 2, 25)).toEqual({ page: 1, start: 25, end: 50 });
	});

	it('shows a dash for blank values', () => {
		expect(dash('  ')).toBe('—');
		expect(dash('Caracas')).toBe('Caracas');
	});
});
