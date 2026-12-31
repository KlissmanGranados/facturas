import {
	accountId,
	CONFIRMABLE_POCKET_CODES,
	isWritable,
	POCKET_PAGE_SIZE,
	rankPocketCandidates,
	type AccountAccess,
	type BankMovement,
	type MovementFilter,
	type Pocket,
	type PocketAmounts,
	type PocketAttachment,
	type PocketDraft,
	type PocketMovement,
	type PocketMovementDraft
} from '#lib/domain';
import { AppError, toAppError } from './errors';
import type { BankPort, DocumentPort, PocketPort } from './ports';

function ensureWritable(account: AccountAccess): void {
	if (!isWritable(account)) throw new AppError({ kind: 'read_only' });
}

/** Files to add to and remove from a movement when it is saved. */
export interface PocketFileChanges {
	added: File[];
	removed: PocketAttachment[];
}

export interface SavedPocketMovement {
	movement: PocketMovement;
	/** What stopped the files; the movement itself is stored. */
	filesError: unknown;
}

/** Savings pockets, their movements and receipts; writes need write access. */
export class PocketService {
	constructor(
		private readonly port: PocketPort & Pick<BankPort, 'listBankMovements'>,
		private readonly documents: Pick<DocumentPort, 'openFile'>
	) {}

	list(account: AccountAccess): Promise<Pocket[]> {
		return this.port.listPockets(accountId(account));
	}

	get(account: AccountAccess, pocketId: number): Promise<Pocket> {
		return this.port.getPocket(accountId(account), pocketId);
	}

	save(account: AccountAccess, draft: PocketDraft): Promise<Pocket> {
		ensureWritable(account);
		return draft.id === null ? this.port.createPocket(accountId(account), draft) : this.port.updatePocket(accountId(account), draft.id, draft);
	}

	async delete(account: AccountAccess, pocketId: number): Promise<void> {
		ensureWritable(account);
		await this.port.deletePocket(accountId(account), pocketId);
	}

	/** One page of the history, newest first. */
	movements(account: AccountAccess, pocketId: number, offset = 0): Promise<PocketMovement[]> {
		return this.port.listPocketMovements(accountId(account), pocketId, POCKET_PAGE_SIZE, offset);
	}

	/**
	 * Stores the movement first and then its files, so a file that fails never loses the movement: the failure comes
	 * back in `filesError`.
	 */
	async saveMovement(
		account: AccountAccess,
		pocketId: number,
		draft: PocketMovementDraft,
		files: PocketFileChanges,
		confirmMismatch = false
	): Promise<SavedPocketMovement> {
		ensureWritable(account);
		const owner = accountId(account);
		const movement =
			draft.id === null
				? await this.port.createPocketMovement(owner, pocketId, draft, confirmMismatch)
				: await this.port.updatePocketMovement(owner, pocketId, draft.id, draft, confirmMismatch);
		try {
			for (const attachment of files.removed) await this.port.deletePocketAttachment(owner, pocketId, movement.id, attachment.id);
			if (files.added.length > 0) await this.port.uploadPocketAttachments(owner, pocketId, movement.id, files.added);
			return { movement, filesError: null };
		} catch (error) {
			return { movement, filesError: error };
		}
	}

	async deleteMovement(account: AccountAccess, pocketId: number, movementId: number): Promise<void> {
		ensureWritable(account);
		await this.port.deletePocketMovement(accountId(account), pocketId, movementId);
	}

	attachments(account: AccountAccess, pocketId: number, movementId: number): Promise<PocketAttachment[]> {
		return this.port.listPocketAttachments(accountId(account), pocketId, movementId);
	}

	async openAttachment(account: AccountAccess, pocketId: number, attachment: PocketAttachment): Promise<void> {
		const data = await this.port.downloadPocketAttachment(accountId(account), pocketId, attachment.movementId, attachment.id);
		this.documents.openFile(attachment.fileName, data);
	}

	/** Free bank movements that can back a pocket movement of `amounts`, the closest first. The status is always forced. */
	async candidates(account: AccountAccess, amounts: PocketAmounts, filter: MovementFilter, signal?: AbortSignal): Promise<BankMovement[]> {
		const found = await this.port.listBankMovements(accountId(account), { ...filter, status: 'UNMATCHED', direction: '' }, signal);
		return rankPocketCandidates(found, amounts);
	}
}

/** True when repeating the save with `confirm_amount_mismatch` can succeed. */
export function isConfirmablePocketError(error: unknown): boolean {
	const appError = toAppError(error);
	return CONFIRMABLE_POCKET_CODES.some((code) => appError.hasCode(code));
}
