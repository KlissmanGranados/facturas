import type { BankAccount, BankMovement, MovementStatus } from '#lib/domain';
import { LINE_BREAK, UTF8_BOM, field, type Translate } from './csv';

const HEADER_KEYS = [
	'csv.account',
	'csv.date',
	'csv.description',
	'csv.reference',
	'csv.amount',
	'csv.currency',
	'csv.direction',
	'csv.reconciliation',
	'csv.linked_invoice'
];

const STATUS_KEYS: Record<MovementStatus, string> = {
	UNMATCHED: 'banks.movement_unmatched',
	MATCHED: 'banks.movement_matched'
};

const spreadsheetText = (value: string) => (/^\d+$/.test(value) ? `="${value}"` : value);

/**
 * One row per bank movement with translated headers, direction and status, and
 * a UTF-8 BOM. The movement only carries the id of its linked invoice, so that
 * id is exported (empty when it is not linked).
 */
export function movementsCsv(movements: BankMovement[], accounts: BankAccount[], t: Translate): string {
	const byId = new Map(accounts.filter((a) => a.id !== null).map((a) => [a.id as number, a]));
	const rows: string[][] = [HEADER_KEYS.map((key) => t(key))];
	for (const movement of movements) {
		const account = byId.get(movement.bankAccountId);
		rows.push([
			account ? `${account.alias} (${account.bankName ?? account.bankCode})` : '',
			movement.bookedOn,
			movement.description,
			spreadsheetText(movement.reference),
			movement.amount.toFixed(2),
			account?.currencyCode ?? '',
			t(movement.direction === 'debit' ? 'banks.debit' : 'banks.credit'),
			t(STATUS_KEYS[movement.reconciliationStatus]),
			movement.linkedInvoiceId === null ? '' : String(movement.linkedInvoiceId)
		]);
	}
	return UTF8_BOM + rows.map((row) => row.map(field).join(',')).join(LINE_BREAK) + LINE_BREAK;
}
