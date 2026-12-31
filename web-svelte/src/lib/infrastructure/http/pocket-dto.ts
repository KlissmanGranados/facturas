import type { Pocket, PocketAttachment, PocketDraft, PocketMovement, PocketMovementDraft, PocketMovementKind } from '#lib/domain';

export interface PocketDto {
	id: number;
	name: string;
	description?: string;
	currency_code: string;
	movement_count?: number;
	balance_cents: number;
	deposited_cents: number;
	withdrawn_cents: number;
	fees_cents: number;
	created_at?: string;
}

export interface PocketMovementDto {
	id: number;
	pocket_id: number;
	kind: PocketMovementKind;
	booked_on: string;
	description?: string;
	amount_cents: number;
	fee_cents: number;
	balance_change_cents: number;
	bank_movement?: {
		id: number;
		booked_on: string;
		reference?: string;
		description?: string;
		amount_cents: number;
		account_alias: string;
		currency_code: string;
	} | null;
	attachment_count?: number;
	created_at?: string;
}

export interface PocketAttachmentDto {
	id: number;
	movement_id: number;
	file_name: string;
	content_type?: string;
	size_bytes?: number;
	created_at?: string;
}

export const toPocket = (dto: PocketDto): Pocket => ({
	id: dto.id,
	name: dto.name,
	description: dto.description ?? '',
	currencyCode: dto.currency_code,
	movementCount: dto.movement_count ?? 0,
	balanceCents: dto.balance_cents,
	depositedCents: dto.deposited_cents,
	withdrawnCents: dto.withdrawn_cents,
	feesCents: dto.fees_cents,
	createdAt: dto.created_at ?? ''
});

export const fromPocketDraft = (draft: PocketDraft) => ({
	name: draft.name.trim(),
	description: draft.description.trim(),
	currency_code: draft.currencyCode.trim().toUpperCase()
});

export const toPocketMovement = (dto: PocketMovementDto): PocketMovement => ({
	id: dto.id,
	pocketId: dto.pocket_id,
	kind: dto.kind,
	bookedOn: dto.booked_on,
	description: dto.description ?? '',
	amountCents: dto.amount_cents,
	feeCents: dto.fee_cents,
	balanceChangeCents: dto.balance_change_cents,
	bankMovement: dto.bank_movement
		? {
				id: dto.bank_movement.id,
				bookedOn: dto.bank_movement.booked_on,
				reference: dto.bank_movement.reference ?? '',
				description: dto.bank_movement.description ?? '',
				amountCents: dto.bank_movement.amount_cents,
				accountAlias: dto.bank_movement.account_alias,
				currencyCode: dto.bank_movement.currency_code
			}
		: null,
	attachmentCount: dto.attachment_count ?? 0,
	createdAt: dto.created_at ?? ''
});

export const fromPocketMovementDraft = (draft: PocketMovementDraft, confirmMismatch: boolean) => ({
	kind: draft.kind,
	booked_on: draft.bookedOn,
	amount: draft.amount,
	fee: draft.fee,
	description: draft.description.trim(),
	bank_movement_id: draft.bankMovementId,
	confirm_amount_mismatch: confirmMismatch
});

export const toPocketAttachment = (dto: PocketAttachmentDto): PocketAttachment => ({
	id: dto.id,
	movementId: dto.movement_id,
	fileName: dto.file_name,
	contentType: dto.content_type ?? '',
	sizeBytes: dto.size_bytes ?? 0,
	createdAt: dto.created_at ?? ''
});
