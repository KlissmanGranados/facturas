import { describe, expect, it, vi } from 'vitest';
import { defaultBackupSettings, newClient, newInvoice, newInvoiceItem, newWithholding, type AccountAccess, type User } from '#lib/domain';
import { AppError } from './errors';
import type { AttachmentPort, BackupPort, DocumentPort, ExchangeRatePort, ExportPort, InvoicePort } from './ports';
import { BackupService, ClientService, ExchangeRateService, ExportService, InvoiceService, WithholdingService } from './services';
import { Session } from './session';

const owner: AccountAccess = { owner: { id: 1, username: 'ana', displayName: 'Ana' }, permission: 'owner' };
const reader: AccountAccess = { owner: { id: 2, username: 'beto', displayName: 'Beto' }, permission: 'read' };
const documents: DocumentPort = { saveFile: vi.fn(), openFile: vi.fn() };

describe('application services', () => {
	it('rejects writes on read-only accounts without calling the server', async () => {
		const port = { createClient: vi.fn(), updateClient: vi.fn(), deleteClient: vi.fn(), listClients: vi.fn() };
		const service = new ClientService(port);
		expect(() => service.save(reader, newClient())).toThrow(AppError);
		await expect(service.delete(reader, 3)).rejects.toSatisfy((e: AppError) => e.detail.kind === 'read_only');
		expect(port.createClient).not.toHaveBeenCalled();
		expect(port.deleteClient).not.toHaveBeenCalled();
	});

	it('does not call the server when exporting with nothing selected', async () => {
		const port = { requestExport: vi.fn() } as unknown as ExportPort;
		const service = new ExportService(port, documents);
		await expect(service.request(reader, [], new Date())).rejects.toSatisfy(
			(e: AppError) => e.messageKey()[0] === 'invoices.export_none_selected'
		);
		expect(port.requestExport).not.toHaveBeenCalled();
	});

	it('passes the suggestion through and turns a throwing port into unavailable', async () => {
		const quote = { available: true as const, rate: 36.5, source: 'BCV', sourceUrl: 'u', fetchedAt: '2026-11-25T14:00:00Z' };
		const suggestExchangeRate = vi.fn().mockResolvedValueOnce(quote).mockRejectedValueOnce(new Error('down'));
		const service = new ExchangeRateService({ suggestExchangeRate } as unknown as ExchangeRatePort);
		expect(await service.suggest('USD', 'VES')).toEqual(quote);
		expect(suggestExchangeRate).toHaveBeenCalledWith('USD', 'VES');
		expect((await service.suggest('USD', 'VES')).available).toBe(false);
	});

	it('requests exports with the local wall clock, readers included', async () => {
		const requestExport = vi.fn().mockResolvedValue({ id: 1 });
		const service = new ExportService({ requestExport } as unknown as ExportPort, documents);
		await service.request(reader, [4, 2], new Date(2026, 10, 21, 15, 30, 0));
		expect(requestExport).toHaveBeenCalledWith(2, [4, 2], '2026-11-21T15:30:00', 'issued');
		await service.request(reader, [4], new Date(2026, 10, 21, 15, 30, 0), 'received');
		expect(requestExport).toHaveBeenLastCalledWith(2, [4], '2026-11-21T15:30:00', 'received');
	});

	it('saves billable lines, resets the rate in one currency and reports attachment problems', async () => {
		const createInvoice = vi.fn(async (_id: number, invoice) => ({ ...invoice, id: 10 }));
		const invoices = { createInvoice } as unknown as InvoicePort;
		const attachments = {
			uploadAttachments: vi.fn().mockRejectedValue(new AppError({ kind: 'transport', detail: 'down' })),
			deleteAttachment: vi.fn().mockResolvedValue(undefined)
		} as unknown as AttachmentPort;
		const service = new InvoiceService(invoices, attachments, documents);
		const items = [
			{ ...newInvoiceItem(), description: ' x ' },
			{ ...newInvoiceItem(), description: '' }
		];
		const removed = [{ id: 5, invoiceId: 10, fileName: 'a', contentType: '', sizeBytes: 0, createdAt: '', sendByEmail: false }];
		const file = new File(['1'], 'a.txt');
		const outcome = await service.save(owner, { ...newInvoice(), exchangeRate: 7 }, items, [file], removed);
		const sent = createInvoice.mock.calls[0][1];
		expect(sent.items.map((i: { description: string }) => i.description)).toEqual(['x']);
		expect(sent.exchangeRate).toBe(1);
		expect(outcome.invoice.id).toBe(10);
		expect(outcome.problems).toHaveLength(1);
		expect(attachments.deleteAttachment).toHaveBeenCalledWith(1, 10, 5);
	});
});

describe('session', () => {
	const me: User = { id: 1, username: 'ana', displayName: 'Ana', role: 'user', adminGranted: false, canAdmin: false, disabled: false, mustChangePassword: false, createdAt: '', email: null, emailVerified: false, mfaEnabled: false, hasPasskeys: false };

	it('always lists the own account first and keeps the active one on refresh', () => {
		const session = new Session(me, '', [reader]);
		expect(session.accounts.map((a) => a.owner.id)).toEqual([1, 2]);
		expect(session.isOwnActive).toBe(true);
		expect(session.select(2)).toBe(true);
		expect(session.canWrite).toBe(false);
		session.setAccounts([owner, reader]);
		expect(session.active.owner.id).toBe(2);
		session.setAccounts([owner]);
		expect(session.active.owner.id).toBe(1);
		expect(session.select(99)).toBe(false);
		expect(session.sharedWithMe()).toEqual([]);
	});
});

describe('withholding service', () => {
	it('rejects writes on read-only accounts and routes create or update by id', async () => {
		const port = {
			listWithholdings: vi.fn(),
			createWithholding: vi.fn().mockResolvedValue({}),
			updateWithholding: vi.fn().mockResolvedValue({}),
			deleteWithholding: vi.fn()
		};
		const service = new WithholdingService(port);
		const item = { ...newWithholding(), name: 'ISLR' };
		expect(() => service.save(reader, item)).toThrow(AppError);
		await expect(service.delete(reader, 3)).rejects.toSatisfy((e: AppError) => e.detail.kind === 'read_only');
		await service.save(owner, item);
		await service.save(owner, { ...item, id: 4 });
		expect(port.createWithholding).toHaveBeenCalledWith(1, item);
		expect(port.updateWithholding).toHaveBeenCalledTimes(1);
		expect(port.deleteWithholding).not.toHaveBeenCalled();
	});
});

describe('backup service', () => {
	const backup = { id: 7, fileName: 'facturas-7.tar.gz' } as never;

	it('forwards settings and backup calls to the port', async () => {
		const port = {
			getBackupSettings: vi.fn().mockResolvedValue({}),
			putBackupSettings: vi.fn().mockResolvedValue({}),
			listBackups: vi.fn().mockResolvedValue([]),
			requestBackup: vi.fn().mockResolvedValue({}),
			deleteBackup: vi.fn().mockResolvedValue(undefined)
		} as unknown as BackupPort;
		const service = new BackupService(port, documents);
		const settings = defaultBackupSettings();
		await service.settings();
		await service.saveSettings(settings);
		await service.all();
		await service.request();
		await service.delete(7);
		expect(port.getBackupSettings).toHaveBeenCalledOnce();
		expect(port.putBackupSettings).toHaveBeenCalledWith(settings);
		expect(port.listBackups).toHaveBeenCalledOnce();
		expect(port.requestBackup).toHaveBeenCalledOnce();
		expect(port.deleteBackup).toHaveBeenCalledWith(7);
	});

	it('saves the downloaded file under its name, and saves nothing when it fails', async () => {
		const saveFile = vi.fn();
		const blob = new Blob(['x']);
		const ok = new BackupService({ downloadBackup: vi.fn().mockResolvedValue(blob) } as unknown as BackupPort, {
			saveFile,
			openFile: vi.fn()
		});
		await ok.save(backup);
		expect(saveFile).toHaveBeenCalledWith('facturas-7.tar.gz', blob);

		saveFile.mockClear();
		const error = new AppError({ kind: 'server', status: 404, code: 'backup.not_found', message: 'x' });
		const failing = new BackupService({ downloadBackup: vi.fn().mockRejectedValue(error) } as unknown as BackupPort, {
			saveFile,
			openFile: vi.fn()
		});
		await expect(failing.save(backup)).rejects.toBe(error);
		expect(saveFile).not.toHaveBeenCalled();
	});

	it('names the file after the id when the server gave none', async () => {
		const saveFile = vi.fn();
		const service = new BackupService({ downloadBackup: vi.fn().mockResolvedValue(new Blob()) } as unknown as BackupPort, {
			saveFile,
			openFile: vi.fn()
		});
		await service.save({ id: 9, fileName: null } as never);
		expect(saveFile.mock.calls[0][0]).toBe('backup-9.tar.gz');
	});

	it('propagates server errors', async () => {
		const error = new AppError({ kind: 'server', status: 409, code: 'backup.already_running', message: 'busy' });
		const service = new BackupService({ requestBackup: vi.fn().mockRejectedValue(error) } as unknown as BackupPort, documents);
		await expect(service.request()).rejects.toBe(error);
	});
});
