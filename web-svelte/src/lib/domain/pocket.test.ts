import { describe, expect, it } from 'vitest';
import type { BankMovement } from './bank';
import {
	availableCents,
	newPocketMovementDraft,
	overdraws,
	pocketCandidateFilter,
	pocketMovementDraft,
	rankPocketCandidates,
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
	createdAt: ''
};

const stored = (amountCents: number): PocketMovement => ({
	id: 7,
	pocketId: 1,
	kind: amountCents > 0 ? 'deposit' : 'withdrawal',
	bookedOn: '2026-11-02',
	description: 'x',
	amountCents,
	bankMovement: null,
	attachmentCount: 0,
	createdAt: ''
});

describe('pocket balance rules', () => {
	it('lets a withdrawal empty the pocket but not go one cent further', () => {
		expect(overdraws(pocket, null, { kind: 'withdrawal', amount: 100 })).toBe(false);
		expect(overdraws(pocket, null, { kind: 'withdrawal', amount: 100.01 })).toBe(true);
		expect(overdraws(pocket, null, { kind: 'deposit', amount: 5 })).toBe(false);
	});

	it('gives the edited withdrawal its own amount back', () => {
		expect(availableCents(pocket, stored(-5_000))).toBe(15_000);
		expect(overdraws(pocket, stored(-5_000), { kind: 'withdrawal', amount: 150 })).toBe(false);
		expect(overdraws(pocket, stored(-5_000), { kind: 'withdrawal', amount: 150.01 })).toBe(true);
	});

	it('refuses to shrink a deposit that was already withdrawn', () => {
		expect(overdraws(pocket, stored(15_000), { kind: 'deposit', amount: 50 })).toBe(false);
		expect(overdraws(pocket, stored(15_000), { kind: 'deposit', amount: 49.99 })).toBe(true);
	});
});

describe('pocket drafts', () => {
	it('edits a withdrawal as a positive amount', () => {
		expect(pocketMovementDraft(stored(-1_234))).toEqual({ id: 7, kind: 'withdrawal', bookedOn: '2026-11-02', amount: 12.34, description: 'x', bankMovementId: null });
		expect(newPocketMovementDraft('deposit', '2026-12-01')).toMatchObject({ id: null, kind: 'deposit', bookedOn: '2026-12-01' });
	});
});

describe('pocket bank candidates', () => {
	it('asks for free movements of both directions, closest amount first whatever its sign', () => {
		expect(pocketCandidateFilter()).toMatchObject({ status: 'UNMATCHED', direction: '' });
		const bank = (id: number, bookedOn: string, amountCents: number) => ({ id, bookedOn, amountCents }) as BankMovement;
		const list = [bank(1, '2026-11-01', 9_000), bank(2, '2026-11-02', -5_000), bank(3, '2026-11-03', 20_000)];
		expect(rankPocketCandidates(list, 50).map((m) => m.id)).toEqual([2, 1, 3]);
		expect(rankPocketCandidates(list, 0).map((m) => m.id)).toEqual([3, 2, 1]);
	});
});
