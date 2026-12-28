import { describe, expect, it } from 'vitest';
import {
	bankErrorKey,
	activeMovementFilterCount,
	candidateFilter,
	emptyMovementFilter,
	maskedAccountNumber,
	canMarkPaid,
	knownBankName,
	currencyForBank,
	BINANCE_BANK_CODE,
	movementDirectionFor,
	parseMovementDirection,
	rankCandidates,
	type BankMovement
} from './bank';
import { CATALOGS } from '#lib/i18n/catalog';

const movement = (id: number, bookedOn: string, amountCents: number): BankMovement => ({
	id,
	bankAccountId: 1,
	importId: 1,
	bookedOn,
	reference: String(id),
	description: '',
	amount: amountCents / 100,
	amountCents,
	direction: amountCents < 0 ? 'debit' : 'credit',
	reconciliationStatus: 'UNMATCHED',
	linkedInvoiceId: null,
	linkedPocketId: null
});

describe('bank domain', () => {
	it('pairs credits with issued invoices and debits with received ones', () => {
		expect(movementDirectionFor('issued')).toBe('credit');
		expect(movementDirectionFor('received')).toBe('debit');
		expect(candidateFilter('received')).toMatchObject({ status: 'UNMATCHED', direction: 'debit' });
		expect(candidateFilter('issued')).toMatchObject({ status: 'UNMATCHED', direction: 'credit' });
	});

	it('ranks by closeness to the remaining amount, then newest date', () => {
		const list = [
			movement(1, '2026-11-01', 5000),
			movement(2, '2026-11-02', 10000),
			movement(3, '2026-11-09', 10000),
			movement(4, '2026-11-05', 9990)
		];
		expect(rankCandidates(list, 10000).map((m) => m.id)).toEqual([3, 2, 4, 1]);
		expect(list.map((m) => m.id)).toEqual([1, 2, 3, 4]);
	});

	it('compares debits by absolute amount and sorts by date when nothing is remaining', () => {
		const debits = [movement(1, '2026-11-01', -10000), movement(2, '2026-11-03', -2000)];
		expect(rankCandidates(debits, 9900).map((m) => m.id)).toEqual([1, 2]);
		expect(rankCandidates(debits, null).map((m) => m.id)).toEqual([2, 1]);
	});

	it('offers mark-as-paid only for pending invoices', () => {
		expect(canMarkPaid('PENDIENTE')).toBe(true);
		expect(canMarkPaid('PAGADA')).toBe(false);
		expect(canMarkPaid('ANULADA')).toBe(false);
	});

	it('names known banks and infers the direction from the sign', () => {
		expect(knownBankName('0134')).toBe('Banesco');
		expect(knownBankName('9999')).toBeNull();
		expect(parseMovementDirection('', -1)).toBe('debit');
		expect(parseMovementDirection('credit', -1)).toBe('credit');
	});

	it('translates every bank error code with keys both languages have', () => {
		const codes = [
			'statement.already_imported',
			'statement.unsupported_format',
			'statement.unreadable',
			'statement.parse_failed',
			'statement.validation_failed',
			'statement.totals_mismatch',
			'reconciliation.amount_mismatch',
			'reconciliation.movement_already_linked',
			'reconciliation.invoice_has_links',
			'reconciliation.invoice_annulled'
		];
		for (const code of codes) {
			const key = bankErrorKey(code);
			expect(key, code).not.toBeNull();
			expect(CATALOGS.es[key as string], code).toBeTruthy();
			expect(CATALOGS.en[key as string], code).toBeTruthy();
		}
		expect(bankErrorKey('nope')).toBeNull();
	});
});

describe('maskedAccountNumber', () => {
	it('keeps only the last four characters behind a bullet prefix', () => {
		expect(maskedAccountNumber('0195101951024508')).toBe('•••• 4508');
		expect(maskedAccountNumber('0134****1234')).toBe('•••• 1234');
	});

	it('leaves short or empty values as they are', () => {
		expect(maskedAccountNumber('4508')).toBe('4508');
		expect(maskedAccountNumber('123')).toBe('123');
		expect(maskedAccountNumber('')).toBe('');
		expect(maskedAccountNumber('  ')).toBe('');
	});
});

describe('activeMovementFilterCount', () => {
	it('counts only the filter fields that hold a value', () => {
		expect(activeMovementFilterCount(emptyMovementFilter())).toBe(0);
		expect(activeMovementFilterCount({ ...emptyMovementFilter(), status: 'MATCHED', q: ' ', bankAccountId: 2, dateFrom: '2026-03-01' })).toBe(3);
	});
});

describe('Binance pseudo bank', () => {
	it('is a known bank and defaults the account currency to USDT', () => {
		expect(BINANCE_BANK_CODE).toBe('9901');
		expect(knownBankName('9901')).toBe('Binance');
		expect(currencyForBank('9901', 'VES')).toBe('USDT');
		expect(currencyForBank('9901', 'USD')).toBe('USD');
		expect(currencyForBank('0134', 'USDT')).toBe('VES');
		expect(currencyForBank('0134', 'USD')).toBe('USD');
		expect(currencyForBank('0134', 'VES')).toBe('VES');
	});
});
