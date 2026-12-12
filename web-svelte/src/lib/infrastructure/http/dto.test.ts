import { describe, expect, it } from 'vitest';
import { fromInvoice, fromMailTemplate, fromMailSender, toAttachment, toExport, toInvoice, toMailSender, toMailSenderList, toMailTemplate, toMailTemplateList, toMailTemplatePreview, toMailTemplateVariables, toMicrosoftPoll, toRateSuggestion } from './dto';

const base = { available: true, rate: 36.5, source: 'BCV', source_url: 'https://bcv.org.ve', fetched_at: '2026-01-01T00:00:00Z' };

describe('toExport', () => {
	it('maps movement kind and generic count without changing the invoice count', () => {
		expect(toExport({ id: 1, kind: 'movement_csv', record_count: 7, invoice_count: 0 })).toMatchObject({
			kind: 'movement_csv',
			recordCount: 7,
			invoiceCount: 0
		});
	});

	it('defaults a legacy invoice response to ZIP and its invoice count', () => {
		expect(toExport({ id: 2, direction: 'received', invoice_count: 3 })).toMatchObject({
			kind: 'invoice_zip',
			recordCount: 3,
			invoiceCount: 3,
			direction: 'received'
		});
	});
});

describe('toRateSuggestion', () => {
	it('maps age_seconds and stale', () => {
		expect(toRateSuggestion({ ...base, age_seconds: 240, stale: true })).toEqual({
			available: true,
			rate: 36.5,
			source: 'BCV',
			sourceUrl: 'https://bcv.org.ve',
			fetchedAt: '2026-01-01T00:00:00Z',
			ageSeconds: 240,
			stale: true
		});
	});

	it('passes stale false through', () => {
		expect(toRateSuggestion({ ...base, age_seconds: 0, stale: false })).toMatchObject({ ageSeconds: 0, stale: false });
	});

	it('omits the fields when an older backend does not send them', () => {
		const result = toRateSuggestion(base);
		expect(result).toMatchObject({ available: true, rate: 36.5 });
		expect(result).not.toHaveProperty('ageSeconds');
		expect(result).not.toHaveProperty('stale');
	});

	it('ignores invalid ages', () => {
		expect(toRateSuggestion({ ...base, age_seconds: -1 })).not.toHaveProperty('ageSeconds');
	});
});

describe('toAttachment', () => {
	it('maps send_by_email and defaults to false when missing', () => {
		const dto = { id: 1, invoice_id: 2, file_name: 'a.pdf' };
		expect(toAttachment(dto).sendByEmail).toBe(false);
		expect(toAttachment({ ...dto, send_by_email: true }).sendByEmail).toBe(true);
	});
});

describe('toInvoice email recipients', () => {
	const invoice = { id: 1, invoice_number: '1', date: '2026-01-01', client_id: 1, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD' };

	it('maps email_cc and email_bcc', () => {
		expect(toInvoice({ ...invoice, email_cc: ['a@x.com'], email_bcc: ['b@x.com'] })).toMatchObject({ emailCc: ['a@x.com'], emailBcc: ['b@x.com'] });
	});

	it('defaults both to empty lists', () => {
		expect(toInvoice(invoice)).toMatchObject({ emailCc: [], emailBcc: [] });
	});
});

describe('toInvoice sender', () => {
	const invoice = { id: 1, invoice_number: '1', date: '2026-01-01', client_id: 1, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD' };

	it('maps email_sender_id and emailed_via', () => {
		const mapped = toInvoice({ ...invoice, emailed_at: '2026-01-02T00:00:00Z', emailed_to: 'a@b.co', email_sender_id: 4, emailed_via: 'Ventas' });
		expect(mapped.emailSenderId).toBe(4);
		expect(mapped.email.emailedVia).toBe('Ventas');
	});

	it('defaults both to null', () => {
		const mapped = toInvoice(invoice);
		expect(mapped.emailSenderId).toBeNull();
		expect(mapped.email.emailedVia).toBeNull();
	});
});

describe('mail sender dto', () => {
	const sender = {
		id: 3,
		name: 'Ventas',
		is_default: true,
		host: 'smtp.gmail.com',
		port: 587,
		tls: 'starttls',
		username: 'v@gmail.com',
		from_email: 'v@gmail.com',
		from_name: 'V',
		enabled: true,
		password_set: true,
		auth_method: 'microsoft',
		oauth_email: 'v@outlook.com',
		oauth_status: 'reconnect_required'
	};

	it('maps a sender', () => {
		expect(toMailSender(sender)).toEqual({
			id: 3,
			name: 'Ventas',
			isDefault: true,
			host: 'smtp.gmail.com',
			port: 587,
			tls: 'starttls',
			username: 'v@gmail.com',
			fromEmail: 'v@gmail.com',
			fromName: 'V',
			enabled: true,
			passwordSet: true,
			authMethod: 'microsoft',
			oauthEmail: 'v@outlook.com',
			oauthStatus: 'reconnect_required'
		});
	});

	it('maps the list with microsoft_available', () => {
		const list = toMailSenderList({ senders: [sender], microsoft_available: true });
		expect([list.senders.length, list.microsoftAvailable]).toEqual([1, true]);
		expect(toMailSenderList({ senders: [] , microsoft_available: false }).microsoftAvailable).toBe(false);
	});

	it('maps a poll result with a sender', () => {
		expect(toMicrosoftPoll({ status: 'connected', sender, message: null }).sender?.name).toBe('Ventas');
		expect(toMicrosoftPoll({ status: 'pending', sender: null, message: null }).sender).toBeNull();
	});

	it('sends the name and the typed password only, never read-only fields', () => {
		const body = fromMailSender({ ...toMailSender(sender), name: '  Ventas ' }, '');
		expect(body).toMatchObject({ name: 'Ventas', host: 'smtp.gmail.com', from_email: 'v@gmail.com' });
		for (const key of ['id', 'is_default', 'password', 'password_set', 'auth_method', 'oauth_email', 'oauth_status']) expect(body).not.toHaveProperty(key);
		expect(fromMailSender(toMailSender(sender), 'pw')).toMatchObject({ password: 'pw' });
	});
});

describe('toInvoice template', () => {
	const invoice = { id: 1, invoice_number: '1', date: '2026-01-01', client_id: 1, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD' };

	it('maps email_template_id and emailed_template', () => {
		const mapped = toInvoice({ ...invoice, emailed_at: '2026-01-02T00:00:00Z', emailed_to: 'a@b.co', email_template_id: 3, emailed_template: 'Mensual' });
		expect(mapped.emailTemplateId).toBe(3);
		expect(mapped.email.emailedTemplate).toBe('Mensual');
	});

	it('defaults both to null', () => {
		const mapped = toInvoice(invoice);
		expect(mapped.emailTemplateId).toBeNull();
		expect(mapped.email.emailedTemplate).toBeNull();
	});
});

describe('toInvoice unconfirmed email', () => {
	const invoice = { id: 1, invoice_number: '1', date: '2026-01-01', client_id: 1, currency_code: 'USD', exchange_rate: 1, rate_currency_code: 'USD' };

	it('reads email_unconfirmed', () => {
		expect(toInvoice({ ...invoice, email_unconfirmed: true }).email.unconfirmed).toBe(true);
		expect(toInvoice({ ...invoice, email_unconfirmed: false }).email.unconfirmed).toBe(false);
	});

	it('defaults to not unconfirmed when the field is absent (an older server)', () => {
		expect(toInvoice(invoice).email.unconfirmed).toBe(false);
	});
});

describe('mail templates', () => {
	const templateDto = { id: 3, name: 'Mensual', subject: '{{client_name}} Factura {{invoice_number}}', body: 'Hola', is_default: true };

	it('maps a template and its list', () => {
		expect(toMailTemplate(templateDto)).toEqual({ id: 3, name: 'Mensual', subject: '{{client_name}} Factura {{invoice_number}}', body: 'Hola', isDefault: true });
		expect(toMailTemplateList({ templates: [templateDto] })).toEqual([toMailTemplate(templateDto)]);
	});

	it('sends only name, subject and body', () => {
		expect(fromMailTemplate({ name: 'A', subject: 'B', body: 'C' })).toEqual({ name: 'A', subject: 'B', body: 'C' });
		expect(fromMailTemplate({ ...toMailTemplate(templateDto) })).toEqual({ name: 'Mensual', subject: templateDto.subject, body: 'Hola' });
	});

	it('maps the variables and the preview', () => {
		expect(toMailTemplateVariables({ variables: [{ name: 'client_name', description: 'Cliente', example: 'ACME' }] })).toEqual([{ name: 'client_name', description: 'Cliente', example: 'ACME' }]);
		expect(toMailTemplatePreview({ subject: 'S', body: 'B' })).toEqual({ subject: 'S', body: 'B' });
	});
});

describe('invoice exchange_rate_source', () => {
	const invoice = { id: 1, direction: 'issued', invoice_number: '1', date: '2026-01-01', client_id: 1, currency_code: 'VES', currency_symbol: 'Bs', exchange_rate: 1084.5, rate_currency_code: 'USDT', rate_currency_symbol: 'USDT', items: [], taxes: [], status: 'PENDIENTE' } as unknown as Parameters<typeof toInvoice>[0];

	it('round trips the source', () => {
		const mapped = toInvoice({ ...invoice, exchange_rate_source: 'binance_p2p' } as typeof invoice);
		expect(mapped.exchangeRateSource).toBe('binance_p2p');
		expect(fromInvoice(mapped).exchange_rate_source).toBe('binance_p2p');
	});

	it('reads a legacy response without it as null and sends null', () => {
		const mapped = toInvoice(invoice);
		expect(mapped.exchangeRateSource).toBeNull();
		expect(fromInvoice(mapped).exchange_rate_source).toBeNull();
	});
});

describe('note amounts-in', () => {
	const legacy = { id: 1, direction: 'issued', invoice_number: '1', date: '2026-01-01', client_id: 1, currency_code: 'VES', currency_symbol: 'Bs', exchange_rate: 40, rate_currency_code: 'USD', rate_currency_symbol: '$', items: [{ description: 'a', quantity: 1, unit_price: 400 }], taxes: [], status: 'PENDIENTE' } as unknown as Parameters<typeof toInvoice>[0];

	it('defaults a legacy response to invoice and null base prices', () => {
		const mapped = toInvoice(legacy);
		expect(mapped.amountsIn).toBe('invoice');
		expect(mapped.items[0].baseUnitPrice).toBeNull();
		const body = fromInvoice(mapped);
		expect(body.amounts_in).toBe('invoice');
		expect(body.items[0]).toEqual({ description: 'a', quantity: 1, unit_price: 400, base_unit_price: null });
	});

	it('round-trips a base note and sends the converted price beside the base one', () => {
		const dto = { ...legacy, amounts_in: 'base', items: [{ description: 'a', quantity: 1, unit_price: 400, base_unit_price: 10 }] } as typeof legacy;
		const mapped = toInvoice(dto);
		expect(mapped).toMatchObject({ amountsIn: 'base' });
		expect(mapped.items[0]).toMatchObject({ unitPrice: 400, baseUnitPrice: 10 });
		const body = fromInvoice(mapped);
		expect(body.amounts_in).toBe('base');
		expect(body.items[0]).toEqual({ description: 'a', quantity: 1, unit_price: 400, base_unit_price: 10 });
	});
});

describe('note attach_pdf flag', () => {
	const legacy = { id: 1, direction: 'issued', invoice_number: '1', date: '2026-01-01', client_id: 1, currency_code: 'VES', exchange_rate: 1, rate_currency_code: 'VES', items: [], taxes: [], status: 'PENDIENTE' } as unknown as Parameters<typeof toInvoice>[0];

	it('defaults a legacy response to true and sends it', () => {
		const mapped = toInvoice(legacy);
		expect(mapped.attachPdf).toBe(true);
		expect(fromInvoice(mapped).attach_pdf).toBe(true);
	});

	it('round-trips a note with the flag off', () => {
		const mapped = toInvoice({ ...legacy, attach_pdf: false } as typeof legacy);
		expect(mapped.attachPdf).toBe(false);
		expect(fromInvoice(mapped).attach_pdf).toBe(false);
	});
});
