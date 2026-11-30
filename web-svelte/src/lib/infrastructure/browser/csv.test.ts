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
		taxes: [{ id: null, taxId: 1, key: 't1', name: 'IVA', rate: 16 }]
	};

	it('writes one row per line in the active language with a BOM', () => {
		const csv = invoicesCsv([invoice], [client], 'USD', (key, params) => text('es', key, params));
		const rows = csv.replace('\u{feff}', '').trimEnd().split('\r\n');
		expect(csv.startsWith('\u{feff}')).toBe(true);
		expect(rows).toHaveLength(3);
		expect(rows[0]).toContain('Total en USD');
		expect(rows[1]).toBe(
			'0001,2026-11-21,"ACME, C.A.",RIF J-1,a,2,50.00,100.00,200.00,IVA 16%: 32.00,32.00,232.00,0.00,232.00,USD,1,USD,232.00,"Dijo ""gracias"""'
		);
		const english = invoicesCsv([invoice], [client], 'EUR', (key, params) => text('en', key, params));
		expect(english).toContain('Total in EUR');
		expect(english.split('\r\n')[1].split(',').at(-2)).toBe('');
	});

	it('adds the withholdings total and the net due after the total', () => {
		const withheld = { ...invoice, withholdings: [{ id: null, withholdingId: 1, name: 'ISLR', rate: 2, base: 'subtotal' as const }] };
		const es = (key: string, params?: Record<string, string>) => text('es', key, params);
		const en = (key: string, params?: Record<string, string>) => text('en', key, params);
		const row = invoicesCsv([withheld], [client], 'USD', es).replace('\u{feff}', '').split('\r\n')[1];
		expect(row).toContain('232.00,4.00,228.00,USD');
		expect(invoicesCsv([withheld], [client], 'USD', es)).toContain('Total retenciones,Neto a pagar');
		expect(invoicesCsv([withheld], [client], 'USD', en)).toContain('Withholdings total,Net due');
	});

	it('keeps the Cliente header for issued and uses Proveedor / Supplier for received', () => {
		const es = (key: string, params?: Record<string, string>) => text('es', key, params);
		const en = (key: string, params?: Record<string, string>) => text('en', key, params);
		const header = (csv: string) => csv.replace('\u{feff}', '').split('\r\n')[0].split(',');
		expect(header(invoicesCsv([invoice], [client], 'USD', es))[2]).toBe('Cliente');
		expect(header(invoicesCsv([invoice], [client], 'USD', es, 'issued'))[2]).toBe('Cliente');
		expect(header(invoicesCsv([invoice], [client], 'USD', es, 'received'))[2]).toBe('Proveedor');
		expect(header(invoicesCsv([invoice], [client], 'USD', en, 'received'))[2]).toBe('Supplier');
		const received = invoicesCsv([invoice], [client], 'USD', es, 'received').split('\r\n');
		const issued = invoicesCsv([invoice], [client], 'USD', es).split('\r\n');
		expect(received[0].split(',').length).toBe(issued[0].split(',').length);
		expect(received[1]).toBe(issued[1]);
	});

	it('suggests safe PDF file names', () => {
		expect(pdfFileName('factura', '000001')).toBe('factura-000001.pdf');
		expect(pdfFileName('invoice', 'A/7 b')).toBe('invoice-A_7_b.pdf');
	});
});
