import { describe, expect, it, vi } from 'vitest';
import { newRecurring, type AccountAccess } from '#lib/domain';
import { AppError } from './errors';
import { RecurringService } from './recurring';
import type { RecurringPort } from './ports';

const owner: AccountAccess = { owner: { id: 3, username: 'ana', displayName: 'Ana' }, permission: 'owner' };
const reader: AccountAccess = { owner: { id: 3, username: 'ana', displayName: 'Ana' }, permission: 'read' };

const port = () =>
	({
		listRecurring: vi.fn().mockResolvedValue([]),
		createRecurring: vi.fn().mockResolvedValue({}),
		updateRecurring: vi.fn().mockResolvedValue({}),
		deleteRecurring: vi.fn().mockResolvedValue(undefined),
		setRecurringActive: vi.fn().mockResolvedValue({}),
		setRecurringAutoSend: vi.fn().mockResolvedValue({}),
		listRecurringRuns: vi.fn().mockResolvedValue([]),
		generateRecurring: vi.fn().mockResolvedValue({ run: {}, invoice: null })
	}) as unknown as RecurringPort & Record<string, ReturnType<typeof vi.fn>>;

describe('RecurringService', () => {
	it('lists for the client and routes save to create or update', async () => {
		const p = port();
		const service = new RecurringService(p);
		await service.forClient(owner, 7);
		expect(p.listRecurring).toHaveBeenCalledWith(3, 7);
		await service.save(owner, newRecurring(7));
		await service.save(owner, { ...newRecurring(7), id: 5 });
		expect(p.createRecurring).toHaveBeenCalledTimes(1);
		expect(p.updateRecurring).toHaveBeenCalledTimes(1);
	});

	it('calls the toggles, delete, runs and generate with the right ids', async () => {
		const p = port();
		const service = new RecurringService(p);
		await service.setActive(owner, 5, false);
		await service.setAutoSend(owner, 5, true);
		await service.delete(owner, 5);
		await service.runs(owner, 5);
		await service.generateNow(owner, 5);
		expect(p.setRecurringActive).toHaveBeenCalledWith(3, 5, false);
		expect(p.setRecurringAutoSend).toHaveBeenCalledWith(3, 5, true);
		expect(p.deleteRecurring).toHaveBeenCalledWith(3, 5);
		expect(p.listRecurringRuns).toHaveBeenCalledWith(3, 5);
		expect(p.generateRecurring).toHaveBeenCalledWith(3, 5);
	});

	it('rejects writes on read-only accounts without calling the server', () => {
		const p = port();
		const service = new RecurringService(p);
		expect(() => service.save(reader, newRecurring(7))).toThrow(AppError);
		expect(() => service.setActive(reader, 5, true)).toThrow(AppError);
		expect(() => service.generateNow(reader, 5)).toThrow(AppError);
		expect(p.createRecurring).not.toHaveBeenCalled();
	});
});

describe('amounts-in error codes', () => {
	it('map to the editor messages', async () => {
		const { AppError, AMOUNTS_IN_CODE_KEYS } = await import('./errors');
		const error = new AppError({ kind: 'server', status: 422, code: 'invoice.base_currency_same', message: 'x' });
		expect(error.messageKey()[0]).toBe('editor.err_base_same');
		expect(AMOUNTS_IN_CODE_KEYS['invoice.base_price_required']).toBe('editor.err_base_price');
	});
});

describe('nothing-to-send error code', () => {
	it('maps to its message', async () => {
		const { AppError } = await import('./errors');
		const error = new AppError({ kind: 'server', status: 422, code: 'invoice.email_nothing_to_send', message: 'x' });
		expect(error.messageKey()[0]).toBe('invoice_email.nothing_to_send');
	});
});
