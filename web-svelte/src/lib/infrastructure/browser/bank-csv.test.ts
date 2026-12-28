import { describe, expect, it } from 'vitest';
import { newBankAccount, type BankMovement } from '#lib/domain';
import { text } from '#lib/i18n/catalog';
import { movementsCsv } from './bank-csv';

const account = { ...newBankAccount(), id: 1, alias: 'Main, VES', bankName: 'Banesco' };
const movement: BankMovement = {
	id: 10,
	bankAccountId: 1,
	importId: 1,
	bookedOn: '2026-11-21',
	reference: 'R1',
	description: 'Pago "uno"\nlinea',
	amount: -12.5,
	amountCents: -1250,
	direction: 'debit',
	reconciliationStatus: 'MATCHED',
	linkedInvoiceId: 7,
	linkedPocketId: null
};
const translate = (key: string, params?: Record<string, string>) => text('es', key, params);

describe('movementsCsv', () => {
	it('starts with a BOM and the translated header', () => {
		const csv = movementsCsv([], [account], translate);
		expect(csv.startsWith('\u{feff}')).toBe(true);
		expect(csv.slice(1)).toBe(
			`${['csv.account', 'csv.date', 'csv.description', 'csv.reference', 'csv.amount', 'csv.currency', 'csv.direction', 'csv.reconciliation', 'csv.linked_invoice'].map((k) => translate(k)).join(',')}\r\n`
		);
	});

	it('escapes commas, quotes and line breaks and labels direction and status', () => {
		const csv = movementsCsv([movement], [account], translate);
		const body = csv.split('\r\n').slice(1).join('\r\n');
		expect(body).toBe(
			`"Main, VES (Banesco)",2026-11-21,"Pago ""uno""\nlinea",R1,-12.50,VES,${translate('banks.debit')},${translate('banks.movement_matched')},7\r\n`
		);
	});

	it('keeps long numeric references and leading zeroes as spreadsheet text', () => {
		const reference = '00123456789012345678';
		const csv = movementsCsv([{ ...movement, reference }], [account], translate);
		expect(csv).toContain(`,"=""${reference}""",`);
	});

	it('leaves account and invoice empty when unknown or unlinked', () => {
		const csv = movementsCsv([{ ...movement, bankAccountId: 99, linkedInvoiceId: null, direction: 'credit', reconciliationStatus: 'UNMATCHED' }], [account], translate);
		expect(csv).toContain(`,,2026-11-21,`.slice(1));
		expect(csv.trimEnd().endsWith(`${translate('banks.credit')},${translate('banks.movement_unmatched')},`)).toBe(true);
	});
});
