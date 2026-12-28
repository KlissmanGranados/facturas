import type { BankMovement } from './bank';
import { emptyMovementFilter, rankCandidates, type MovementFilter } from './bank';

/** Movements the pocket history asks for at a time. */
export const POCKET_PAGE_SIZE = 50;
export const POCKET_NAME_MAX_LENGTH = 80;
/** Longest description of a pocket or a movement. */
export const POCKET_TEXT_MAX_LENGTH = 500;
/** Largest amount of one movement, as the server accepts it. */
export const MAX_POCKET_AMOUNT = 1_000_000_000_000;

/** A savings pocket. The balance is computed by the server from its movements. */
export interface Pocket {
	id: number;
	name: string;
	description: string;
	currencyCode: string;
	movementCount: number;
	balanceCents: number;
	depositedCents: number;
	withdrawnCents: number;
	createdAt: string;
}

/** What the pocket form edits; `id` is null for a new pocket. */
export interface PocketDraft {
	id: number | null;
	name: string;
	description: string;
	currencyCode: string;
}

export type PocketMovementKind = 'deposit' | 'withdrawal';

/** The bank movement that backs a pocket movement. */
export interface PocketBankMovement {
	id: number;
	bookedOn: string;
	reference: string;
	description: string;
	amountCents: number;
	accountAlias: string;
	currencyCode: string;
}

export interface PocketMovement {
	id: number;
	pocketId: number;
	kind: PocketMovementKind;
	bookedOn: string;
	description: string;
	/** Signed: deposits are positive, withdrawals negative. */
	amountCents: number;
	bankMovement: PocketBankMovement | null;
	attachmentCount: number;
	createdAt: string;
}

/** What the movement form edits; `amount` is always positive, the kind gives the sign. */
export interface PocketMovementDraft {
	id: number | null;
	kind: PocketMovementKind;
	bookedOn: string;
	amount: number;
	description: string;
	bankMovementId: number | null;
}

export interface PocketAttachment {
	id: number;
	movementId: number;
	fileName: string;
	contentType: string;
	sizeBytes: number;
	createdAt: string;
}

/** Codes whose save can be repeated with `confirm_amount_mismatch`. */
export const CONFIRMABLE_POCKET_CODES = ['pocket.bank_amount_mismatch', 'pocket.bank_currency_mismatch'] as const;

export function newPocketDraft(currencyCode: string): PocketDraft {
	return { id: null, name: '', description: '', currencyCode };
}

export function pocketDraft(pocket: Pocket): PocketDraft {
	return { id: pocket.id, name: pocket.name, description: pocket.description, currencyCode: pocket.currencyCode };
}

export function newPocketMovementDraft(kind: PocketMovementKind, bookedOn: string): PocketMovementDraft {
	return { id: null, kind, bookedOn, amount: 0, description: '', bankMovementId: null };
}

export function pocketMovementDraft(movement: PocketMovement): PocketMovementDraft {
	return {
		id: movement.id,
		kind: movement.kind,
		bookedOn: movement.bookedOn,
		amount: Math.abs(movement.amountCents) / 100,
		description: movement.description,
		bankMovementId: movement.bankMovement?.id ?? null
	};
}

export const toCents = (amount: number): number => Math.round(amount * 100);

/** Cents that can be withdrawn; editing a withdrawal gives its own amount back first. */
export function availableCents(pocket: Pocket, edited: PocketMovement | null): number {
	return pocket.balanceCents - (edited?.amountCents ?? 0);
}

/** True when saving the draft would leave the pocket below zero; the server applies the same rule. */
export function overdraws(pocket: Pocket, edited: PocketMovement | null, draft: Pick<PocketMovementDraft, 'kind' | 'amount'>): boolean {
	const signed = draft.kind === 'deposit' ? toCents(draft.amount) : -toCents(draft.amount);
	return availableCents(pocket, edited) + signed < 0;
}

/** Free bank movements of either direction: the savings may leave one loaded account or enter another. */
export function pocketCandidateFilter(): MovementFilter {
	return { ...emptyMovementFilter(), status: 'UNMATCHED' };
}

/** The candidates closest to the typed amount first; the most recent first while there is no amount. */
export function rankPocketCandidates(movements: BankMovement[], amount: number): BankMovement[] {
	return rankCandidates(movements, amount > 0 ? toCents(amount) : null);
}
