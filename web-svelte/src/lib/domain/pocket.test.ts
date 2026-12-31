import { describe, expect, it } from 'vitest';
import type { BankMovement } from './bank';
import {
	availableCents,
	feeForReceived,
	feeTooLarge,
	newPocketMovementDraft,
	overdraws,
	pocketCandidateFilter,
	pocketMovementDraft,
	rankPocketCandidates,
	receivedCents,
	type Pocket,
	type PocketMovement
} from './pocket';

const pocket: Pocket = {
	id: 1,
	name: 'Vacaciones',
	description: '',
	currencyCode: 'USD',
	movementCount: 2,
	balanceCents: 10_000,
	depositedCents: 15_000,
	withdrawnCents: 5_000,
	feesCents: 0,
	createdAt: ''
};

const stored = (amountCents: number, feeCents = 0): PocketMovement => ({
	id: 7,
	pocketId: 1,
	kind: amountCents > 0 ? 'deposit' : 'withdrawal',
	bookedOn: '2026-11-02',
	description: 'x',
	amountCents,
	feeCents,
	balanceChangeCents: amountCents > 0 ? amountCents - feeCents : amountCents,
	bankMovement: null,
	attachmentCount: 0,
	createdAt: ''
});

describe('pocket balance rules', () => {
	it('lets a withdrawal empty the pocket but not go one cent further', () => {
		expect(overdraws(pocket, null, { kind: 'withdrawal', amount: 100, fee: 0 })).toBe(false);
		expect(overdraws(pocket, null, { kind: 'withdrawal', amount: 100.01, fee: 0 })).toBe(true);
		expect(overdraws(pocket, null, { kind: 'deposit', amount: 5, fee: 0 })).toBe(false);
	});

	it('gives the edited withdrawal its own amount back', () => {
		expect(availableCents(pocket, stored(-5_000))).toBe(15_000);
		expect(overdraws(pocket, stored(-5_000), { kind: 'withdrawal', amount: 150, fee: 0 })).toBe(false);
		expect(overdraws(pocket, stored(-5_000), { kind: 'withdrawal', amount: 150.01, fee: 0 })).toBe(true);
	});

	it('refuses to shrink a deposit that was already withdrawn', () => {
		expect(overdraws(pocket, stored(15_000), { kind: 'deposit', amount: 50, fee: 0 })).toBe(false);
		expect(overdraws(pocket, stored(15_000), { kind: 'deposit', amount: 49.99, fee: 0 })).toBe(true);
	});
});

describe('pocket fees', () => {
	it('adds only what arrives and withdraws the whole amount', () => {
		expect(receivedCents({ amount: 100, fee: 0.5 })).toBe(9_950);
		expect(availableCents(pocket, stored(10_000, 50))).toBe(50);
		// 50.00 is left without the deposit; raising its fee by one cent would overdraw.
		expect(overdraws({ ...pocket, balanceCents: 0 }, stored(10_000, 50), { kind: 'deposit', amount: 100, fee: 0.5 })).toBe(false);
		expect(overdraws({ ...pocket, balanceCents: 0 }, stored(10_000, 50), { kind: 'deposit', amount: 100, fee: 0.51 })).toBe(true);
		expect(overdraws(pocket, null, { kind: 'withdrawal', amount: 100, fee: 1 })).toBe(false);
	});

	it('works out the fee from what arrived, exact to the cent', () => {
		expect(feeForReceived(100, 99.71)).toBe(0.29);
		expect(feeForReceived(100, 100)).toBe(0);
		expect(feeForReceived(100, 120)).toBe(0);
	});

	it('refuses a fee that takes the whole amount', () => {
		expect(feeTooLarge({ amount: 10, fee: 9.99 })).toBe(false);
		expect(feeTooLarge({ amount: 10, fee: 10 })).toBe(true);
		expect(feeTooLarge({ amount: 0, fee: 0 })).toBe(false);
	});
});

describe('pocket drafts', () => {
	it('edits a withdrawal as a positive amount', () => {
		expect(pocketMovementDraft(stored(-1_234, 34))).toEqual({ id: 7, kind: 'withdrawal', bookedOn: '2026-11-02', amount: 12.34, fee: 0.34, description: 'x', bankMovementId: null });
		expect(newPocketMovementDraft('deposit', '2026-12-01')).toMatchObject({ id: null, kind: 'deposit', bookedOn: '2026-12-01' });
	});
});

describe('pocket bank candidates', () => {
	it('asks for free movements of both directions, closest amount first whatever its sign', () => {
		expect(pocketCandidateFilter()).toMatchObject({ status: 'UNMATCHED', direction: '' });
		const bank = (id: number, bookedOn: string, amountCents: number) => ({ id, bookedOn, amountCents }) as BankMovement;
		const list = [bank(1, '2026-11-01', 9_000), bank(2, '2026-11-02', -5_000), bank(3, '2026-11-03', 20_000)];
		expect(rankPocketCandidates(list, { amount: 50, fee: 0 }).map((m) => m.id)).toEqual([2, 1, 3]);
		expect(rankPocketCandidates(list, { amount: 0, fee: 0 }).map((m) => m.id)).toEqual([3, 2, 1]);
		// 100.00 sent, 90.00 arrived: the bank may show either.
		expect(rankPocketCandidates(list, { amount: 100, fee: 10 }).map((m) => m.id)).toEqual([1, 2, 3]);
	});
});
