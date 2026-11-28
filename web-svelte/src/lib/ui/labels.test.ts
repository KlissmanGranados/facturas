import { describe, expect, it } from 'vitest';
import { invoiceStatusLabel } from './labels';

describe('invoiceStatusLabel', () => {
	it('reads "Cobrada" for a paid receivable and keeps "Pagada" for a paid payable', () => {
		expect(invoiceStatusLabel('PAGADA', 'issued')).toBe('Cobrada');
		expect(invoiceStatusLabel('PAGADA', 'received')).toBe('Pagada');
	});

	it('keeps the other labels', () => {
		expect(invoiceStatusLabel('PENDIENTE', 'issued')).toBe('Pendiente');
		expect(invoiceStatusLabel('PENDIENTE', 'received')).toBe('Por pagar');
		expect(invoiceStatusLabel('ANULADA', 'issued')).toBe('Anulada');
	});
});
