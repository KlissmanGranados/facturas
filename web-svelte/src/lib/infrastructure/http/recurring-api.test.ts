import { describe, expect, it } from 'vitest';
import { newRecurring } from '#lib/domain';
import { HttpApi } from './api';
import { fromRecurring, toRecurring, toRun } from './recurring-dto';

function fakeServer(status: number, body: unknown) {
	const calls: { url: string; method: string; body: unknown }[] = [];
	const fetcher = (async (input: RequestInfo | URL, init?: RequestInit) => {
		calls.push({ url: String(input), method: init?.method ?? 'GET', body: typeof init?.body === 'string' ? JSON.parse(init.body) : undefined });
		return new Response(status === 204 ? null : JSON.stringify(body), { status });
	}) as typeof fetch;
	return { calls, api: new HttpApi('http://h:8080', fetcher) };
}

const dto = {
	id: 5,
	client_id: 7,
	name: 'Retainer',
	notes: 'thanks',
	currency_code: 'USD',
	currency_symbol: '$',
	rate_currency_code: 'VES',
	rate_currency_symbol: 'Bs',
	items: [{ description: 'Service', quantity: 2, unit_price: 50 }],
	taxes: [{ tax_id: null, key: 't1', name: 'IVA', rate: 16 }],
	withholdings: [],
	frequency: 'monthly',
	weekday: null,
	day_of_month: 31,
	time: '08:00',
	timezone: 'America/Caracas',
	start_date: '2026-12-01',
	end_date: null,
	active: true,
	auto_send: false,
	next_run_at: '2026-12-31T12:00:00Z',
	last_run_at: null,
	created_at: '2026-11-01T00:00:00Z',
	updated_at: '2026-11-01T00:00:00Z'
};

const runDto = {
	id: 9,
	period_key: '2026-12',
	scheduled_for: '2026-12-31T12:00:00Z',
	status: 'created',
	invoice_id: 44,
	error: null,
	email_status: 'sent',
	created_at: '2026-12-31T12:00:01Z'
};

const invoiceDto = {
	id: 44,
	invoice_number: '000044',
	date: '2026-12-31',
	client_id: 7,
	currency_code: 'USD',
	exchange_rate: 36.5,
	rate_currency_code: 'VES',
	recurring_invoice_id: 5
};

describe('recurring dto mapping', () => {
	it('maps the wire shape to the domain and back (snake_case round trip)', () => {
		const r = toRecurring(dto);
		expect(r).toMatchObject({ id: 5, clientId: 7, name: 'Retainer', active: true, autoSend: false, nextRunAt: '2026-12-31T12:00:00Z' });
		expect(r.schedule).toMatchObject({ frequency: 'monthly', weekday: null, dayOfMonth: 31, time: '08:00', startDate: '2026-12-01', endDate: null });
		expect(r.template.items[0]).toMatchObject({ description: 'Service', quantity: 2, unitPrice: 50 });
		expect(r.template.currencyCode).toBe('USD');
		expect(fromRecurring(r)).toEqual({
			client_id: 7,
			name: 'Retainer',
			notes: 'thanks',
			currency_code: 'USD',
			currency_symbol: '$',
			rate_currency_code: 'VES',
			rate_currency_symbol: 'Bs',
			items: dto.items,
			taxes: dto.taxes,
			withholdings: [],
			frequency: 'monthly',
			weekday: null,
			day_of_month: 31,
			time: '08:00',
			timezone: 'America/Caracas',
			start_date: '2026-12-01',
			end_date: null,
			active: true,
			auto_send: false,
			cc: [],
			bcc: [],
			sender_id: null,
			mail_template_id: null,
			amounts_in: 'invoice',
			attach_pdf: true,
			fiscal: true
		});
	});

	it('round-trips the tax keys and base_tax_key of a template', () => {
		const wire = {
			...dto,
			taxes: [{ tax_id: 1, key: 't4', name: 'IVA', rate: 16 }],
			withholdings: [{ withholding_id: 2, name: 'Ret. IVA', rate: 100, base: 'tax', base_tax_key: 't4', subtrahend: null, subtrahend_currency_code: null, subtrahend_currency_symbol: null }]
		};
		const r = toRecurring(wire);
		expect(r.template.taxes[0].key).toBe('t4');
		expect(r.template.withholdings[0]).toMatchObject({ base: 'tax', baseTaxKey: 't4' });
		expect(fromRecurring(r)).toMatchObject({ taxes: wire.taxes, withholdings: wire.withholdings });
	});

	it('round-trips fiscal, defaulting to true', () => {
		expect(toRecurring(dto).fiscal).toBe(true);
		expect(newRecurring(1).fiscal).toBe(true);
		const nonFiscal = toRecurring({ ...dto, fiscal: false });
		expect(nonFiscal.fiscal).toBe(false);
		expect(fromRecurring(nonFiscal)).toMatchObject({ fiscal: false });
	});

	it('round-trips sender_id, null meaning the default sender', () => {
		const r = toRecurring({ ...dto, sender_id: 3 });
		expect(r.senderId).toBe(3);
		expect(fromRecurring(r)).toMatchObject({ sender_id: 3 });
		expect(toRecurring(dto).senderId).toBeNull();
		expect(newRecurring(1).senderId).toBeNull();
	});

	it('round-trips mail_template_id, null meaning the default template', () => {
		const r = toRecurring({ ...dto, mail_template_id: 4 });
		expect(r.mailTemplateId).toBe(4);
		expect(fromRecurring(r)).toMatchObject({ mail_template_id: 4 });
		expect(toRecurring(dto).mailTemplateId).toBeNull();
		expect(newRecurring(1).mailTemplateId).toBeNull();
	});

	it('round-trips cc and bcc, defaulting to empty lists', () => {
		const r = toRecurring({ ...dto, cc: ['a@x.com'], bcc: ['b@x.com', 'c@x.com'] });
		expect(r).toMatchObject({ cc: ['a@x.com'], bcc: ['b@x.com', 'c@x.com'] });
		expect(fromRecurring(r)).toMatchObject({ cc: ['a@x.com'], bcc: ['b@x.com', 'c@x.com'] });
		expect(toRecurring(dto)).toMatchObject({ cc: [], bcc: [] });
		expect(newRecurring(1)).toMatchObject({ cc: [], bcc: [] });
	});

	it('sends only the field that applies to the frequency', () => {
		const weekly = { ...newRecurring(1), schedule: { ...newRecurring(1).schedule, frequency: 'weekly' as const, weekday: 'friday' as const, dayOfMonth: 15 } };
		expect(fromRecurring(weekly)).toMatchObject({ frequency: 'weekly', weekday: 'friday', day_of_month: null });
		const biweekly = { ...weekly, schedule: { ...weekly.schedule, frequency: 'biweekly' as const } };
		expect(fromRecurring(biweekly)).toMatchObject({ weekday: null, day_of_month: null });
	});

	it('maps a run', () => {
		expect(toRun(runDto)).toEqual({
			id: 9,
			periodKey: '2026-12',
			scheduledFor: '2026-12-31T12:00:00Z',
			status: 'created',
			invoiceId: 44,
			error: null,
			emailStatus: 'sent',
			rate: null,
			createdAt: '2026-12-31T12:00:01Z'
		});
		expect(toRun({ ...runDto, rate: 40 }).rate).toBe(40);
	});

	it('round-trips amounts_in, defaulting to invoice', () => {
		expect(toRecurring(dto).amountsIn).toBe('invoice');
		expect(newRecurring(1).amountsIn).toBe('invoice');
		const base = toRecurring({ ...dto, amounts_in: 'base' });
		expect(base.amountsIn).toBe('base');
		expect(fromRecurring(base)).toMatchObject({ amounts_in: 'base' });
		expect(toRecurring({ ...dto, amounts_in: 'weird' }).amountsIn).toBe('invoice');
	});
});

describe('HttpApi recurring invoices', () => {
	it('lists, optionally by client', async () => {
		const { calls, api } = fakeServer(200, [dto]);
		const all = await api.listRecurring(3);
		await api.listRecurring(3, 7);
		expect(all[0].id).toBe(5);
		expect(calls[0].url).toBe('http://h:8080/api/v1/accounts/3/recurring-invoices');
		expect(calls[1].url).toBe('http://h:8080/api/v1/accounts/3/recurring-invoices?client_id=7');
	});

	it('creates, updates and deletes on the right routes', async () => {
		const { calls, api } = fakeServer(200, dto);
		const r = toRecurring(dto);
		await api.createRecurring(3, { ...r, id: null });
		await api.updateRecurring(3, r);
		await api.deleteRecurring(3, 5);
		expect(calls.map((c) => `${c.method} ${c.url}`)).toEqual([
			'POST http://h:8080/api/v1/accounts/3/recurring-invoices',
			'PUT http://h:8080/api/v1/accounts/3/recurring-invoices/5',
			'DELETE http://h:8080/api/v1/accounts/3/recurring-invoices/5'
		]);
		expect(calls[0].body).toMatchObject({ client_id: 7, name: 'Retainer' });
	});

	it('toggles active and auto-send with their own bodies', async () => {
		const { calls, api } = fakeServer(200, dto);
		await api.setRecurringActive(3, 5, false);
		await api.setRecurringAutoSend(3, 5, true);
		expect(calls[0]).toMatchObject({ method: 'PUT', url: 'http://h:8080/api/v1/accounts/3/recurring-invoices/5/active', body: { active: false } });
		expect(calls[1]).toMatchObject({ method: 'PUT', url: 'http://h:8080/api/v1/accounts/3/recurring-invoices/5/auto-send', body: { auto_send: true } });
	});

	it('lists runs', async () => {
		const { calls, api } = fakeServer(200, [runDto]);
		const runs = await api.listRecurringRuns(3, 5);
		expect(calls[0].url).toBe('http://h:8080/api/v1/accounts/3/recurring-invoices/5/runs');
		expect(runs[0].invoiceId).toBe(44);
	});

	it('generates now: parses a created invoice', async () => {
		const { calls, api } = fakeServer(201, { run: runDto, invoice: invoiceDto });
		const result = await api.generateRecurring(3, 5);
		expect(calls[0]).toMatchObject({ method: 'POST', url: 'http://h:8080/api/v1/accounts/3/recurring-invoices/5/generate' });
		expect(result.run.status).toBe('created');
		expect(result.invoice?.invoiceNumber).toBe('000044');
		expect(result.invoice?.recurringInvoiceId).toBe(5);
	});

	it('generates now: invoice null', async () => {
		const { api } = fakeServer(201, { run: { ...runDto, status: 'skipped', invoice_id: null }, invoice: null });
		const result = await api.generateRecurring(3, 5);
		expect(result.invoice).toBeNull();
		expect(result.run.status).toBe('skipped');
	});

	it('round-trips attach_pdf, defaulting to true', () => {
		expect(toRecurring(dto).attachPdf).toBe(true);
		expect(newRecurring(1).attachPdf).toBe(true);
		const off = toRecurring({ ...dto, attach_pdf: false });
		expect(off.attachPdf).toBe(false);
		expect(fromRecurring(off)).toMatchObject({ attach_pdf: false });
		expect(fromRecurring(toRecurring(dto))).toMatchObject({ attach_pdf: true });
	});
});
