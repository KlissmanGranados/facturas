import { describe, expect, it } from 'vitest';
import { newRecurring, autoSendBlocked, clampsToMonthEnd, validateRecurring, parseRunStatus, parseFrequency } from './recurring';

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
});
