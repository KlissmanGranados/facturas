import { describe, expect, it } from 'vitest';
import { emptyFilter, emptyMailSenderDraft as emptyDraft, emptyMovementFilter, newClient, newInvoice, type Withholding } from '#lib/domain';
import { AppError } from '#lib/application/errors';
import { HttpApi, mapError } from './api';
import { baseUrl } from './routes';

interface Call {
	url: string;
	method: string;
	headers: Record<string, string>;
	body: unknown;
}

function fakeServer(status: number, body: unknown) {
	const calls: Call[] = [];
	const fetcher = (async (input: RequestInfo | URL, init?: RequestInit) => {
		calls.push({
			url: String(input),
			method: init?.method ?? 'GET',
			headers: (init?.headers ?? {}) as Record<string, string>,
			body: typeof init?.body === 'string' ? JSON.parse(init.body) : init?.body
		});
		const text = typeof body === 'string' ? body : JSON.stringify(body);
		return new Response(status === 204 ? null : text, { status });
	}) as typeof fetch;
	return { calls, api: new HttpApi('http://h:8080', fetcher) };
}

const TOTALS = { currency_code: 'USD', converted: 0, others: [] };
const EMPTY_PAGE = { invoices: [], page: 1, page_size: 25, count: 0, totals: TOTALS, ids: [], ids_limit: 500, ids_truncated: false };

describe('HttpApi', () => {
	it('builds the base url with or without the api prefix', () => {
		expect(baseUrl(' http://h:8080/ ')).toBe('http://h:8080/api/v1');
		expect(baseUrl('http://h:8080/api/v1')).toBe('http://h:8080/api/v1');
		expect(baseUrl('')).toBe('/api/v1');
	});

	it('sends the token and the language on every request', async () => {
		const { calls, api } = fakeServer(200, []);
		api.setToken('abc');
		api.setLocale('en');
		await api.listClients(2);
		expect(calls[0]).toMatchObject({
			url: 'http://h:8080/api/v1/accounts/2/clients',
			method: 'GET',
			headers: { Authorization: 'Bearer abc', 'Accept-Language': 'en' }
		});
	});

	it('sends only the filters that have a value, with the page, its size and the order', async () => {
		const { calls, api } = fakeServer(200, EMPTY_PAGE);
		await api.listInvoicePage(3, { direction: 'issued', filter: { ...emptyFilter(), invoiceNumber: ' 12 ', dateTo: '2026-11-30' }, page: 2, pageSize: 25, sort: 'total_desc' });
		expect(calls[0].url).toBe('http://h:8080/api/v1/accounts/3/invoices/page?number=12&date_to=2026-11-30&page=2&page_size=25&sort=total_desc');
	});

	it('reads the page answer: the notes, the count, the totals and the ids of the whole set', async () => {
		const wire = { id: 1, invoice_number: 'F-9', date: '2026-11-21', client_id: 3, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD' };
		const { api } = fakeServer(200, { ...EMPTY_PAGE, invoices: [wire], count: 137, totals: { currency_code: 'USD', converted: 12.5, others: [{ code: 'EUR', symbol: '€', amount: 3 }] }, ids: [1, 2], ids_truncated: true });
		const page = await api.listInvoicePage(3, { direction: 'issued', filter: emptyFilter(), page: 1, pageSize: 25, sort: 'date_desc' });
		expect(page).toMatchObject({ page: 1, pageSize: 25, count: 137, ids: [1, 2], idsLimit: 500, idsTruncated: true });
		expect(page.invoices.map((invoice) => invoice.invoiceNumber)).toEqual(['F-9']);
		expect(page.totals).toEqual({ converted: 12.5, others: [{ code: 'EUR', symbol: '€', amount: 3 }] });
	});

	it('asks for the summary with the display currency and the date of the caller', async () => {
		const direction = { count: 2, month_count: 1, month: TOTALS, total: TOTALS, pending: TOTALS, monthly: [{ year: 2026, month: 12, total: 5 }], recent: [] };
		const { calls, api } = fakeServer(200, { display_currency: 'USD', today: '2026-12-12', partly_converted: true, net_balance: -3, issued: direction, received: direction, recent: [] });
		const summary = await api.getInvoiceSummary(3, 'USD', '2026-12-12');
		expect(calls[0].url).toBe('http://h:8080/api/v1/accounts/3/invoices/summary?display_currency=USD&today=2026-12-12');
		expect(summary).toMatchObject({ displayCurrency: 'USD', today: '2026-12-12', partlyConverted: true, netBalance: -3 });
		expect(summary.issued).toMatchObject({ count: 2, monthCount: 1, monthly: [{ year: 2026, month: 12, total: 5 }] });
	});

	it('reads the usage counts of clients, taxes and withholdings', async () => {
		const { api } = fakeServer(200, [{ id: 1, name: 'ACME', invoice_count: 4 }]);
		expect((await api.listClients(3))[0].invoiceCount).toBe(4);
		expect((await api.listTaxes(3))[0].invoiceCount).toBe(4);
		expect((await api.listWithholdings(3))[0].invoiceCount).toBe(4);
	});

	it('writes snake_case JSON and reads the answer back', async () => {
		const { calls, api } = fakeServer(200, { id: 9, name: 'ACME', document_type: 'RIF', document_number: 'J-1' });
		const saved = await api.createClient(2, { ...newClient(), name: 'ACME', documentNumber: 'J-1' });
		expect(calls[0].method).toBe('POST');
		expect(calls[0].body).toEqual({
			name: 'ACME',
			document_type: 'RIF',
			document_number: 'J-1',
			email: '',
			billing_email: '',
			phone: '',
			address: '',
			city: ''
		});
		expect(saved).toMatchObject({ id: 9, name: 'ACME', documentNumber: 'J-1', email: '', billingEmail: '' });
	});

	it('sends and reads the billing email of a client', async () => {
		const { calls, api } = fakeServer(200, { id: 9, name: 'ACME', billing_email: 'cobros@acme.test' });
		const saved = await api.createClient(2, { ...newClient(), name: 'ACME', billingEmail: 'cobros@acme.test' });
		expect((calls[0].body as { billing_email: string }).billing_email).toBe('cobros@acme.test');
		expect(saved.billingEmail).toBe('cobros@acme.test');
	});

	it('posts the export request with ids and the local timestamp', async () => {
		const { calls, api } = fakeServer(200, { id: 4, status: 'processing' });
		const created = await api.requestExport(2, [5, 7], '2026-11-21T15:30:00');
		expect(calls[0]).toMatchObject({
			url: 'http://h:8080/api/v1/accounts/2/invoices/export',
			body: { invoice_ids: [5, 7], local_timestamp: '2026-11-21T15:30:00' }
		});
		expect(created).toMatchObject({ id: 4, status: 'processing', fileName: '', sizeBytes: null });
	});

	it('posts invoice CSV and PDF export kinds with their requested file names', async () => {
		const { calls, api } = fakeServer(202, { id: 4, status: 'processing' });
		await api.requestExport(2, [5, 7], '2026-11-21T15:30:00', 'received', { kind: 'invoice_csv', fileName: 'payables_2026-11-21.csv' });
		await api.requestExport(2, [8], '2026-11-21T15:30:00', 'issued', { kind: 'invoice_pdf', fileName: 'factura-F-8.pdf' });
		await api.requestExport(2, [11], '2026-11-21T15:30:00', 'issued', { kind: 'invoice_csv', fileName: 'receivables_2026-11-21.csv' });
		expect(calls[0]).toMatchObject({
			url: 'http://h:8080/api/v1/accounts/2/invoices/export',
			method: 'POST',
			body: { invoice_ids: [5, 7], local_timestamp: '2026-11-21T15:30:00', direction: 'received', kind: 'invoice_csv', file_name: 'payables_2026-11-21.csv' }
		});
		expect(calls[1].body).toEqual({ invoice_ids: [8], local_timestamp: '2026-11-21T15:30:00', kind: 'invoice_pdf', file_name: 'factura-F-8.pdf' });
		expect(calls[2].body).toEqual({ invoice_ids: [11], local_timestamp: '2026-11-21T15:30:00', direction: 'issued', kind: 'invoice_csv', file_name: 'receivables_2026-11-21.csv' });
	});

	it('posts exactly one movement selection as IDs or a validated filter', async () => {
		const { calls, api } = fakeServer(202, { id: 5, status: 'processing' });
		const filter = {
			...emptyMovementFilter(),
			status: 'MATCHED' as const,
			direction: 'credit' as const,
			q: ' ACME ',
			amount: ' 12.50 ',
			dateFrom: '2026-11-01',
			dateTo: '2026-11-30',
			bankAccountId: 7,
			limit: 25,
			offset: 50
		};
		await api.requestMovementExport(2, { movementIds: [9, 3] }, 'Movimientos_2026-11-21.csv');
		await api.requestMovementExport(2, { filter }, 'Movimientos_2026-11-21.csv');
		expect(calls[0]).toMatchObject({
			url: 'http://h:8080/api/v1/accounts/2/movements/export',
			method: 'POST',
			body: { movement_ids: [9, 3], file_name: 'Movimientos_2026-11-21.csv' }
		});
		expect(calls[0].body).not.toHaveProperty('filter');
		expect(calls[1].body).toEqual({
			filter: { status: 'MATCHED', direction: 'credit', q: 'ACME', amount: '12.50', from: '2026-11-01', to: '2026-11-30', bank_account_id: 7 },
			file_name: 'Movimientos_2026-11-21.csv'
		});
		expect(calls[1].body).not.toHaveProperty('movement_ids');
	});

	it('maps invoices, defaulting a missing status to pending', async () => {
		const { api } = fakeServer(200, {
			id: 1,
			invoice_number: '0001',
			date: '2026-11-21',
			client_id: 3,
			currency_code: 'USD',
			exchange_rate: 1,
			rate_currency_code: 'USD',
			items: [{ id: 2, description: 'x', quantity: 2, unit_price: 5 }]
		});
		const invoice = await api.getInvoice(2, 1);
		expect(invoice.status).toBe('PENDIENTE');
		expect(invoice.items[0]).toEqual({ id: 2, invoiceId: 1, description: 'x', quantity: 2, unitPrice: 5, baseUnitPrice: null });
		const { calls, api: writer } = fakeServer(200, { ...invoice, id: 1, invoice_number: '1', date: '', client_id: 0, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD' });
		await writer.updateInvoiceStatus(2, 1, 'PAGADA');
		expect(calls[0]).toMatchObject({ url: 'http://h:8080/api/v1/accounts/2/invoices/1/status', method: 'PUT', body: { status: 'PAGADA' } });
		expect(newInvoice().status).toBe('PENDIENTE');
	});

	it('posts the invoice email and maps the outcome fields', async () => {
		const base = { id: 1, invoice_number: '1', date: '', client_id: 0, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD' };
		const sent = fakeServer(200, { ...base, emailed_at: '2026-11-26T10:00:00Z', emailed_to: 'a@b.co', email_mode: 'manual', email_error: null });
		const invoice = await sent.api.sendInvoiceEmail(2, 1);
		expect(sent.calls[0]).toMatchObject({ url: 'http://h:8080/api/v1/accounts/2/invoices/1/email', method: 'POST' });
		expect(invoice.email).toEqual({ sentAt: '2026-11-26T10:00:00Z', sentTo: 'a@b.co', mode: 'manual', error: null, emailedVia: null, emailedTemplate: null, unconfirmed: false });
		const never = fakeServer(200, base);
		expect((await never.api.getInvoice(2, 1)).email).toEqual({ sentAt: null, sentTo: null, mode: null, error: null, emailedVia: null, emailedTemplate: null, unconfirmed: false });
		const failed = fakeServer(200, { ...base, email_error: '550 refused', email_mode: 'bogus' });
		expect((await failed.api.getInvoice(2, 1)).email).toEqual({ sentAt: null, sentTo: null, mode: null, error: '550 refused', emailedVia: null, emailedTemplate: null, unconfirmed: false });
	});

	it('turns error envelopes into server errors and 401 into unauthorized', async () => {
		const { api } = fakeServer(410, { error: { code: 'export.expired', message: 'Expiró' } });
		await expect(api.downloadExport(2, 7)).rejects.toSatisfy(
			(error: AppError) => error.hasCode('export.expired') && error.serverMessage() === 'Expiró'
		);
		expect(mapError(401, '').isUnauthorized).toBe(true);
		expect(mapError(500, 'oops').detail).toEqual({ kind: 'unexpected_response', status: 500 });
	});

	it('reports network failures as transport errors', async () => {
		const api = new HttpApi('', (async () => {
			throw new TypeError('Failed to fetch');
		}) as typeof fetch);
		await expect(api.accounts()).rejects.toSatisfy((error: AppError) => error.detail.kind === 'transport');
	});

	describe('exchange rate suggestion', () => {
		const wire = {
			available: true,
			from: 'USD',
			to: 'VES',
			rate: 36.5012,
			source: 'BCV',
			source_url: 'https://www.bcv.org.ve/',
			fetched_at: '2026-11-25T14:00:00.000Z',
			is_suggested: true,
			disclaimer: 'x'
		};

		it('maps a suggestion, rate currency as from and invoice currency as to', async () => {
			const { calls, api } = fakeServer(200, wire);
			const result = await api.suggestExchangeRate('USD', 'VES');
			expect(calls[0].url).toBe('http://h:8080/api/v1/exchange-rates/suggestion?from=USD&to=VES');
			expect(result).toEqual({
				available: true,
				rate: 36.5012,
				source: 'BCV',
				sourceUrl: 'https://www.bcv.org.ve/',
				fetchedAt: '2026-11-25T14:00:00.000Z'
			});
		});

		it('maps an unavailable answer to its reason', async () => {
			const { api } = fakeServer(200, { available: false, from: 'USD', to: 'XXX', reason: 'unsupported_pair', disclaimer: 'x' });
			expect(await api.suggestExchangeRate('USD', 'XXX')).toEqual({ available: false, reason: 'unsupported_pair' });
		});

		it('treats HTTP errors, malformed bodies and non-positive rates as unavailable', async () => {
			expect((await fakeServer(500, 'oops').api.suggestExchangeRate('USD', 'VES')).available).toBe(false);
			expect((await fakeServer(422, { error: { code: 'x', message: 'y' } }).api.suggestExchangeRate('USD', 'VES')).available).toBe(false);
			expect((await fakeServer(200, '<html>').api.suggestExchangeRate('USD', 'VES')).available).toBe(false);
			expect((await fakeServer(200, { ...wire, rate: 0 }).api.suggestExchangeRate('USD', 'VES')).available).toBe(false);
		});

		it('treats a network failure as unavailable instead of throwing', async () => {
			const api = new HttpApi('', (async () => {
				throw new TypeError('Failed to fetch');
			}) as typeof fetch);
			expect((await api.suggestExchangeRate('USD', 'VES')).available).toBe(false);
		});
	});

	describe('direction', () => {
		const wire = { id: 1, invoice_number: 'F-9', date: '2026-11-21', client_id: 3, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD' };

		it('leaves the direction out of an issued page request and scopes the received ones', async () => {
			const { calls, api } = fakeServer(200, EMPTY_PAGE);
			const base = { filter: emptyFilter(), page: 1, pageSize: 25, sort: 'date_desc' } as const;
			await api.listInvoicePage(3, { ...base, direction: 'issued' });
			await api.listInvoicePage(3, { ...base, direction: 'received', filter: { ...emptyFilter(), invoiceNumber: '7' } });
			expect(calls[0].url).toBe('http://h:8080/api/v1/accounts/3/invoices/page?page=1&page_size=25&sort=date_desc');
			expect(calls[1].url).toBe('http://h:8080/api/v1/accounts/3/invoices/page?number=7&direction=received&page=1&page_size=25&sort=date_desc');
		});

		it('sends the direction of an export only when it is received', async () => {
			const { calls, api } = fakeServer(200, { id: 4, status: 'processing' });
			await api.requestExport(2, [5], '2026-11-21T15:30:00');
			await api.requestExport(2, [5], '2026-11-21T15:30:00', 'received');
			expect(calls[0].body).toEqual({ invoice_ids: [5], local_timestamp: '2026-11-21T15:30:00' });
			expect(calls[1].body).toEqual({ invoice_ids: [5], local_timestamp: '2026-11-21T15:30:00', direction: 'received' });
		});

		it('reads the direction of invoices and exports, missing or unknown meaning issued', async () => {
			const received = fakeServer(200, { ...wire, direction: 'received' });
			expect((await received.api.getInvoice(2, 1)).direction).toBe('received');
			const legacy = fakeServer(200, wire);
			expect((await legacy.api.getInvoice(2, 1)).direction).toBe('issued');
			const odd = fakeServer(200, { id: 1, status: 'finished', direction: 'received' });
			expect((await odd.api.getExport(2, 1)).direction).toBe('received');
			const plain = fakeServer(200, { id: 1, status: 'finished' });
			expect((await plain.api.getExport(2, 1)).direction).toBe('issued');
		});

		it('asks the preview of the fiscal or non-fiscal sequence', async () => {
			const { calls, api } = fakeServer(200, { invoice_number: 'NF-000001' });
			expect(await api.nextInvoiceNumber(2, false)).toBe('NF-000001');
			await api.nextInvoiceNumber(2, true);
			expect(calls[0].url).toBe('http://h:8080/api/v1/accounts/2/invoices/next-number?direction=issued&fiscal=false');
			expect(calls[1].url).toBe('http://h:8080/api/v1/accounts/2/invoices/next-number?direction=issued&fiscal=true');
		});

		it('asks the payment-note preview without a fiscal choice', async () => {
			const { calls, api } = fakeServer(200, { invoice_number: '000001' });
			expect(await api.nextInvoiceNumber(2, true, 'received')).toBe('000001');
			expect(calls[0].url).toBe('http://h:8080/api/v1/accounts/2/invoices/next-number?direction=received');
		});

		it('reads the supplier reference and the payment, and writes the reference without a number', async () => {
			const paid = fakeServer(200, { ...wire, direction: 'received', supplier_reference: 'F-7781', payment: { date: '2026-11-20', reference: '001234' } });
			const read = await paid.api.getInvoice(2, 1);
			expect(read.supplierReference).toBe('F-7781');
			expect(read.payment).toEqual({ date: '2026-11-20', reference: '001234' });
			const plain = fakeServer(200, wire);
			const legacy = await plain.api.getInvoice(2, 1);
			expect(legacy.supplierReference).toBe('');
			expect(legacy.payment).toBeNull();
			await paid.api.createInvoice(2, { ...newInvoice('received'), invoiceNumber: '000003', supplierReference: ' F-7781 ' });
			expect(paid.calls[1].body).toMatchObject({ direction: 'received', supplier_reference: 'F-7781' });
			expect(paid.calls[1].body).not.toHaveProperty('invoice_number');
		});

		it('reads fiscal (missing means fiscal) and sends it without a number for issued notes', async () => {
			const plain = fakeServer(200, wire);
			expect((await plain.api.getInvoice(2, 1)).fiscal).toBe(true);
			const nonFiscal = fakeServer(200, { ...wire, fiscal: false });
			expect((await nonFiscal.api.getInvoice(2, 1)).fiscal).toBe(false);
			await nonFiscal.api.createInvoice(2, { ...newInvoice(), invoiceNumber: '000042', fiscal: false });
			expect(nonFiscal.calls[1].body).toMatchObject({ direction: 'issued', fiscal: false });
			expect(nonFiscal.calls[1].body).not.toHaveProperty('invoice_number');
		});

		it('writes the direction of a new invoice', async () => {
			const { calls, api } = fakeServer(200, { ...wire, direction: 'received' });
			await api.createInvoice(2, { ...newInvoice('received'), supplierReference: 'F-9' });
			expect(calls[0].body).toMatchObject({ direction: 'received', supplier_reference: 'F-9' });
			await api.createInvoice(2, newInvoice());
			expect(calls[1].body).toMatchObject({ direction: 'issued' });
		});
	});

	describe('withholdings', () => {
		const wire = { id: 4, name: 'Ret. IVA', rate: 75, base: 'taxes', subtrahend: 400, subtrahend_currency_code: 'USD', subtrahend_currency_symbol: '$', is_default: true, active: true };
		const item: Withholding = { id: 4, name: 'Ret. IVA', rate: 75, base: 'taxes', baseTaxId: null, subtrahend: 400, subtrahendCurrencyCode: 'USD', subtrahendCurrencySymbol: '$', subtrahendKind: 'fixed', subtrahendFactor: null, isDefault: true, active: true };

		it('lists, creates, updates and deletes catalog withholdings', async () => {
			const list = fakeServer(200, [wire]);
			expect(await list.api.listWithholdings(2)).toEqual([{ ...item, invoiceCount: 0 }]);
			expect(list.calls[0]).toMatchObject({ url: 'http://h:8080/api/v1/accounts/2/withholdings', method: 'GET' });
			const { calls, api } = fakeServer(200, wire);
			await api.createWithholding(2, { ...item, id: null });
			await api.updateWithholding(2, item);
			await api.deleteWithholding(2, 4);
			const body = { name: 'Ret. IVA', rate: 75, base: 'taxes', base_tax_id: null, subtrahend: 400, subtrahend_currency_code: 'USD', subtrahend_currency_symbol: '$', is_default: true, active: true };
			expect(calls[0]).toMatchObject({ url: 'http://h:8080/api/v1/accounts/2/withholdings', method: 'POST', body });
			expect(calls[1]).toMatchObject({ url: 'http://h:8080/api/v1/accounts/2/withholdings/4', method: 'PUT', body });
			expect(calls[2]).toMatchObject({ url: 'http://h:8080/api/v1/accounts/2/withholdings/4', method: 'DELETE' });
		});

		it('round-trips the tax a withholding is based on, sending null for the other bases', async () => {
			const onTax = { ...wire, base: 'tax', base_tax_id: 3 };
			const list = fakeServer(200, [onTax, { ...wire, base_tax_id: 3 }, { ...onTax, base_tax_id: null }]);
			const [a, b, c] = await list.api.listWithholdings(2);
			expect(a).toMatchObject({ base: 'tax', baseTaxId: 3 });
			expect(b.baseTaxId).toBe(3);
			expect(c).toMatchObject({ base: 'tax', baseTaxId: null });
			const { calls, api } = fakeServer(200, onTax);
			await api.createWithholding(2, { ...item, id: null, base: 'tax', baseTaxId: 3 });
			await api.createWithholding(2, { ...item, id: null, base: 'subtotal', baseTaxId: 3 });
			expect(calls[0].body).toMatchObject({ base: 'tax', base_tax_id: 3 });
			expect(calls[1].body).toMatchObject({ base: 'subtotal', base_tax_id: null });
		});

		it('round-trips the tax key and the withholding base_tax_key of an invoice', async () => {
			const wireInvoice = {
				id: 1, invoice_number: '1', date: '2026-11-21', client_id: 3, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD',
				taxes: [{ id: 1, tax_id: 4, key: 't7', name: 'IVA', rate: 16 }, { id: 2, tax_id: null, name: 'Old', rate: 1 }],
				withholdings: [{ id: 9, withholding_id: 4, name: 'Ret. IVA', rate: 100, base: 'tax', base_tax_key: 't7' }]
			};
			const { calls, api } = fakeServer(200, wireInvoice);
			const saved = await api.createInvoice(2, { ...newInvoice(), taxes: [{ id: null, taxId: 4, key: 't7', name: 'IVA', rate: 16 }], withholdings: [{ id: null, withholdingId: 4, name: 'Ret. IVA', rate: 100, base: 'tax', baseTaxKey: 't7' }] });
			expect(calls[0].body).toMatchObject({
				taxes: [{ tax_id: 4, key: 't7', name: 'IVA', rate: 16 }],
				withholdings: [{ withholding_id: 4, base: 'tax', base_tax_key: 't7' }]
			});
			expect(saved.taxes.map((tax) => tax.key)).toEqual(['t7', 't2']);
			expect(saved.withholdings[0]).toMatchObject({ base: 'tax', baseTaxKey: 't7' });
		});

		it('maps a missing or null subtrahend to none and sends null', async () => {
			const list = fakeServer(200, [{ ...wire, subtrahend: null }, { id: 5, name: 'x', rate: 1 }]);
			const [a, b] = await list.api.listWithholdings(2);
			expect(a.subtrahend).toBeNull();
			expect(b.subtrahend).toBeNull();
			expect(a.subtrahendCurrencyCode).toBe('USD');
			expect(b.subtrahendCurrencyCode).toBeNull();
			expect(b.subtrahendCurrencySymbol).toBeNull();
			const { calls, api } = fakeServer(200, wire);
			await api.createWithholding(2, { ...item, id: null, subtrahend: null, subtrahendCurrencyCode: null, subtrahendCurrencySymbol: null });
			expect(calls[0].body).toMatchObject({ subtrahend: null, subtrahend_currency_code: null, subtrahend_currency_symbol: null });
		});

		it('sends the invoice withholdings snapshot and reads it back', async () => {
			const snapshot = { id: 9, withholding_id: 4, name: 'Ret. IVA', rate: 75, base: 'taxes', subtrahend: 400, subtrahend_currency_code: 'USD', subtrahend_currency_symbol: '$', subtrahend_converted: 10, amount: 12 };
			const { calls, api } = fakeServer(200, {
				id: 1, invoice_number: '1', date: '2026-11-21', client_id: 3, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD',
				withholdings: [snapshot]
			});
			const saved = await api.createInvoice(2, {
				...newInvoice(),
				withholdings: [{ id: null, withholdingId: 4, name: 'Ret. IVA', rate: 75, base: 'taxes', subtrahend: 400, subtrahendCurrencyCode: 'USD', subtrahendCurrencySymbol: '$' }]
			});
			expect(calls[0].body).toMatchObject({ withholdings: [{ withholding_id: 4, name: 'Ret. IVA', rate: 75, base: 'taxes', subtrahend: 400, subtrahend_currency_code: 'USD', subtrahend_currency_symbol: '$' }] });
			expect(saved.withholdings).toEqual([{ id: 9, withholdingId: 4, name: 'Ret. IVA', rate: 75, base: 'taxes', baseTaxKey: null, subtrahend: 400, subtrahendCurrencyCode: 'USD', subtrahendCurrencySymbol: '$', subtrahendKind: 'fixed', subtrahendFactor: null, taxUnitValue: null }]);
		});
	});
	describe('session', () => {
		const grant = {
			token: 'new',
			expires_at: '2099-01-01T00:00:00Z',
			refresh_token: 'SECRET',
			user: { id: 1, username: 'a' }
		};

		it('refreshes with the bearer token and an empty body, never reading the refresh token', async () => {
			const { calls, api } = fakeServer(200, grant);
			api.setToken('old');
			const result = await api.refresh();
			expect(calls[0].url).toBe('http://h:8080/api/v1/auth/refresh');
			expect(calls[0].method).toBe('POST');
			expect(calls[0].headers.Authorization).toBe('Bearer old');
			expect(calls[0].body).toEqual({});
			expect(result).toEqual({ token: 'new', expiresAt: '2099-01-01T00:00:00Z' });
			expect(JSON.stringify(result)).not.toContain('SECRET');
		});

		it('logs in without exposing the refresh token', async () => {
			const { api } = fakeServer(200, grant);
			const result = await api.login('a', 'p');
			expect(JSON.stringify(result)).not.toContain('SECRET');
			expect(result).toMatchObject({ token: 'new', expiresAt: '2099-01-01T00:00:00Z' });
		});

		it('surfaces an MFA challenge as a typed result', async () => {
			const { api } = fakeServer(200, { mfa_required: true, mfa_token: 'm', mfa_expires_at: '2099-01-01T00:00:00Z' });
			expect(await api.login('a', 'p')).toEqual({ mfaRequired: true, mfaToken: 'm', mfaExpiresAt: '2099-01-01T00:00:00Z' });
		});

		it('completes the MFA login with the code and never exposes the refresh token', async () => {
			const { calls, api } = fakeServer(200, grant);
			const result = await api.loginMfa('m1', '123456');
			expect(calls[0].url).toBe('http://h:8080/api/v1/auth/login/mfa');
			expect(calls[0].method).toBe('POST');
			expect(calls[0].body).toEqual({ mfa_token: 'm1', code: '123456' });
			expect(result).toMatchObject({ token: 'new', mfaReset: false });
			expect(JSON.stringify(result)).not.toContain('SECRET');
		});

		it('asks for the recovery email and returns the masked address', async () => {
			const { calls, api } = fakeServer(200, { email_hint: 'a***@example.com', expires_at: '2099-01-01T00:00:00Z' });
			expect(await api.sendMfaEmail('m1')).toEqual({ emailHint: 'a***@example.com', expiresAt: '2099-01-01T00:00:00Z' });
			expect(calls[0].url).toBe('http://h:8080/api/v1/auth/login/mfa/email');
			expect(calls[0].body).toEqual({ mfa_token: 'm1' });
		});

		it('recovers with the email code and reports that MFA was reset', async () => {
			const { calls, api } = fakeServer(200, { ...grant, mfa_reset: true });
			const result = await api.recoverMfa('m1', '654321');
			expect(calls[0].url).toBe('http://h:8080/api/v1/auth/login/mfa/recover');
			expect(calls[0].body).toEqual({ mfa_token: 'm1', code: '654321' });
			expect(result.mfaReset).toBe(true);
			expect(JSON.stringify(result)).not.toContain('SECRET');
		});

		it('posts the logout with the bearer token', async () => {
			const { calls, api } = fakeServer(204, '');
			api.setToken('old');
			await api.logout();
			expect(calls[0].url).toBe('http://h:8080/api/v1/auth/logout');
			expect(calls[0].method).toBe('POST');
			expect(calls[0].headers.Authorization).toBe('Bearer old');
		});

		it('keeps the error code of a 401 and tells expired from invalid', () => {
			const expired = mapError(401, JSON.stringify({ error: { code: 'auth.token_expired', message: 'x' } }));
			expect(expired.isUnauthorized).toBe(true);
			expect(expired.hasCode('auth.token_expired')).toBe(true);
			expect(expired.hasCode('auth.token_invalid')).toBe(false);
		});

		it('shows the server message of a 429', () => {
			const error = mapError(429, JSON.stringify({ error: { code: 'auth.rate_limited', message: 'Too many' } }));
			expect(error.serverMessage()).toBe('Too many');
		});
	});
});

describe('HttpApi security', () => {
	const userDto = { id: 1, username: 'ana', email: 'a@b.co', email_verified: true, mfa_enabled: true };

	it('maps email and mfa flags on the user', async () => {
		const { api } = fakeServer(200, userDto);
		expect(await api.me()).toMatchObject({ email: 'a@b.co', emailVerified: true, mfaEnabled: true });
	});

	it('defaults missing flags', async () => {
		const { api } = fakeServer(200, { id: 1, username: 'ana' });
		expect(await api.me()).toMatchObject({ email: null, emailVerified: false, mfaEnabled: false });
	});

	it('sets the email', async () => {
		const { calls, api } = fakeServer(200, userDto);
		api.setToken('t');
		await api.setEmail('a@b.co');
		expect(calls[0].url).toBe('http://h:8080/api/v1/me/email');
		expect(calls[0].method).toBe('PUT');
		expect(calls[0].body).toEqual({ email: 'a@b.co' });
		expect(calls[0].headers.Authorization).toBe('Bearer t');
	});

	it('verifies the email code', async () => {
		const { calls, api } = fakeServer(200, userDto);
		expect((await api.verifyEmail('123456')).emailVerified).toBe(true);
		expect(calls[0].url).toBe('http://h:8080/api/v1/me/email/verify');
		expect(calls[0].method).toBe('POST');
		expect(calls[0].body).toEqual({ code: '123456' });
	});

	it('starts the MFA setup without a body and maps the material', async () => {
		const { calls, api } = fakeServer(200, { secret: 'S', otpauth_url: 'otpauth://totp/x', qr_png_base64: 'QR' });
		expect(await api.mfaSetup()).toEqual({ secret: 'S', otpauthUrl: 'otpauth://totp/x', qrPngBase64: 'QR' });
		expect(calls[0].url).toBe('http://h:8080/api/v1/me/mfa/setup');
		expect(calls[0].method).toBe('POST');
		expect(calls[0].body).toBeUndefined();
	});

	it('enables MFA with the password and the code', async () => {
		const { calls, api } = fakeServer(200, userDto);
		await api.mfaEnable('pw', '111111');
		expect(calls[0].url).toBe('http://h:8080/api/v1/me/mfa/enable');
		expect(calls[0].body).toEqual({ password: 'pw', code: '111111' });
	});

	it('requests the disable code by email without a body and maps the hint', async () => {
		const { calls, api } = fakeServer(200, { email_hint: 'k***@d.com', expires_at: '2099-01-01T00:00:00Z' });
		expect(await api.mfaDisableEmail()).toEqual({ emailHint: 'k***@d.com', expiresAt: '2099-01-01T00:00:00Z' });
		expect(calls[0].url).toBe('http://h:8080/api/v1/me/mfa/disable/email');
		expect(calls[0].method).toBe('POST');
		expect(calls[0].body).toBeUndefined();
	});

	it('disables MFA with the password and the email code', async () => {
		const { calls, api } = fakeServer(200, userDto);
		await api.mfaDisable('pw', '222222');
		expect(calls[0].url).toBe('http://h:8080/api/v1/me/mfa/disable');
		expect(calls[0].body).toEqual({ password: 'pw', email_code: '222222' });
	});
});

describe('HttpApi mail senders', () => {
	const senderDto = {
		id: 5,
		name: 'Ventas',
		is_default: false,
		host: 'smtp.gmail.com',
		port: 587,
		tls: 'starttls',
		username: 'me@gmail.com',
		from_email: 'me@gmail.com',
		from_name: 'Me',
		enabled: true,
		password_set: true
	};
	const base = 'http://h:8080/api/v1/accounts/7/mail-senders';

	it('lists the senders with microsoft_available', async () => {
		const { calls, api } = fakeServer(200, { senders: [senderDto], microsoft_available: true });
		const list = await api.listMailSenders(7);
		expect(calls[0].method).toBe('GET');
		expect(calls[0].url).toBe(base);
		expect(list.microsoftAvailable).toBe(true);
		expect(list.senders[0]).toMatchObject({ id: 5, name: 'Ventas', isDefault: false, passwordSet: true, authMethod: 'password' });
		expect('password' in list.senders[0]).toBe(false);
	});

	it('creates a sender with name and password only when typed', async () => {
		const { calls, api } = fakeServer(201, senderDto);
		const created = await api.createMailSender(7, { ...emptyDraft(), name: ' Ventas ', host: 'smtp.gmail.com', fromEmail: 'me@gmail.com' }, 'app-pass');
		expect(created.id).toBe(5);
		expect(calls[0].method).toBe('POST');
		expect(calls[0].url).toBe(base);
		expect(calls[0].body).toMatchObject({ name: 'Ventas', host: 'smtp.gmail.com', password: 'app-pass' });
		expect(calls[0].body).not.toHaveProperty('auth_method');
	});

	it('creates a not yet connected Microsoft sender with auth_method', async () => {
		const { calls, api } = fakeServer(201, { ...senderDto, auth_method: 'microsoft', enabled: false });
		await api.createMailSender(7, { ...emptyDraft(), name: 'Personal', authMethod: 'microsoft', host: 'smtp-mail.outlook.com' }, '');
		expect(calls[0].body).toMatchObject({ name: 'Personal', auth_method: 'microsoft' });
		expect(calls[0].body).not.toHaveProperty('password');
	});

	it('updates a sender and never sends read-only fields', async () => {
		const { calls, api } = fakeServer(200, { ...senderDto, auth_method: 'microsoft', oauth_email: 'me@outlook.com', oauth_status: 'reconnect_required' });
		const sender = await api.updateMailSender(7, 5, { ...emptyDraft(), name: 'Ventas', host: 'smtp.gmail.com' }, '');
		await api.updateMailSender(7, 5, sender, '');
		await api.updateMailSender(7, 5, sender, 'app-pass');
		expect(calls[0].method).toBe('PUT');
		expect(calls[0].url).toBe(`${base}/5`);
		for (const key of ['auth_method', 'oauth_email', 'oauth_status', 'id', 'is_default', 'password', 'password_set']) expect(calls[1].body).not.toHaveProperty(key);
		expect(calls[2].body).toMatchObject({ password: 'app-pass', name: 'Ventas' });
	});

	it('deletes, marks the default and sends the test email', async () => {
		const gone = fakeServer(204, '');
		await gone.api.deleteMailSender(7, 5);
		expect([gone.calls[0].method, gone.calls[0].url]).toEqual(['DELETE', `${base}/5`]);

		const def = fakeServer(200, { ...senderDto, is_default: true });
		const marked = await def.api.setDefaultMailSender(7, 5);
		expect([def.calls[0].method, def.calls[0].url]).toEqual(['PUT', `${base}/5/default`]);
		expect(marked.isDefault).toBe(true);

		const { calls, api } = fakeServer(204, '');
		await api.sendMailSenderTest(7, 5);
		await api.sendMailSenderTest(7, 5, { to: ' x@example.com ' });
		await api.sendMailSenderTest(7, 5, { to: 'x@example.com', subject: 'Asunto', body: 'Cuerpo', cc: ['c@example.com'], bcc: ['b@example.com'] });
		expect(calls[0].method).toBe('POST');
		expect(calls[0].url).toBe(`${base}/5/test`);
		expect(calls[0].body).toEqual({});
		expect(calls[1].body).toEqual({ to: 'x@example.com' });
		expect(calls[2].body).toEqual({ to: 'x@example.com', subject: 'Asunto', body: 'Cuerpo', cc: ['c@example.com'], bcc: ['b@example.com'] });
	});

	it('surfaces the 409 in_use message', async () => {
		const { api } = fakeServer(409, { error: { code: 'mail_sender.in_use', message: 'En uso por: A, B' } });
		await expect(api.deleteMailSender(7, 5)).rejects.toMatchObject({ detail: { status: 409, code: 'mail_sender.in_use', message: 'En uso por: A, B' } });
	});

	it('connects, polls and disconnects the microsoft account of a sender', async () => {
		const session = { session_id: 's1', user_code: 'ABCD1234', verification_uri: 'https://microsoft.com/devicelogin', expires_at: '2026-01-01T00:15:00Z', interval: 5 };
		const connect = fakeServer(200, session);
		expect(await connect.api.connectMicrosoftSender(7, 5)).toEqual({
			sessionId: 's1',
			userCode: 'ABCD1234',
			verificationUri: 'https://microsoft.com/devicelogin',
			expiresAt: '2026-01-01T00:15:00Z',
			interval: 5
		});
		expect([connect.calls[0].method, connect.calls[0].url]).toEqual(['POST', `${base}/5/microsoft/connect`]);

		const poll = fakeServer(200, { status: 'connected', sender: { ...senderDto, auth_method: 'microsoft', oauth_email: 'me@outlook.com', oauth_status: 'connected' }, message: null });
		const result = await poll.api.pollMicrosoftSender(7, 5, 's1');
		expect([poll.calls[0].method, poll.calls[0].url]).toEqual(['POST', `${base}/5/microsoft/poll`]);
		expect(poll.calls[0].body).toEqual({ session_id: 's1' });
		expect(result.status).toBe('connected');
		expect(result.sender?.oauthEmail).toBe('me@outlook.com');

		const pending = fakeServer(200, { status: 'pending', sender: null, message: null });
		expect(await pending.api.pollMicrosoftSender(7, 5, 's1')).toEqual({ status: 'pending', sender: null, message: null });

		const gone = fakeServer(204, '');
		await gone.api.disconnectMicrosoftSender(7, 5);
		expect([gone.calls[0].method, gone.calls[0].url]).toEqual(['DELETE', `${base}/5/microsoft`]);
	});

	it('sends the manual email with the chosen sender or an empty body', async () => {
		const invoice = { id: 1, invoice_number: '1', date: '2026-01-01', client_id: 1, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD' };
		const { calls, api } = fakeServer(200, invoice);
		await api.sendInvoiceEmail(7, 1);
		await api.sendInvoiceEmail(7, 1, 5);
		expect(calls[0].url).toBe('http://h:8080/api/v1/accounts/7/invoices/1/email');
		expect(calls[0].body).toBeUndefined();
		expect(calls[1].body).toEqual({ sender_id: 5 });
	});

	it('sends the manual email with the chosen template, alone or with the sender', async () => {
		const invoice = { id: 1, invoice_number: '1', date: '2026-01-01', client_id: 1, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD' };
		const { calls, api } = fakeServer(200, invoice);
		await api.sendInvoiceEmail(7, 1, undefined, 8);
		await api.sendInvoiceEmail(7, 1, 5, 8);
		expect(calls[0].body).toEqual({ mail_template_id: 8 });
		expect(calls[1].body).toEqual({ sender_id: 5, mail_template_id: 8 });
	});
});

describe('HttpApi confirmed resend', () => {
	const invoice = { id: 1, invoice_number: '1', date: '2026-01-01', client_id: 1, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD' };

	it('sends confirm_resend only when it was asked for, alone or with the choices', async () => {
		const { calls, api } = fakeServer(200, invoice);
		await api.sendInvoiceEmail(7, 1, undefined, undefined, true);
		await api.sendInvoiceEmail(7, 1, 5, 8, true);
		await api.sendInvoiceEmail(7, 1, 5, 8, false);
		await api.sendInvoiceEmail(7, 1, 5);
		expect(calls[0].body).toEqual({ confirm_resend: true });
		expect(calls[1].body).toEqual({ sender_id: 5, mail_template_id: 8, confirm_resend: true });
		expect(calls[2].body).toEqual({ sender_id: 5, mail_template_id: 8 });
		expect(calls[3].body).toEqual({ sender_id: 5 });
	});
});

describe('HttpApi mail templates', () => {
	const base = 'http://h:8080/api/v1/accounts/7/mail-templates';
	const templateDto = { id: 5, name: 'Mensual', subject: '{{client_name}}', body: 'Hola', is_default: false };

	it('lists the templates', async () => {
		const { calls, api } = fakeServer(200, { templates: [templateDto] });
		expect(await api.listMailTemplates(7)).toEqual([{ id: 5, name: 'Mensual', subject: '{{client_name}}', body: 'Hola', isDefault: false }]);
		expect([calls[0].method, calls[0].url]).toEqual(['GET', base]);
	});

	it('creates and updates with only name, subject and body', async () => {
		const draft = { name: 'Mensual', subject: '{{client_name}}', body: 'Hola' };
		const created = fakeServer(201, templateDto);
		expect((await created.api.createMailTemplate(7, draft)).id).toBe(5);
		expect([created.calls[0].method, created.calls[0].url]).toEqual(['POST', base]);
		expect(created.calls[0].body).toEqual(draft);

		const updated = fakeServer(200, templateDto);
		await updated.api.updateMailTemplate(7, 5, { ...draft, name: 'Otro' });
		expect([updated.calls[0].method, updated.calls[0].url]).toEqual(['PUT', `${base}/5`]);
		expect(updated.calls[0].body).toEqual({ ...draft, name: 'Otro' });
	});

	it('deletes and marks the default', async () => {
		const gone = fakeServer(204, '');
		await gone.api.deleteMailTemplate(7, 5);
		expect([gone.calls[0].method, gone.calls[0].url]).toEqual(['DELETE', `${base}/5`]);

		const def = fakeServer(200, { ...templateDto, is_default: true });
		expect((await def.api.setDefaultMailTemplate(7, 5)).isDefault).toBe(true);
		expect([def.calls[0].method, def.calls[0].url]).toEqual(['PUT', `${base}/5/default`]);
	});

	it('surfaces the 409 in_use message', async () => {
		const { api } = fakeServer(409, { error: { code: 'mail_template.in_use', message: 'En uso por: Mensual' } });
		await expect(api.deleteMailTemplate(7, 5)).rejects.toMatchObject({ detail: { status: 409, code: 'mail_template.in_use' } });
	});

	it('reads the variables', async () => {
		const { calls, api } = fakeServer(200, { variables: [{ name: 'invoice_number', description: 'Número', example: 'F-000001' }] });
		expect(await api.listMailTemplateVariables(7)).toEqual([{ name: 'invoice_number', description: 'Número', example: 'F-000001' }]);
		expect(calls[0].url).toBe(`${base}/variables`);
	});

	it('previews with example values, or with an invoice', async () => {
		const { calls, api } = fakeServer(200, { subject: 'S', body: 'B' });
		expect(await api.previewMailTemplate(7, { subject: 'a', body: 'b' })).toEqual({ subject: 'S', body: 'B' });
		await api.previewMailTemplate(7, { subject: 'a', body: 'b' }, 12);
		expect([calls[0].method, calls[0].url]).toEqual(['POST', `${base}/preview`]);
		expect(calls[0].body).toEqual({ subject: 'a', body: 'b' });
		expect(calls[1].body).toEqual({ subject: 'a', body: 'b', invoice_id: 12 });
	});

	it('keeps the 422 unknown variable as the app error', async () => {
		const { api } = fakeServer(422, { error: { code: 'mail_template.unknown_variable', message: 'Variable desconocida: x' } });
		await expect(api.previewMailTemplate(7, { subject: '{{x}}', body: '' })).rejects.toMatchObject({ detail: { status: 422, code: 'mail_template.unknown_variable' } });
	});
});

describe('HttpApi backups', () => {
	const settingsDto = {
		enabled: true,
		frequency: 'weekly',
		weekday: 'friday',
		day_of_month: null,
		time: '03:30',
		timezone: 'America/Caracas',
		retention: 14,
		next_run_at: '2026-11-27T07:30:00Z'
	};
	const backupDto = {
		id: 3,
		kind: 'scheduled',
		status: 'succeeded',
		file_name: 'f.tar.gz',
		size_bytes: 2048,
		sha256: 'ab',
		error: null,
		created_by: null,
		created_at: '2026-11-25T00:00:00Z',
		started_at: '2026-11-25T00:00:01Z',
		finished_at: '2026-11-25T00:00:09Z'
	};

	it('reads and writes the settings without sending next_run_at', async () => {
		const { calls, api } = fakeServer(200, settingsDto);
		const loaded = await api.getBackupSettings();
		expect(calls[0].url).toBe('http://h:8080/api/v1/admin/backups/settings');
		expect(loaded).toEqual({
			enabled: true,
			frequency: 'weekly',
			weekday: 'friday',
			dayOfMonth: null,
			time: '03:30',
			timezone: 'America/Caracas',
			retention: 14,
			nextRunAt: '2026-11-27T07:30:00Z'
		});
		await api.putBackupSettings(loaded);
		expect(calls[1].method).toBe('PUT');
		expect(calls[1].url).toBe('http://h:8080/api/v1/admin/backups/settings');
		const { next_run_at, ...sent } = settingsDto;
		expect(next_run_at).toBeDefined();
		expect(calls[1].body).toEqual(sent);
	});

	it('lists, requests, downloads and deletes backups', async () => {
		const list = fakeServer(200, [backupDto]);
		expect(await list.api.listBackups()).toEqual([
			{
				id: 3,
				kind: 'scheduled',
				status: 'succeeded',
				fileName: 'f.tar.gz',
				sizeBytes: 2048,
				sha256: 'ab',
				error: null,
				createdBy: null,
				createdAt: '2026-11-25T00:00:00Z',
				startedAt: '2026-11-25T00:00:01Z',
				finishedAt: '2026-11-25T00:00:09Z'
			}
		]);
		expect(list.calls[0].url).toBe('http://h:8080/api/v1/admin/backups');

		const request = fakeServer(202, { ...backupDto, status: 'pending' });
		expect((await request.api.requestBackup()).status).toBe('pending');
		expect(request.calls[0]).toMatchObject({ method: 'POST', url: 'http://h:8080/api/v1/admin/backups' });
		expect(request.calls[0].body).toBeUndefined();

		const download = fakeServer(200, 'bytes');
		expect(await (await download.api.downloadBackup(3)).text()).toBe('bytes');
		expect(download.calls[0].url).toBe('http://h:8080/api/v1/admin/backups/3/download');

		const del = fakeServer(204, '');
		await del.api.deleteBackup(3);
		expect(del.calls[0]).toMatchObject({ method: 'DELETE', url: 'http://h:8080/api/v1/admin/backups/3' });
	});

	it('maps backend error codes', async () => {
		const { api } = fakeServer(409, { error: { code: 'backup.in_progress', message: 'busy' } });
		await expect(api.deleteBackup(3)).rejects.toSatisfy((e: AppError) => e.hasCode('backup.in_progress'));
	});
});

describe('HttpApi attachments', () => {
	it('toggles send_by_email with a PUT on the attachment', async () => {
		const { calls, api } = fakeServer(200, { id: 7, invoice_id: 3, file_name: 'a.pdf', send_by_email: true });
		const updated = await api.setAttachmentSendByEmail(2, 3, 7, true);
		expect(calls[0].method).toBe('PUT');
		expect(calls[0].url).toContain('/accounts/2/invoices/3/attachments/7/send-by-email');
		expect(calls[0].body).toEqual({ send_by_email: true });
		expect(updated.sendByEmail).toBe(true);
	});
});

describe('HttpApi passkeys', () => {
	const challenge = { challenge_id: 'c1', options: { publicKey: { challenge: 'abc' } } };
	const passkey = { id: 'p1', name: 'Android', created_at: '2026-01-02T03:04:05Z', last_used_at: null };

	it('maps has_passkeys on the user, false by default', async () => {
		expect(await fakeServer(200, { id: 1, username: 'ana', has_passkeys: true }).api.me()).toMatchObject({ hasPasskeys: true });
		expect(await fakeServer(200, { id: 1, username: 'ana' }).api.me()).toMatchObject({ hasPasskeys: false });
	});

	it('starts a registration with the password', async () => {
		const { calls, api } = fakeServer(200, challenge);
		expect(await api.passkeyRegisterStart('pw')).toEqual({ challengeId: 'c1', options: { publicKey: { challenge: 'abc' } } });
		expect(calls[0].url).toBe('http://h:8080/api/v1/me/passkeys/register/start');
		expect(calls[0].method).toBe('POST');
		expect(calls[0].body).toEqual({ password: 'pw' });
	});

	it('finishes a registration and maps the passkey', async () => {
		const { calls, api } = fakeServer(201, passkey);
		expect(await api.passkeyRegisterFinish('c1', 'Android', { id: 'x' })).toEqual({ id: 'p1', name: 'Android', createdAt: '2026-01-02T03:04:05Z', lastUsedAt: null });
		expect(calls[0].url).toBe('http://h:8080/api/v1/me/passkeys/register/finish');
		expect(calls[0].body).toEqual({ challenge_id: 'c1', name: 'Android', credential: { id: 'x' } });
	});

	it('lists and deletes passkeys', async () => {
		const listed = fakeServer(200, [{ ...passkey, last_used_at: '2026-02-01T00:00:00Z' }]);
		expect(await listed.api.listPasskeys()).toEqual([{ id: 'p1', name: 'Android', createdAt: '2026-01-02T03:04:05Z', lastUsedAt: '2026-02-01T00:00:00Z' }]);
		const removed = fakeServer(204, '');
		await removed.api.deletePasskey('p/1');
		expect(removed.calls[0].method).toBe('DELETE');
		expect(removed.calls[0].url).toBe('http://h:8080/api/v1/me/passkeys/p%2F1');
	});

	it('signs in with a passkey', async () => {
		const start = fakeServer(200, challenge);
		expect((await start.api.passkeyLoginStart()).challengeId).toBe('c1');
		expect(start.calls[0].url).toBe('http://h:8080/api/v1/auth/login/passkey/start');
		const finish = fakeServer(200, { token: 't', expires_at: 'e', user: { id: 1, username: 'ana', has_passkeys: true } });
		const login = await finish.api.passkeyLoginFinish('c1', { id: 'x' });
		expect(login).toMatchObject({ token: 't', expiresAt: 'e', user: { username: 'ana', hasPasskeys: true } });
		expect(finish.calls[0].body).toEqual({ challenge_id: 'c1', credential: { id: 'x' } });
	});
});
