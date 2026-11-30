import { describe, expect, it } from 'vitest';
import { previewConvertedTotal, newRecurring, autoSendBlocked, clampsToMonthEnd, validateRecurring, parseRunStatus, parseFrequency } from './recurring';

describe('recurring domain', () => {
	it('starts as an active monthly template with auto send off', () => {
		const r = newRecurring(7);
		expect(r).toMatchObject({ id: null, clientId: 7, active: true, autoSend: false });
		expect(r.schedule).toMatchObject({ frequency: 'monthly', dayOfMonth: 1, timezone: 'America/Caracas' });
	});

	it('blocks auto send only when the client has no billing email', () => {
		expect(autoSendBlocked('')).toBe(true);
		expect(autoSendBlocked('   ')).toBe(true);
		expect(autoSendBlocked('a@b.co')).toBe(false);
	});

	it('flags days 29-31 as clamped to the month end', () => {
		expect([28, 29, 30, 31].map(clampsToMonthEnd)).toEqual([false, true, true, true]);
	});

	it('parses unknown wire values defensively', () => {
		expect(parseRunStatus('created')).toBe('created');
		expect(parseRunStatus('weird')).toBe('failed');
		expect(parseFrequency('biweekly')).toBe('biweekly');
		expect(parseFrequency('x')).toBe('monthly');
	});

	it('validates the form like the server', () => {
		const ok = { ...newRecurring(1), name: 'Retainer' };
		ok.template.items = [{ id: null, invoiceId: null, description: 'S', quantity: 1, unitPrice: 10 }];
		expect(validateRecurring(ok)).toBeNull();
		expect(validateRecurring({ ...ok, name: ' ' })).toBe('recurring.err_name');
		expect(validateRecurring({ ...ok, template: { ...ok.template, items: [] } })).toBe('recurring.err_items');
		expect(validateRecurring({ ...ok, schedule: { ...ok.schedule, dayOfMonth: 32 } })).toBe('recurring.err_day');
		expect(validateRecurring({ ...ok, schedule: { ...ok.schedule, frequency: 'weekly', weekday: null } })).toBe('recurring.err_weekday');
		expect(validateRecurring({ ...ok, schedule: { ...ok.schedule, time: '25:00' } })).toBe('recurring.err_time');
		expect(validateRecurring({ ...ok, schedule: { ...ok.schedule, startDate: '' } })).toBe('recurring.err_start');
		expect(validateRecurring({ ...ok, schedule: { ...ok.schedule, startDate: '2026-12-01', endDate: '2026-11-01' } })).toBe('recurring.err_end');
	});

	it('requires different currencies when the amounts are in a base currency', () => {
		const ok = { ...newRecurring(1), name: 'Retainer' };
		ok.template.items = [{ id: null, invoiceId: null, description: 'S', quantity: 1, unitPrice: 10 }];
		ok.template.currencyCode = 'VES';
		ok.template.rateCurrencyCode = 'ves ';
		expect(validateRecurring({ ...ok, amountsIn: 'invoice' })).toBeNull();
		expect(validateRecurring({ ...ok, amountsIn: 'base' })).toBe('recurring.err_base_same');
		expect(validateRecurring({ ...ok, amountsIn: 'base', template: { ...ok.template, rateCurrencyCode: 'USD' } })).toBeNull();
	});

	it('previews the converted total rounding each unit price like the server', () => {
		const t = newRecurring(1).template;
		t.items = [{ id: null, invoiceId: null, description: 'Servicio mensual', quantity: 1, unitPrice: 1200 }];
		expect(previewConvertedTotal(t, 40)).toBe(48000);
		// unit price round(0.333 * 1.005 = 0.334665) = 0.33, then 3 * 0.33 = 0.99
		t.items = [{ id: null, invoiceId: null, description: 'x', quantity: 3, unitPrice: 0.333 }];
		expect(previewConvertedTotal(t, 1.005)).toBe(0.99);
		t.taxes = [{ id: null, taxId: null, key: 't1', name: 'IVA', rate: 16 }];
		t.items = [{ id: null, invoiceId: null, description: 'S', quantity: 1, unitPrice: 100 }];
		expect(previewConvertedTotal(t, 40)).toBe(4640);
	});
});
