import { describe, expect, it, vi } from 'vitest';
import { newPocketDraft, newPocketMovementDraft, pocketCandidateFilter, type AccountAccess, type PocketAttachment } from '#lib/domain';
import { AppError } from './errors';
import { isConfirmablePocketError, PocketService } from './pockets';
import type { BankPort, PocketPort } from './ports';

type Port = PocketPort & Pick<BankPort, 'listBankMovements'>;

const owner: AccountAccess = { owner: { id: 1, username: 'ana', displayName: 'Ana' }, permission: 'owner' };
const reader: AccountAccess = { owner: { id: 2, username: 'beto', displayName: 'Beto' }, permission: 'read' };
const NO_FILES = { added: [], removed: [] };
const receipt: PocketAttachment = { id: 4, movementId: 9, fileName: 'a.pdf', contentType: 'application/pdf', sizeBytes: 1, createdAt: '' };

function service(port: Partial<Record<keyof Port, unknown>>, openFile = vi.fn()) {
	return new PocketService(port as unknown as Port, { openFile });
}

describe('PocketService', () => {
	it('rejects every write on read-only accounts without calling the server', async () => {
		const pockets = service({});
		expect(() => pockets.save(reader, newPocketDraft('USD'))).toThrow(AppError);
		await expect(pockets.delete(reader, 1)).rejects.toBeInstanceOf(AppError);
		await expect(pockets.saveMovement(reader, 1, newPocketMovementDraft('deposit', '2026-11-01'), NO_FILES)).rejects.toBeInstanceOf(AppError);
		await expect(pockets.deleteMovement(reader, 1, 2)).rejects.toBeInstanceOf(AppError);
	});

	it('lets readers list pockets and open receipts', async () => {
		const openFile = vi.fn();
		const data = new Blob(['x']);
		const port = { listPockets: vi.fn().mockResolvedValue([]), downloadPocketAttachment: vi.fn().mockResolvedValue(data) };
		const pockets = service(port, openFile);
		await pockets.list(reader);
		await pockets.openAttachment(reader, 3, receipt);
		expect(port.listPockets).toHaveBeenCalledWith(2);
		expect(port.downloadPocketAttachment).toHaveBeenCalledWith(2, 3, 9, 4);
		expect(openFile).toHaveBeenCalledWith('a.pdf', data);
	});

	it('creates and updates pockets', async () => {
		const port = { createPocket: vi.fn(), updatePocket: vi.fn() };
		const draft = newPocketDraft('USD');
		await service(port).save(owner, draft);
		await service(port).save(owner, { ...draft, id: 3 });
		expect(port.createPocket).toHaveBeenCalledWith(1, draft);
		expect(port.updatePocket).toHaveBeenCalledWith(1, 3, { ...draft, id: 3 });
	});

	it('stores the movement before touching its files', async () => {
		const calls: string[] = [];
		const step = (name: string, value?: unknown) => vi.fn(async () => (calls.push(name), value));
		const port = { updatePocketMovement: step('update', { id: 9 }), deletePocketAttachment: step('remove'), uploadPocketAttachments: step('upload', []) };
		const draft = { ...newPocketMovementDraft('deposit', '2026-11-01'), id: 9 };
		const file = new File(['x'], 'b.pdf');
		const saved = await service(port).saveMovement(owner, 3, draft, { added: [file], removed: [receipt] }, true);
		expect(calls).toEqual(['update', 'remove', 'upload']);
		expect(port.updatePocketMovement).toHaveBeenCalledWith(1, 3, 9, draft, true);
		expect(port.uploadPocketAttachments).toHaveBeenCalledWith(1, 3, 9, [file]);
		expect(saved.filesError).toBeNull();
	});

	it('reports a failed upload without losing the saved movement', async () => {
		const failure = new Error('too large');
		const port = { createPocketMovement: vi.fn().mockResolvedValue({ id: 9 }), uploadPocketAttachments: vi.fn().mockRejectedValue(failure) };
		const saved = await service(port).saveMovement(owner, 3, newPocketMovementDraft('deposit', '2026-11-01'), { added: [new File(['x'], 'b')], removed: [] });
		expect(saved).toEqual({ movement: { id: 9 }, filesError: failure });
	});

	it('does not send files when the movement is rejected', async () => {
		const rejected = new AppError({ kind: 'server', status: 422, code: 'pocket.insufficient_funds', message: 'x' });
		const port = { createPocketMovement: vi.fn().mockRejectedValue(rejected), uploadPocketAttachments: vi.fn() };
		const draft = newPocketMovementDraft('withdrawal', '2026-11-01');
		await expect(service(port).saveMovement(owner, 3, draft, { added: [new File(['x'], 'b')], removed: [] })).rejects.toBe(rejected);
		expect(port.uploadPocketAttachments).not.toHaveBeenCalled();
	});

	it('always asks for free bank movements of any direction', async () => {
		const listBankMovements = vi.fn().mockResolvedValue([]);
		await service({ listBankMovements }).candidates(owner, { amount: 10, fee: 0 }, { ...pocketCandidateFilter(), status: 'MATCHED', direction: 'credit', q: '12' });
		expect(listBankMovements).toHaveBeenCalledWith(1, expect.objectContaining({ status: 'UNMATCHED', direction: '', q: '12' }), undefined);
	});
});

describe('isConfirmablePocketError', () => {
	it('is true only for bank amount and currency mismatches', () => {
		const server = (code: string) => new AppError({ kind: 'server', status: 422, code, message: 'x' });
		expect(isConfirmablePocketError(server('pocket.bank_amount_mismatch'))).toBe(true);
		expect(isConfirmablePocketError(server('pocket.bank_currency_mismatch'))).toBe(true);
		expect(isConfirmablePocketError(server('pocket.insufficient_funds'))).toBe(false);
		expect(isConfirmablePocketError(new Error('x'))).toBe(false);
	});
});
