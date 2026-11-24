import { describe, expect, it } from 'vitest';
import { newClient, newInvoice, newInvoiceItem, newTax, type Invoice, type InvoiceTax, type Tax } from '#lib/domain';
import {
	addPendingFiles,
	clampAmount,
	clientMatches,
	contactLine,
	currencyOptions,
	editorDocument,
	exchangeRateFor,
	locationLine,
	nextLine,
	rowStatus,
	sameCurrency,
	taxChoices,
	toggleTax,
	validOrEmpty
} from './rules';

const invoice = (overrides: Partial<Invoice> = {}): Invoice => ({ ...newInvoice(), ...overrides });
const tax = (overrides: Partial<Tax>): Tax => ({ ...newTax(), ...overrides });

describe('validOrEmpty (filter dates)', () => {
	it('accepts blank values and real ISO dates', () => {
		expect(validOrEmpty('')).toBe(true);
		expect(validOrEmpty('   ')).toBe(true);
		expect(validOrEmpty('2026-02-28')).toBe(true);
	});

	it('rejects partial or impossible dates', () => {
		expect(validOrEmpty('2026-02')).toBe(false);
		expect(validOrEmpty('2026-02-30')).toBe(false);
		expect(validOrEmpty('28/02/2026')).toBe(false);
	});
});

describe('rowStatus', () => {
	it('is unsaved only for the invoice open in the editor with changes', () => {
		const row = invoice({ id: 7 });
		expect(rowStatus(row, { invoice: invoice({ id: 7 }), isDirty: true })).toBe('unsaved');
		expect(rowStatus(row, { invoice: invoice({ id: 7 }), isDirty: false })).toBe('issued');
		expect(rowStatus(row, { invoice: invoice({ id: 8 }), isDirty: true })).toBe('issued');
	});

	it('never marks an invoice without id as unsaved', () => {
		expect(rowStatus(invoice(), { invoice: invoice(), isDirty: true })).toBe('issued');
	});
});

describe('editorDocument', () => {
	it('keeps only the lines with a description, trimmed', () => {
		const items = [
			{ ...newInvoiceItem(), description: '  Hosting ', unitPrice: 10 },
			{ ...newInvoiceItem(), description: '   ' }
		];
		const document = editorDocument(invoice({ invoiceNumber: '0001' }), items);
		expect(document.invoiceNumber).toBe('0001');
		expect(document.items.map((item) => item.description)).toEqual(['Hosting']);
	});
});

describe('currencies', () => {
	it('compares codes ignoring case and spaces', () => {
		expect(sameCurrency('usd', ' USD ')).toBe(true);
		expect(sameCurrency('USD', 'VES')).toBe(false);
	});

	it('lists the presets and adds the rate, account and invoice currencies once', () => {
		const options = currencyOptions(
			invoice({ currencyCode: 'BRL', currencySymbol: 'R$', rateCurrencyCode: 'usd', rateCurrencySymbol: '$' }),
			{ currencyCode: 'MXN', currencySymbol: '$' },
			(code) => `name ${code}`
		);
		expect(options.map((option) => option.code)).toEqual(['USD', 'VES', 'EUR', 'COP', 'ARS', 'GBP', 'MXN', 'BRL']);
		expect(options[0]).toEqual({ code: 'USD', symbol: '$', name: 'name USD', reference: true });
		expect(options.at(-1)).toEqual({ code: 'BRL', symbol: 'R$', name: 'BRL', reference: false });
		expect(options.filter((option) => option.reference)).toHaveLength(1);
	});

	it('uses 1 for the reference currency and the last rate (or 0) otherwise', () => {
		expect(exchangeRateFor('usd', 'USD', 36.5)).toBe(1);
		expect(exchangeRateFor('VES', 'USD', 36.5)).toBe(36.5);
		expect(exchangeRateFor('VES', 'USD', null)).toBe(0);
		expect(exchangeRateFor('VES', 'USD', undefined)).toBe(0);
	});
});

describe('clients', () => {
	const client = { ...newClient(), id: 1, name: 'Acme Corp', documentNumber: 'J-123', email: 'a@acme.io', phone: ' ', city: 'Caracas', address: ' Av. 1 ' };

	it('match the search by name or document number, ignoring case', () => {
		expect(clientMatches(client, '')).toBe(true);
		expect(clientMatches(client, '  acme ')).toBe(true);
		expect(clientMatches(client, 'j-12')).toBe(true);
		expect(clientMatches(client, 'globex')).toBe(false);
	});

	it('show the non-blank contact fields and location', () => {
		expect(contactLine(client)).toBe('a@acme.io  ·  Caracas');
		expect(locationLine(client)).toBe('Av. 1, Caracas');
		expect(locationLine({ ...client, address: '', city: '' })).toBe('');
	});
});

describe('taxChoices', () => {
	const iva = tax({ id: 1, name: 'IVA', rate: 16, active: true });
	const igtf = tax({ id: 2, name: 'IGTF', rate: 3, active: true });
	const old = tax({ id: 3, name: 'Old', rate: 5, active: false });

	it('offers the active catalog taxes with the rate applied on the invoice', () => {
		const applied: InvoiceTax[] = [{ id: 10, taxId: 1, name: 'IVA', rate: 12 }];
		const { catalog, extra } = taxChoices([iva, igtf, old], applied);
		expect(catalog).toEqual([
			{ tax: iva, on: true, rate: 12, changed: true },
			{ tax: igtf, on: false, rate: 3, changed: false }
		]);
		expect(extra).toEqual([]);
	});

	it('keeps applied taxes that are no longer in the active catalog apart', () => {
		const applied: InvoiceTax[] = [
			{ id: 11, taxId: 3, name: 'Old', rate: 5 },
			{ id: 12, taxId: null, name: 'Manual', rate: 1 }
		];
		const { extra } = taxChoices([iva, old], applied);
		expect(extra.map((choice) => choice.index)).toEqual([0, 1]);
	});

	it('toggles a catalog tax on and off', () => {
		const on = toggleTax([], iva);
		expect(on).toEqual([{ id: null, taxId: 1, name: 'IVA', rate: 16 }]);
		expect(toggleTax(on, iva)).toEqual([]);
	});
});

describe('nextLine (Enter in a description)', () => {
	it('moves to the next line and adds one after the last', () => {
		expect(nextLine(0, 3)).toEqual({ focus: 1, add: false });
		expect(nextLine(2, 3)).toEqual({ focus: 3, add: true });
	});
});

describe('addPendingFiles', () => {
	it('appends new files and skips the ones already pending', () => {
		const a = new File(['a'], 'a.pdf', { lastModified: 1 });
		const sameA = new File(['a'], 'a.pdf', { lastModified: 1 });
		const b = new File(['bb'], 'b.pdf', { lastModified: 2 });
		expect(addPendingFiles([a], [sameA, b])).toEqual([a, b]);
	});
});

describe('clampAmount', () => {
	it('keeps typed amounts within zero and the maximum', () => {
		expect(clampAmount(2.5, 10)).toBe(2.5);
		expect(clampAmount(-1, 10)).toBe(0);
		expect(clampAmount(11, 10)).toBe(10);
		expect(clampAmount(null, 10)).toBe(0);
		expect(clampAmount(Number.NaN, 10)).toBe(0);
	});
});
