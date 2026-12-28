import { describe, expect, it, vi } from 'vitest';
import { emptyMovementFilter, newBankAccount, type AccountAccess, type BankMovement } from '#lib/domain';
import { AppError } from './errors';
import { latestSearch } from './services-latest';
import { BankService, bankErrorMessage, isConfirmableLinkError } from './banks';
import type { BankPort } from './ports';

const owner: AccountAccess = { owner: { id: 1, username: 'ana', displayName: 'Ana' }, permission: 'owner' };
const reader: AccountAccess = { owner: { id: 2, username: 'beto', displayName: 'Beto' }, permission: 'read' };

const movement = (id: number, bookedOn: string, amountCents: number): BankMovement => ({
	id,
	bankAccountId: 1,
	importId: 1,
	bookedOn,
	reference: String(id),
	description: '',
	amount: amountCents / 100,
	amountCents,
	direction: 'credit',
	reconciliationStatus: 'UNMATCHED',
	linkedInvoiceId: null,
	linkedPocketId: null
});

const server = (code: string, message = 'server text') => new AppError({ kind: 'server', status: 422, code, message });

describe('BankService', () => {
	it('rejects writes on read-only accounts without calling the server', async () => {
		const port = {
			createBankAccount: vi.fn(),
			importStatement: vi.fn(),
			linkBankMovement: vi.fn(),
			unlinkBankMovement: vi.fn(),
			previewStatement: vi.fn()
		} as unknown as BankPort;
		const service = new BankService(port);
		const file = new File(['x'], 'a.txt');
		expect(() => service.saveAccount(reader, newBankAccount())).toThrow(AppError);
		expect(() => service.importStatement(reader, 1, file)).toThrow(AppError);
		expect(() => service.previewStatement(reader, 1, file)).toThrow(AppError);
		expect(() => service.link(reader, 5, { movementId: 1, confirmAmountMismatch: false, markPaid: false })).toThrow(AppError);
		await expect(service.unlink(reader, 5, 1)).rejects.toBeInstanceOf(AppError);
		expect(port.createBankAccount).not.toHaveBeenCalled();
		expect(port.linkBankMovement).not.toHaveBeenCalled();
	});

	it('lets readers read accounts, movements and links', async () => {
		const port = {
			listBankAccounts: vi.fn().mockResolvedValue([]),
			listBankMovements: vi.fn().mockResolvedValue([]),
			listBankLinks: vi.fn().mockResolvedValue({})
		} as unknown as BankPort;
		const service = new BankService(port);
		await service.accounts(reader);
		await service.movements(reader, emptyMovementFilter());
		await service.links(reader, 9);
		expect(port.listBankAccounts).toHaveBeenCalledWith(2);
		expect(port.listBankLinks).toHaveBeenCalledWith(2, 9);
	});

	it('creates new accounts and updates saved ones', async () => {
		const port = { createBankAccount: vi.fn().mockResolvedValue({}), updateBankAccount: vi.fn().mockResolvedValue({}) } as unknown as BankPort;
		const service = new BankService(port);
		await service.saveAccount(owner, newBankAccount());
		await service.saveAccount(owner, { ...newBankAccount(), id: 4 });
		expect(port.createBankAccount).toHaveBeenCalledTimes(1);
		expect(port.updateBankAccount).toHaveBeenCalledWith(1, expect.objectContaining({ id: 4 }));
	});

	it('asks for UNMATCHED movements of the invoice direction and ranks them', async () => {
		const listBankMovements = vi
			.fn()
			.mockResolvedValue([movement(1, '2026-11-01', 5000), movement(2, '2026-11-02', 10000)]);
		const service = new BankService({ listBankMovements } as unknown as BankPort);
		const ranked = await service.candidates(owner, 'received', 10000, { ...emptyMovementFilter(), status: 'MATCHED', direction: 'credit', q: '123' });
		expect(listBankMovements).toHaveBeenCalledWith(
			1,
			expect.objectContaining({ status: 'UNMATCHED', direction: 'debit', q: '123' })
		);
		expect(ranked.map((m) => m.id)).toEqual([2, 1]);
	});
});

describe('bank candidates cancellation', () => {
	it('hands the abort signal to the movements request, and only then', async () => {
		const listBankMovements = vi.fn().mockResolvedValue([]);
		const service = new BankService({ listBankMovements } as unknown as BankPort);
		const controller = new AbortController();
		await service.candidates(owner, 'received', null, emptyMovementFilter(), controller.signal);
		expect(listBankMovements).toHaveBeenLastCalledWith(1, expect.anything(), controller.signal);
		await service.candidates(owner, 'received', null, emptyMovementFilter());
		expect(listBankMovements).toHaveBeenLastCalledWith(1, expect.anything());
	});
});

describe('a superseded candidates search', () => {
	it('is aborted when the next one starts, the way the movement picker wires it', async () => {
		const signals: AbortSignal[] = [];
		const listBankMovements = vi.fn((_account: number, _filter: unknown, signal?: AbortSignal) => {
			signals.push(signal!);
			return new Promise<BankMovement[]>(() => {});
		});
		const service = new BankService({ listBankMovements } as unknown as BankPort);
		const search = latestSearch<BankMovement[]>({
			delay: 0,
			load: (signal) => service.candidates(owner, 'received', null, emptyMovementFilter(), signal),
			onStart: () => {},
			onResult: () => {},
			onError: () => {},
			onSettled: () => {}
		});
		search.now();
		search.now();
		expect(signals).toHaveLength(2);
		expect(signals[0].aborted).toBe(true);
		expect(signals[1].aborted).toBe(false);
		search.cancel();
		expect(signals[1].aborted).toBe(true);
	});
});

describe('bank errors', () => {
	it('asks for confirmation only on amount or currency mismatches', () => {
		expect(isConfirmableLinkError(server('reconciliation.amount_mismatch'))).toBe(true);
		expect(isConfirmableLinkError(server('reconciliation.currency_mismatch'))).toBe(true);
		expect(isConfirmableLinkError(server('reconciliation.movement_already_linked'))).toBe(false);
		expect(isConfirmableLinkError(new Error('x'))).toBe(false);
	});

	it('prefers the localized server text (it carries line and check) and falls back to the code', () => {
		const translate = (key: string) => `T:${key}`;
		expect(bankErrorMessage(server('statement.validation_failed', 'no cuadra en la línea 12'), translate)).toBe('no cuadra en la línea 12');
		expect(bankErrorMessage(server('statement.already_imported', ' '), translate)).toBe('T:bank_err.already_imported');
		expect(bankErrorMessage(new AppError({ kind: 'unexpected_response', status: 500 }), translate)).toBe('T:err.unexpected_response');
		expect(bankErrorMessage(server('x.unknown', ''), translate)).toBe('T:err.server');
	});
});
