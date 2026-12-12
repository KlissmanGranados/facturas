import { describe, expect, it } from 'vitest';
import { amountDue, CURRENT_AMOUNTS_VERSION, displayTotals, newInvoice, parseAmountsVersion, previewConvertedTotal, subtotal, taxAmount, taxesTotal, total, totalIn, type Invoice } from '#lib/domain';
import { fromInvoice, toInvoice, type InvoiceDto } from '#lib/infrastructure/http/dto';
import { toRecurring, type RecurringDto } from '#lib/infrastructure/http/recurring-dto';
import { invoicesCsv } from '#lib/infrastructure/browser/csv';
import { EditorState } from './editor.svelte';
import { editorDocument } from './views/invoice/rules';

/** A note with one line of 2.90 and a 5 % tax: 2.90 x 5 / 100 is an exact half cent (0.145) that version 1 rounds down. */
const dto = (extra: Partial<InvoiceDto> = {}): InvoiceDto => ({
	id: 11,
	invoice_number: '0011',
	date: '2026-01-05',
	client_id: 1,
	currency_code: 'USD',
	currency_symbol: '$',
	exchange_rate: 1,
	rate_currency_code: 'USD',
	rate_currency_symbol: '$',
	items: [{ id: 1, description: 'x', quantity: 1, unit_price: 2.9 }],
	taxes: [{ id: 1, key: 't1', name: 'IVA', rate: 5 }],
	...extra
});

const taxLine = (invoice: Invoice) => taxAmount(invoice.taxes[0], subtotal(invoice), invoice.amountsVersion);

describe('amounts_version in the invoice answer', () => {
	it('reads a missing field as version 1 (an older server) and 1 and 2 as they are', () => {
		expect(toInvoice(dto()).amountsVersion).toBe(1);
		expect(toInvoice(dto({ amounts_version: 1 })).amountsVersion).toBe(1);
		expect(toInvoice(dto({ amounts_version: 2 })).amountsVersion).toBe(2);
	});

	it('reads a version this client does not know as the newest it knows (an assumption: no such value exists today)', () => {
		expect(parseAmountsVersion(3)).toBe(CURRENT_AMOUNTS_VERSION);
		expect(parseAmountsVersion(0)).toBe(CURRENT_AMOUNTS_VERSION);
		expect(toInvoice(dto({ amounts_version: 99 })).amountsVersion).toBe(2);
	});
});

describe('every read computation uses the invoice version', () => {
	const v1 = toInvoice(dto({ amounts_version: 1 }));
	const v2 = toInvoice(dto({ amounts_version: 2 }));

	it('shows a tax of 0.14 at version 1 and 0.15 at version 2, in the line, the totals and the amount due', () => {
		expect([taxLine(v1), taxesTotal(v1), total(v1), amountDue(v1)]).toEqual([0.14, 0.14, 3.04, 3.04]);
		expect([taxLine(v2), taxesTotal(v2), total(v2), amountDue(v2)]).toEqual([0.15, 0.15, 3.05, 3.05]);
	});

	it('uses it in the conversions and the display totals', () => {
		expect(totalIn(v1, 'USD')).toBe(3.04);
		expect(totalIn(v2, 'USD')).toBe(3.05);
		expect(displayTotals([v1], 'USD').converted).toBe(3.04);
		expect(displayTotals([v2], 'USD').converted).toBe(3.05);
	});

	it('uses it in the CSV export, line by line', () => {
		const csv = (invoice: Invoice) => invoicesCsv([invoice], [], 'USD', (key) => key);
		expect(csv(v1)).toContain('IVA 5%: 0.14');
		expect(csv(v2)).toContain('IVA 5%: 0.15');
	});
});

describe('the editor previews with the current version', () => {
	const v1 = toInvoice(dto({ amounts_version: 1 }));

	it('previews a new note at version 2: a tax of 0.15', () => {
		const editor = new EditorState({ ...newInvoice('issued'), taxes: v1.taxes });
		editor.items = structuredClone(v1.items);
		const draft = editorDocument(editor.invoice, editor.items);
		expect(draft.amountsVersion).toBe(2);
		expect(taxesTotal(draft)).toBe(0.15);
	});

	it('previews a version 1 note being edited at version 2 (0.15) while its read-only view still shows 0.14', () => {
		const editor = new EditorState(v1);
		const draft = editorDocument(editor.invoice, editor.items);
		expect(editor.invoice.amountsVersion).toBe(2);
		expect(taxesTotal(draft)).toBe(0.15);
		expect(total(draft)).toBe(3.05);
		expect(taxesTotal(v1)).toBe(0.14);
		expect(total(v1)).toBe(3.04);
	});

	it('does not count the version change as an edit', () => {
		expect(new EditorState(v1).isDirty).toBe(false);
	});

	it('previews a recurring template at the current version', () => {
		const recurring: RecurringDto = {
			id: 1,
			client_id: 1,
			name: 'r',
			currency_code: 'USD',
			rate_currency_code: 'USD',
			items: [{ description: 'x', quantity: 1, unit_price: 2.9 }],
			taxes: [{ key: 't1', name: 'IVA', rate: 5 }],
			frequency: 'monthly',
			time: '09:00',
			timezone: 'UTC',
			start_date: '2026-01-01'
		};
		const template = toRecurring(recurring).template;
		expect(template.amountsVersion).toBe(2);
		expect(taxesTotal(template)).toBe(0.15);
		expect(previewConvertedTotal(template, 1)).toBe(3.05);
	});
});

describe('what is sent', () => {
	it('never carries amounts_version, for a create or an update, whatever version the invoice has', () => {
		for (const version of [1, 2] as const) {
			const payload = fromInvoice({ ...toInvoice(dto({ amounts_version: version })), id: null });
			expect(Object.keys(payload)).not.toContain('amounts_version');
			expect(JSON.stringify(payload).includes('amounts_version')).toBe(false);
		}
		expect(Object.keys(fromInvoice(toInvoice(dto({ amounts_version: 1 }))))).not.toContain('amounts_version');
	});
});
