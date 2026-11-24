import { describe, expect, it } from 'vitest';
import { newClient, newInvoice, newInvoiceItem } from '#lib/domain';
import { text } from '#lib/i18n/catalog';
import { invoicesCsv } from './csv';
import { pdfFileName } from './files';

describe('CSV export', () => {
	const client = { ...newClient(), id: 3, name: 'ACME, C.A.', documentNumber: 'J-1' };
	const invoice = {
		...newInvoice(),
		id: 1,
		invoiceNumber: '0001',
		date: '2026-11-21',
		clientId: 3,
		notes: 'Dijo "gracias"',
		items: [
			{ ...newInvoiceItem(), description: 'a', quantity: 2, unitPrice: 50 },
			{ ...newInvoiceItem(), description: 'b', quantity: 1, unitPrice: 100 }
		],
		taxes: [{ id: null, taxId: 1, name: 'IVA', rate: 16 }]
	};

	it('writes one row per line in the active language with a BOM', () => {
		const csv = invoicesCsv([invoice], [client], 'USD', (key, params) => text('es', key, params));
		const rows = csv.replace('\u{feff}', '').trimEnd().split('\r\n');
		expect(csv.startsWith('\u{feff}')).toBe(true);
		expect(rows).toHaveLength(3);
		expect(rows[0]).toContain('Total en USD');
		expect(rows[1]).toBe(
			'0001,2026-11-21,"ACME, C.A.",RIF J-1,a,2,50.00,100.00,200.00,IVA 16%: 32.00,32.00,232.00,USD,1,USD,232.00,"Dijo ""gracias"""'
		);
		const english = invoicesCsv([invoice], [client], 'EUR', (key, params) => text('en', key, params));
		expect(english).toContain('Total in EUR');
		expect(english.split('\r\n')[1].split(',').at(-2)).toBe('');
	});

	it('suggests safe PDF file names', () => {
		expect(pdfFileName('factura', '000001')).toBe('factura-000001.pdf');
		expect(pdfFileName('invoice', 'A/7 b')).toBe('invoice-A_7_b.pdf');
	});
});
