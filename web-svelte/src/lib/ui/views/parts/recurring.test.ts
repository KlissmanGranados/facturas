import { describe, expect, it } from 'vitest';
import { text, type Params } from '#lib/i18n/catalog';
import { autoSendWithoutPdf, newRecurring, type RecurringSchedule } from '#lib/domain';
import { amountsSummary, applyTemplateEditor, autoSendToggle, autoSendPdfWarning, runEmailLabel, runErrorLabel, runRateLabel, scheduleSummary, templateEditor } from './recurring';
import { EditorState } from '../../editor.svelte';
import { newInvoice } from '#lib/domain';

const schedule = (patch: Partial<RecurringSchedule>): RecurringSchedule => ({ ...newRecurring(1).schedule, time: '09:00', ...patch });
const es = (key: string, params?: Params) => text('es', key, params);
const en = (key: string, params?: Params) => text('en', key, params);

describe('scheduleSummary', () => {
	it('summarizes a monthly schedule in Spanish and English', () => {
		const s = schedule({ frequency: 'monthly', dayOfMonth: 15 });
		expect(scheduleSummary(s, es)).toBe('Mensual, día 15 a las 09:00');
		expect(scheduleSummary(s, en)).toBe('Monthly, day 15 at 09:00');
	});

	it('adds the month-end note for days 29-31 only', () => {
		expect(scheduleSummary(schedule({ frequency: 'monthly', dayOfMonth: 31 }), es)).toContain('último día');
		expect(scheduleSummary(schedule({ frequency: 'monthly', dayOfMonth: 31 }), en)).toContain('last day');
		expect(scheduleSummary(schedule({ frequency: 'monthly', dayOfMonth: 28 }), es)).not.toContain('último');
	});

	it('summarizes weekly and biweekly', () => {
		expect(scheduleSummary(schedule({ frequency: 'weekly', weekday: 'friday' }), es)).toBe('Semanal, viernes a las 09:00');
		expect(scheduleSummary(schedule({ frequency: 'weekly', weekday: 'friday' }), en)).toBe('Weekly, Friday at 09:00');
		expect(scheduleSummary(schedule({ frequency: 'biweekly' }), es)).toBe('Quincenal, a las 09:00');
	});
});

describe('autoSendToggle', () => {
	it('is disabled with an explanation when the client has no billing email', () => {
		expect(autoSendToggle('', false, true)).toEqual({ disabled: true, reason: 'recurring.auto_send_no_email' });
		expect(autoSendToggle('a@b.co', false, true)).toEqual({ disabled: false, reason: null });
	});

	it('stays enabled to switch off an already-on flag, and is disabled for readers', () => {
		expect(autoSendToggle('', true, true)).toEqual({ disabled: false, reason: null });
		expect(autoSendToggle('a@b.co', false, false)).toEqual({ disabled: true, reason: null });
	});
});

describe('template editor (shared invoice editor state)', () => {
	it('keeps the lines of a saved template, and starts a new one with a blank line like the invoice editor', () => {
		const fresh = templateEditor(newRecurring(1).template);
		expect(fresh.items).toHaveLength(1);
		expect(fresh.items[0].description).toBe('');
		// Same as the plain invoice editor: an unsaved invoice opens with one blank line.
		expect(new EditorState(newInvoice('issued')).items).toHaveLength(1);

		const saved = newRecurring(1).template;
		saved.items = [
			{ id: null, invoiceId: null, description: 'A', quantity: 2, unitPrice: 5 },
			{ id: null, invoiceId: null, description: 'B', quantity: 1, unitPrice: 1 }
		];
		const editor = templateEditor(saved);
		expect(editor.items.map((item) => item.description)).toEqual(['A', 'B']);
	});

	it('applies the edited content back, dropping blank lines', () => {
		const recurring = newRecurring(1);
		const editor = templateEditor(recurring.template);
		editor.items[0].description = ' Service ';
		editor.items.push({ id: null, invoiceId: null, description: '  ', quantity: 1, unitPrice: 0 });
		editor.invoice.notes = 'n';
		const applied = applyTemplateEditor(recurring, editor.invoice, editor.items);
		expect(applied.template.items.map((item) => item.description)).toEqual(['Service']);
		expect(applied.template.notes).toBe('n');
	});
});

describe('base currency summaries', () => {
	const base = () => {
		const r = newRecurring(1);
		r.amountsIn = 'base';
		r.template.currencyCode = 'VES';
		r.template.currencySymbol = 'Bs';
		r.template.rateCurrencyCode = 'USD';
		r.template.rateCurrencySymbol = '$';
		r.template.items = [{ id: null, invoiceId: null, description: 'Servicio mensual', quantity: 1, unitPrice: 1200 }];
		return r;
	};

	it('shows "{total} {base} → {final}" only for base templates', () => {
		expect(amountsSummary(base(), es)).toBe('1.200,00 USD → VES');
		expect(amountsSummary({ ...base(), amountsIn: 'invoice' }, es)).toBeNull();
	});

	it('labels the rate a run used, nothing when it has none', () => {
		const r = base();
		expect(runRateLabel(40, r.template, es)).toBe('Tasa: 1 USD = 40,00 Bs');
		expect(runRateLabel(40, r.template, en)).toBe('Rate: 1 USD = 40,00 Bs');
		expect(runRateLabel(null, r.template, es)).toBeNull();
	});
});

describe('autoSendWithoutPdf', () => {
	it('warns only when auto-send is on and the PDF flag is off', () => {
		expect(autoSendWithoutPdf({ autoSend: true, attachPdf: false })).toBe(true);
		expect(autoSendWithoutPdf({ autoSend: true, attachPdf: true })).toBe(false);
		expect(autoSendWithoutPdf({ autoSend: false, attachPdf: false })).toBe(false);
	});
});

describe('skipped run email', () => {
	it('labels the skipped status and its nothing_to_send reason', () => {
		expect(runEmailLabel('skipped', es)).toBe('Omitido');
		expect(runErrorLabel('nothing_to_send', es)).toBe('Nada que enviar: la nota no lleva el PDF ni adjuntos.');
		expect(runErrorLabel('nothing_to_send', en)).toBe('Nothing to send: the note has no PDF and no attachments.');
		expect(runErrorLabel('boom', es)).toBe('boom');
		expect(runErrorLabel(null, es)).toBeNull();
	});
});

describe('autoSendPdfWarning', () => {
	it('gives the warning key for a template with auto-send on and the PDF off, and never blocks', () => {
		expect(autoSendPdfWarning({ autoSend: true, attachPdf: false })).toBe('recurring.attach_pdf_warning');
		expect(es('recurring.attach_pdf_warning')).toContain('no enviará nada');
		expect(autoSendPdfWarning({ autoSend: true, attachPdf: true })).toBeNull();
		expect(autoSendPdfWarning({ autoSend: false, attachPdf: false })).toBeNull();
	});
});
