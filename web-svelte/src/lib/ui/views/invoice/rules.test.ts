import { describe, expect, it } from 'vitest';
import { defaultSettings, newClient, newInvoice, newInvoiceItem, newTax, type Invoice, type InvoiceTax, type Tax, type Withholding } from '#lib/domain';
import {
	addPendingFiles,
	appliedSummary,
	attachmentsSummary,
	notesSummary,
	sectionExpanded,
	clampAmount,
	clientMatches,
	contactLine,
	draftInvoice,
	currencyOptions,
	editorDocument,
	exchangeRateFor,
	saveBlockedReason,
	saveBlockedReasonShown,
	subtrahendAlertVisible,
	taxUnitFormula,
	suggestionShown,
	locationLine,
	nextLine,
	numberEditable,
	supplierReferenceMissing,
	sheetParties,
	withholdingAgent,
	rowStatus,
	sameCurrency,
	taxChoices,
	toggleTax,
	toggleWithholding,
	removeTaxLine,
	withholdingBlockedReason,
	withholdingChoices,
	prefixedWithholdingName,
	baseTaxName,
	withholdingLabel,
	validOrEmpty,
	liveTotalText,
	lineAmounts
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
		expect(options.map((option) => option.code)).toEqual(['USD', 'VES', 'EUR', 'COP', 'ARS', 'GBP', 'USDT', 'MXN', 'BRL']);
		expect(options[0]).toEqual({ code: 'USD', symbol: '$', name: 'name USD', reference: true });
		expect(options.at(-1)).toEqual({ code: 'BRL', symbol: 'R$', name: 'BRL', reference: false });
		expect(options.filter((option) => option.reference)).toHaveLength(1);
	});

	it('uses 1 for the reference currency and the suggested rate (or 0 to type) otherwise', () => {
		expect(exchangeRateFor('usd', 'USD', 36.5)).toBe(1);
		expect(exchangeRateFor('VES', 'USD', 36.5)).toBe(36.5);
		expect(exchangeRateFor('VES', 'USD', null)).toBe(0);
		expect(exchangeRateFor('VES', 'USD', undefined)).toBe(0);
	});

	it('shows the suggestion line only while the field holds the suggested rate', () => {
		const suggestion = { rate: 36.5 };
		expect(suggestionShown(36.5, suggestion)).toBe(true);
		expect(suggestionShown(36.6, suggestion)).toBe(false);
		expect(suggestionShown(0, suggestion)).toBe(false);
		expect(suggestionShown(36.5, null)).toBe(false);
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
		const applied: InvoiceTax[] = [{ id: 10, taxId: 1, key: 't1', name: 'IVA', rate: 12 }];
		const { catalog, extra } = taxChoices([iva, igtf, old], applied);
		expect(catalog).toEqual([
			{ tax: iva, on: true, rate: 12, changed: true },
			{ tax: igtf, on: false, rate: 3, changed: false }
		]);
		expect(extra).toEqual([]);
	});

	it('keeps applied taxes that are no longer in the active catalog apart', () => {
		const applied: InvoiceTax[] = [
			{ id: 11, taxId: 3, key: 't1', name: 'Old', rate: 5 },
			{ id: 12, taxId: null, key: 't2', name: 'Manual', rate: 1 }
		];
		const { extra } = taxChoices([iva, old], applied);
		expect(extra.map((choice) => choice.index)).toEqual([0, 1]);
	});

	it('keeps every applied tax, with its own rate, when the catalog is empty or the row was deleted', () => {
		const applied: InvoiceTax[] = [{ id: 10, taxId: 99, key: 't1', name: 'IVA', rate: 16 }];
		for (const catalogRows of [[], [iva, igtf], [tax({ id: 99, rate: 15, active: false })]]) {
			const { catalog, extra } = taxChoices(catalogRows, applied);
			expect(extra).toEqual([{ tax: applied[0], index: 0 }]);
			expect(catalog.every((choice) => !choice.on)).toBe(true);
		}
		expect(applied[0].rate).toBe(16);
	});

	it('toggles a catalog tax on and off', () => {
		const on = toggleTax([], iva);
		expect(on).toEqual([{ id: null, taxId: 1, key: 't1', name: 'IVA', rate: 16 }]);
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

describe('draftInvoice (new invoice by direction)', () => {
	const settings = { currencyCode: 'VES', currencySymbol: 'Bs' };
	const taxes = [tax({ id: 1, name: 'IVA', rate: 16, active: true, isDefault: true }), tax({ id: 2, active: true })];

	it('issued: takes the suggested number, the account currency and the default taxes', () => {
		const draft = draftInvoice('issued', settings, taxes, '000008');
		expect(draft).toMatchObject({ direction: 'issued', invoiceNumber: '000008', currencyCode: 'VES', rateCurrencyCode: 'VES' });
		expect(draft.taxes.map((item) => item.taxId)).toEqual([1]);
	});

	it('received: takes the suggested payment-note number and starts without supplier reference', () => {
		const draft = draftInvoice('received', settings, taxes, '000008');
		expect(draft).toMatchObject({ direction: 'received', invoiceNumber: '000008', supplierReference: '', payment: null, status: 'PENDIENTE' });
	});

	it('never lets the user type the number: the server assigns it for both directions', () => {
		expect(numberEditable(invoice({ direction: 'received' }))).toBe(false);
		expect(numberEditable(invoice({ direction: 'issued' }))).toBe(false);
		expect(numberEditable(invoice({ direction: 'issued', fiscal: false }))).toBe(false);
	});

	it('requires the supplier reference only for payment notes', () => {
		expect(supplierReferenceMissing(invoice({ direction: 'received', supplierReference: '   ' }))).toBe(true);
		expect(supplierReferenceMissing(invoice({ direction: 'received', supplierReference: 'F-1' }))).toBe(false);
		expect(supplierReferenceMissing(invoice({ direction: 'issued', supplierReference: '' }))).toBe(false);
	});
});


describe('sheetParties (who is in the header and who is billed)', () => {
	const settings = { ...defaultSettings(), issuerName: ' Mi Empresa ', issuerDocument: 'J-1', issuerAddress: '', issuerPhone: '555', issuerEmail: '' };
	const supplier = { ...newClient(), id: 4, name: 'Proveedor SA', documentType: 'RIF', documentNumber: 'J-9', address: 'Calle 1', city: 'Caracas', phone: '', email: 'a@b.c' };

	it('issued: the account issues, the client is billed', () => {
		const { header, billTo } = sheetParties('issued', settings, supplier);
		expect(header).toEqual({ name: 'Mi Empresa', lines: ['J-1', '555'] });
		expect(billTo).toEqual({ name: 'Proveedor SA', lines: ['RIF J-9', 'Calle 1, Caracas', 'a@b.c'] });
	});

	it('received: the account pays from the header and the supplier is paid', () => {
		const { header, billTo } = sheetParties('received', settings, supplier);
		expect(header).toEqual({ name: 'Mi Empresa', lines: ['J-1', '555'] });
		expect(billTo).toEqual({ name: 'Proveedor SA', lines: ['RIF J-9', 'Calle 1, Caracas', 'a@b.c'] });
	});

	it('leaves a party without name when it is missing', () => {
		expect(sheetParties('received', { ...settings, issuerName: ' ' }, undefined)).toEqual({
			header: { name: null, lines: ['J-1', '555'] },
			billTo: { name: null, lines: [] }
		});
		expect(sheetParties('issued', { ...settings, issuerName: '' }, undefined).header.name).toBeNull();
	});
});

describe('withholdings in the editor', () => {
	const settings = { currencyCode: 'VES', currencySymbol: 'Bs' };
	const withholding = (fields: Partial<Withholding> = {}): Withholding => ({
		id: 1, name: 'Ret. IVA', rate: 75, base: 'taxes', isDefault: true, active: true, ...fields
	});

	it('preselects only active default withholdings on new invoices', () => {
		const subtotalBase = { base: 'subtotal' as const };
		const catalog = [withholding(subtotalBase), withholding({ id: 2, isDefault: false, ...subtotalBase }), withholding({ id: 3, active: false, ...subtotalBase })];
		const draft = draftInvoice('issued', settings, [], '1', catalog);
		expect(draft.withholdings.map((item) => item.withholdingId)).toEqual([1]);
		expect(draftInvoice('issued', settings, [], '1').withholdings).toEqual([]);
	});

	it('does not preselect a withholding on taxes unless a tax is preselected too', () => {
		const onTaxes = withholding();
		expect(draftInvoice('issued', settings, [], '1', [onTaxes]).withholdings).toEqual([]);
		const iva = tax({ id: 1, name: 'IVA', rate: 16, active: true, isDefault: true });
		const withTax = draftInvoice('issued', settings, [iva], '1', [onTaxes]);
		expect(withTax.taxes.map((item) => item.taxId)).toEqual([1]);
		expect(withTax.withholdings.map((item) => item.withholdingId)).toEqual([1]);
		const inactive = tax({ id: 1, rate: 16, active: false, isDefault: true });
		expect(draftInvoice('issued', settings, [inactive], '1', [onTaxes]).withholdings).toEqual([]);
	});

	it('toggles a withholding keeping its base and flags inactive applied ones', () => {
		const on = toggleWithholding([], withholding());
		expect(on).toEqual([{ id: null, withholdingId: 1, name: 'Ret. IVA', rate: 75, base: 'taxes', baseTaxKey: null, subtrahend: null, subtrahendCurrencyCode: null, subtrahendCurrencySymbol: null, subtrahendKind: 'none', subtrahendFactor: null, taxUnitValue: null }]);
		expect(toggleWithholding(on, withholding())).toEqual([]);
		const choices = withholdingChoices([withholding({ active: false })], on);
		expect(choices.catalog).toEqual([]);
		expect(choices.extra.map((item) => item.index)).toEqual([0]);
	});

	it('keeps every applied withholding, with its own rate, when the catalog row is inactive or deleted', () => {
		const applied = [{ id: 5, withholdingId: 99, name: 'Ret. IVA', rate: 75, base: 'taxes' as const, subtrahend: null, subtrahendCurrencyCode: null, subtrahendCurrencySymbol: null }];
		for (const catalogRows of [[], [withholding({ id: 99, rate: 100, active: false })]]) {
			const { catalog, extra } = withholdingChoices(catalogRows, applied);
			expect(catalog).toEqual([]);
			expect(extra).toEqual([{ withholding: applied[0], index: 0 }]);
		}
		const changed = withholdingChoices([withholding({ id: 99, rate: 100 })], applied);
		expect(changed.catalog).toEqual([{ withholding: withholding({ id: 99, rate: 100 }), on: true, rate: 75, changed: true }]);
		expect(changed.extra).toEqual([]);
	});

	it('labels the base of a withholding on taxes', () => {
		const t = (key: string, params?: Record<string, string | number>) => `${key}:${params?.percent}`;
		expect(withholdingLabel({ name: 'Ret. X', rate: 2, base: 'subtotal' }, t)).toBe('totals.withholding:2 %');
		expect(withholdingLabel({ name: 'Ret. X', rate: 75, base: 'taxes' }, t)).toBe('totals.withholding_taxes:75 %');
	});

	it('refuses to apply a withholding on a tax the document does not have', () => {
		const onIva = withholding({ base: 'tax', baseTaxId: 5 });
		expect(toggleWithholding([], onIva, [])).toEqual([]);
		expect(withholdingBlockedReason(onIva, [])).toBe('editor.withholding_tax_missing');
		expect(withholdingBlockedReason({ ...onIva, baseTaxId: null }, [])).toBe('editor.withholding_tax_deleted');
		const iva: InvoiceTax = { id: null, taxId: 5, key: 't3', name: 'IVA', rate: 16 };
		expect(withholdingBlockedReason(onIva, [iva])).toBeNull();
		expect(toggleWithholding([], onIva, [iva])).toMatchObject([{ base: 'tax', baseTaxKey: 't3' }]);
	});

	it('preselects a default withholding on a tax only with its tax, keyed to the tax line', () => {
		const onIva = withholding({ base: 'tax', baseTaxId: 1, isDefault: true });
		expect(draftInvoice('issued', settings, [], '1', [onIva]).withholdings).toEqual([]);
		const defaults = [tax({ id: 2, name: 'IGTF', isDefault: true, active: true }), tax({ id: 1, name: 'IVA', rate: 16, isDefault: true, active: true })];
		const draft = draftInvoice('issued', settings, defaults, '1', [onIva]);
		expect(draft.taxes.map((item) => item.key)).toEqual(['t1', 't2']);
		expect(draft.withholdings).toMatchObject([{ base: 'tax', baseTaxKey: 't2' }]);
	});

	it('removing a tax line removes the withholdings that depend on it', () => {
		const taxes: InvoiceTax[] = [
			{ id: null, taxId: 1, key: 't1', name: 'IVA', rate: 16 },
			{ id: null, taxId: 2, key: 't2', name: 'IGTF', rate: 3 }
		];
		const onIva = { id: null, withholdingId: 1, name: 'Ret. IVA', rate: 100, base: 'tax' as const, baseTaxKey: 't1' };
		const onSubtotal = { id: null, withholdingId: 2, name: 'Ret. ISLR', rate: 2, base: 'subtotal' as const, baseTaxKey: null };
		const result = removeTaxLine(taxes, [onIva, onSubtotal], 0);
		expect(result.taxes.map((item) => item.key)).toEqual(['t2']);
		expect(result.withholdings).toEqual([onSubtotal]);
		expect(result.dropped).toEqual([onIva]);
		expect(removeTaxLine(taxes, [onIva], 1).dropped).toEqual([]);
	});

	it('labels a withholding on one tax with the name of that tax', () => {
		const t = (key: string, params?: Record<string, string | number>) => `${key}:${params?.tax}`;
		const lines = [{ key: 't1', name: 'IVA' }];
		expect(withholdingLabel({ name: 'Ret. IVA', rate: 100, base: 'tax', baseTaxKey: 't1' }, t, undefined, lines)).toBe('totals.withholding_tax:IVA');
		expect(withholdingLabel({ name: 'Ret. IVA', rate: 100, base: 'tax', baseTaxKey: 't9' }, t, undefined, lines)).toBe('totals.withholding_tax:t9');
	});

	it('names the base tax of a withholding from the lines, then the catalog, then the generic word', () => {
		const lines = [{ key: 't1', name: 'IVA' }];
		const catalog = [{ id: 4, name: 'IVA 16' }];
		expect(baseTaxName({ baseTaxKey: 't1', baseTaxId: 4 }, lines, catalog, 'impuesto')).toBe('IVA');
		expect(baseTaxName({ baseTaxKey: null, baseTaxId: 4 }, [], catalog, 'impuesto')).toBe('IVA 16');
		expect(baseTaxName({ baseTaxKey: null, baseTaxId: 9 }, [], catalog, 'impuesto')).toBe('impuesto');
		expect(baseTaxName({ baseTaxKey: null }, [], [], 'impuesto')).toBe('impuesto');
		expect(baseTaxName({ baseTaxKey: null }, [])).toBe('');
	});

	it('never leaves the tax of a withholding label empty', () => {
		const t = (key: string, params?: Record<string, string | number>) => key === 'totals.base_tax_generic' ? 'impuesto' : `${params?.tax}`;
		expect(withholdingLabel({ name: 'Ret. IVA', rate: 100, base: 'tax', baseTaxKey: null }, t)).toBe('impuesto');
	});

	it('prefixes every withholding row with "Ret." unless the name already has it', () => {
		expect(prefixedWithholdingName('ISLR')).toBe('Ret. ISLR');
		expect(prefixedWithholdingName('Ret. ISLR')).toBe('Ret. ISLR');
		expect(prefixedWithholdingName('  ret. iva')).toBe('ret. iva');
		const t = (key: string, params?: Record<string, string | number>) => `${key}|${params?.name}`;
		expect(withholdingLabel({ name: 'ISLR', rate: 2, base: 'subtotal' }, t)).toBe('totals.withholding|Ret. ISLR');
		expect(withholdingLabel({ name: 'Ret. ISLR', rate: 2, base: 'taxes' }, t)).toBe('totals.withholding_taxes|Ret. ISLR');
	});

	it('labels a withholding with its subtrahend, and the converted amount when it is in the rate currency', () => {
		const t = (key: string, params?: Record<string, string | number>) => `${key}|${params?.name}|${params?.percent}|${params?.subtrahend}`;
		const w = { name: 'ISLR', rate: 3, base: 'subtotal' as const, subtrahend: 10, subtrahendCurrencyCode: 'USD', subtrahendCurrencySymbol: '$' };
		const usd = invoice({ currencyCode: 'USD', currencySymbol: '$', exchangeRate: 1, rateCurrencyCode: 'USD' });
		const ves = invoice({ currencyCode: 'VES', currencySymbol: 'Bs', exchangeRate: 40, rateCurrencyCode: 'USD' });
		expect(withholdingLabel(w, t, usd)).toBe('totals.withholding_subtrahend|Ret. ISLR|3 %|$10,00');
		expect(withholdingLabel(w, t, ves)).toBe('totals.withholding_subtrahend|Ret. ISLR|3 %|$10,00 ≈ Bs 400,00');
		expect(withholdingLabel({ ...w, base: 'taxes' }, t, usd)).toBe('totals.withholding_subtrahend_taxes|Ret. ISLR|3 %|$10,00');
		expect(withholdingLabel({ ...w, subtrahend: null }, t, usd)).toBe('totals.withholding|Ret. ISLR|3 %|undefined');
	});
});

describe('withholdingAgent (who withholds: the payer)', () => {
	const settings = { ...defaultSettings(), issuerName: ' Mi Empresa ', issuerDocument: ' J-1 ' };
	const client = { ...newClient(), id: 4, name: 'Acme C.A.', documentType: 'RIF', documentNumber: 'J-12345678-9' };

	it('issued: the client withholds, with its document type and number', () => {
		expect(withholdingAgent('issued', settings, client)).toEqual({ name: 'Acme C.A.', document: 'RIF J-12345678-9' });
	});

	it('received: the account issuer withholds', () => {
		expect(withholdingAgent('received', settings, client)).toEqual({ name: 'Mi Empresa', document: 'J-1' });
	});

	it('omits a blank document', () => {
		expect(withholdingAgent('received', { ...settings, issuerDocument: ' ' }, client)).toEqual({ name: 'Mi Empresa', document: '' });
		expect(withholdingAgent('issued', settings, { ...client, documentNumber: ' ' })).toEqual({ name: 'Acme C.A.', document: '' });
	});

	it('is null when the name is unavailable', () => {
		expect(withholdingAgent('issued', settings, undefined)).toBeNull();
		expect(withholdingAgent('issued', settings, { ...client, name: ' ' })).toBeNull();
		expect(withholdingAgent('received', { ...settings, issuerName: '' }, client)).toBeNull();
	});
});

describe('subtrahendAlertVisible', () => {
	it('stays hidden on an empty invoice with the original currency', () => {
		expect(subtrahendAlertVisible([newInvoiceItem()], 'USD', 'USD')).toBe(false);
		expect(subtrahendAlertVisible([{ description: '   ' }], 'USD', 'USD')).toBe(false);
	});

	it('shows once an item has a description', () => {
		expect(subtrahendAlertVisible([{ description: 'Consulting' }], 'USD', 'USD')).toBe(true);
	});

	it('shows once the currency was changed', () => {
		expect(subtrahendAlertVisible([newInvoiceItem()], 'EUR', 'USD')).toBe(true);
	});
});

describe('saveBlockedReason', () => {
	const blocked = invoice({
		currencyCode: 'USD',
		rateCurrencyCode: 'USD',
		withholdings: [{ id: null, withholdingId: 2, name: 'IVA', rate: 75, base: 'taxes', subtrahend: 1500, subtrahendCurrencyCode: 'VES', subtrahendCurrencySymbol: 'Bs.' }]
	});

	it('is null when saving is possible', () => {
		expect(saveBlockedReason(invoice(), false)).toBeNull();
	});

	it('explains a subtrahend currency the invoice cannot convert', () => {
		expect(saveBlockedReason(blocked, false)).toBe('editor.save_blocked_subtrahend');
	});

	it('explains a save already in flight, ahead of the other reasons', () => {
		expect(saveBlockedReason(invoice(), true)).toBe('editor.save_blocked_saving');
		expect(saveBlockedReason(blocked, true)).toBe('editor.save_blocked_saving');
	});
});

describe('saveBlockedReasonShown', () => {
	it('stays quiet on an untouched form that was not attempted', () => {
		expect(saveBlockedReasonShown('editor.save_blocked_subtrahend', false, false)).toBe(false);
	});

	it('shows once the user touched the invoice', () => {
		expect(saveBlockedReasonShown('editor.save_blocked_subtrahend', true, false)).toBe(true);
	});

	it('shows once a save was attempted', () => {
		expect(saveBlockedReasonShown('editor.save_blocked_subtrahend', false, true)).toBe(true);
	});

	it('always shows a save in flight, and nothing without a reason', () => {
		expect(saveBlockedReasonShown('editor.save_blocked_saving', false, false)).toBe(true);
		expect(saveBlockedReasonShown(null, true, true)).toBe(false);
	});
});

describe('taxUnitFormula', () => {
	const t = (key: string, params?: Record<string, string | number>) => `${key}|${params?.unit}|${params?.percent}|${params?.factor}|${params?.amount}`;
	const base = { name: 'ISLR', rate: 3, base: 'subtotal' as const, subtrahendKind: 'tax_unit_factor' as const, subtrahendFactor: 83.3334, taxUnitValue: 43 };

	it('spells out U.T. 43,00 × 3 % × 83,3334 = 107,50', () => {
		expect(taxUnitFormula(base, 1, t)).toBe('editor.subtrahend_tax_unit|43,00|3 %|83,3334|107,50');
	});

	it('is absent for the other kinds and while the U.T. is unknown', () => {
		expect(taxUnitFormula({ ...base, subtrahendKind: 'fixed', subtrahend: 5, subtrahendCurrencyCode: 'USD' }, 1, t)).toBeNull();
		expect(taxUnitFormula({ ...base, taxUnitValue: null }, 1, t)).toBeNull();
	});

	it('labels the row with the computed subtrahend in bolivares', () => {
		const tt = (key: string, params?: Record<string, string | number>) => `${key}|${params?.subtrahend}`;
		expect(withholdingLabel(base, tt, { amountsVersion: 1, currencyCode: 'VES', currencySymbol: 'Bs', rateCurrencyCode: 'USD', exchangeRate: 40 })).toBe('totals.withholding_subtrahend|Bs 107,50');
	});
});

describe('liveTotalText', () => {
	const priced = (overrides: Partial<Invoice> = {}) =>
		invoice({
			currencyCode: 'VES',
			currencySymbol: 'Bs',
			rateCurrencyCode: 'USDT',
			rateCurrencySymbol: 'USDT',
			exchangeRate: 100,
			taxes: [],
			withholdings: [],
			items: [{ ...newInvoiceItem(), description: 'x', quantity: 2, unitPrice: 500 }],
			...overrides
		});

	it('shows only the note total outside base mode', () => {
		expect(liveTotalText(priced({ amountsIn: 'invoice' }), 'Total')).toBe('Total Bs 1.000,00');
	});

	it('adds the base-currency total in base mode', () => {
		expect(liveTotalText(priced({ amountsIn: 'base' }), 'Total')).toBe('Total Bs 1.000,00 · USDT 10,00');
	});

	it('shows only the total in base mode while there is no usable rate', () => {
		expect(liveTotalText(priced({ amountsIn: 'base', exchangeRate: 0 }), 'Total')).toBe('Total Bs 1.000,00');
	});
});

describe('lineAmounts', () => {
	const item = { ...newInvoiceItem(), quantity: 2, unitPrice: 500, baseUnitPrice: 10 };

	it('keeps the note-currency display: the amount alone in the editing symbol', () => {
		expect(lineAmounts(item, { amountsVersion: 1, noteBase: false, symbol: 'Bs', noteSymbol: 'Bs', exchangeRate: 100 })).toEqual({ primary: 'Bs 1.000,00', secondary: null });
	});

	it('shows the base amount first and the converted note amount below it', () => {
		expect(lineAmounts(item, { amountsVersion: 1, noteBase: true, symbol: 'USDT', noteSymbol: 'Bs', exchangeRate: 100 })).toEqual({ primary: 'USDT 20,00', secondary: '≈ Bs 2.000,00' });
	});
});

const labels = (key: string, params?: Record<string, unknown>) => (params ? `${key}:${JSON.stringify(params)}` : key);
const keys = { none: 'none', one: 'one', many: 'many' };

describe('appliedSummary', () => {
	it('says none when nothing is applied', () => {
		expect(appliedSummary([], keys, labels)).toBe('none');
	});

	it('names one applied item in the singular form and several in the plural', () => {
		expect(appliedSummary(['IVA 16 %'], keys, labels)).toBe('one:{"list":"IVA 16 %"}');
		expect(appliedSummary(['IVA 16 %', 'IGTF 3 %'], keys, labels)).toBe('many:{"list":"IVA 16 %, IGTF 3 %"}');
	});
});

describe('notesSummary', () => {
	it('says none for blank notes', () => {
		expect(notesSummary('  \n ', 'Sin notas')).toBe('Sin notas');
	});

	it('keeps the first words on one line and marks the cut', () => {
		expect(notesSummary('Pago\nsegun acuerdo con el cliente para el mes de noviembre', 'Sin notas', 5)).toBe('Pago segun acuerdo con el…');
		expect(notesSummary('Pago neto', 'Sin notas', 5)).toBe('Pago neto');
	});
});

describe('attachmentsSummary', () => {
	it('says none with no files', () => {
		expect(attachmentsSummary(0, false, labels)).toBe('editor.summary_attachments_none');
	});

	it('counts the files and adds the PDF flag only when set', () => {
		expect(attachmentsSummary(1, true, labels)).toBe('editor.summary_attachments_one:{"count":1} · editor.summary_pdf_by_email');
		expect(attachmentsSummary(2, false, labels)).toBe('editor.summary_attachments_many:{"count":2}');
	});

	it('shows the PDF flag even with no files', () => {
		expect(attachmentsSummary(0, true, labels)).toBe('editor.summary_attachments_none · editor.summary_pdf_by_email');
	});
});

describe('sectionExpanded', () => {
	const base = { desktop: false, hasContent: false, alert: false, choice: null };

	it('collapses an untouched section on a phone', () => {
		expect(sectionExpanded(base)).toBe(false);
	});

	it('expands a section with content or an alert', () => {
		expect(sectionExpanded({ ...base, hasContent: true })).toBe(true);
		expect(sectionExpanded({ ...base, alert: true })).toBe(true);
	});

	it('lets the user choice win over the content, but never over an alert', () => {
		expect(sectionExpanded({ ...base, hasContent: true, choice: false })).toBe(false);
		expect(sectionExpanded({ ...base, alert: true, choice: false })).toBe(true);
		expect(sectionExpanded({ ...base, choice: true })).toBe(true);
	});

	it('always expands on desktop', () => {
		expect(sectionExpanded({ ...base, desktop: true, choice: false })).toBe(true);
	});
});

describe('defaultBaseCurrency', () => {
	const options = [{ code: 'USD' }, { code: 'VES' }, { code: 'EUR' }];

	it('starts a USD note on VES and any other note on USD', async () => {
		const { defaultBaseCurrency } = await import('./rules');
		expect(defaultBaseCurrency('USD', options)).toBe('VES');
		expect(defaultBaseCurrency('VES', options)).toBe('USD');
		expect(defaultBaseCurrency('eur', options)).toBe('USD');
	});

	it('never returns the note currency', async () => {
		const { defaultBaseCurrency } = await import('./rules');
		expect(defaultBaseCurrency('USD', [{ code: 'USD' }, { code: 'EUR' }])).toBe('EUR');
		expect(defaultBaseCurrency('USD', [{ code: 'USD' }])).toBeNull();
	});
});

describe('line number errors', () => {
	it('keeps one stable key per item and field and drops cleared messages', async () => {
		const { lineErrorKey, standingLineErrors } = await import('./rules');
		const item = {};
		expect(lineErrorKey(item, 'quantity')).toBe(lineErrorKey(item, 'quantity'));
		expect(lineErrorKey(item, 'price')).not.toBe(lineErrorKey(item, 'quantity'));
		expect(lineErrorKey({}, 'price')).not.toBe(lineErrorKey(item, 'price'));
		expect(standingLineErrors({ [lineErrorKey(item, 'price')]: 'bad', [lineErrorKey(item, 'quantity')]: '', client: 'x' })).toEqual({ [lineErrorKey(item, 'price')]: 'bad' });
	});
});
