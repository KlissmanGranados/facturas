import { beforeEach, describe, expect, it, vi } from 'vitest';
import { goto } from '$app/navigation';
import { AppError } from '#lib/application/errors';
import type { AccountAccess, Attachment, Invoice, User } from '#lib/domain';
import { AppStore } from './app.svelte';
import { emptySummary, pageOf } from './invoice-page.support';
import { listPath, paths } from './paths';

vi.mock('$app/navigation', () => ({ goto: vi.fn(async () => {}) }));

const user: User = { id: 1, username: 'ana', displayName: 'Ana', role: 'user', adminGranted: false, canAdmin: false, disabled: false, mustChangePassword: false, createdAt: '', email: null, emailVerified: false, mfaEnabled: false, hasPasskeys: false };
const owner: AccountAccess = { owner: { id: 1, username: 'ana', displayName: 'Ana' }, permission: 'owner' };
const other: AccountAccess = { owner: { id: 2, username: 'luis', displayName: 'Luis' }, permission: 'full' };

function deferred<T = void>() {
	let resolve!: (value: T) => void;
	const promise = new Promise<T>((done) => (resolve = done));
	return { promise, resolve };
}

const flush = () => new Promise((done) => setTimeout(done, 0));
const file = (name: string) => new File(['x'], name, { type: 'application/pdf' });

function setup(filled = false) {
	const api = {
		setToken: vi.fn(),
		setLocale: vi.fn(),
		logout: vi.fn(async () => {}),
		createInvoice: vi.fn(async (_account: number, invoice: Invoice) => ({ ...invoice, id: 7, invoiceNumber: '0007' })),
		updateInvoice: vi.fn(async (_account: number, invoice: Invoice) => invoice),
		getInvoice: vi.fn(async (_account: number, id: number) => stored(id)),
		listAttachments: vi.fn(async (): Promise<Attachment[]> => []),
		uploadAttachments: vi.fn(async (): Promise<Attachment[]> => []),
		deleteAttachment: vi.fn(async (_account: number, _invoice: number, _id: number) => {}),
		listClients: vi.fn(async () => []),
		listInvoices: vi.fn(async () => []),
		getInvoiceSummary: vi.fn(async () => emptySummary()),
		listInvoicePage: vi.fn(async () => pageOf([])),
		listTaxes: vi.fn(async () => []),
		listWithholdings: vi.fn(async () => []),
		nextInvoiceNumber: vi.fn(async () => '0008')
	};
	const store = new AppStore(api as never);
	store.user = user;
	store.account = owner;
	let blank!: Invoice;
	const stored = (id: number): Invoice => ({ ...blank, id, invoiceNumber: `000${id}`, clientId: 3 });
	blank = store.blankInvoice();
	if (filled) {
		store.editor.invoice.clientId = 3;
		store.editor.items[0].description = 'Service';
		store.editor.items[0].quantity = 1;
		store.editor.items[0].unitPrice = 10;
	}
	return { store, api, stored };
}

beforeEach(() => vi.mocked(goto).mockClear());

describe('saving the editor', () => {
	it('creates one invoice however many saves are asked during the whole flow', async () => {
		const { store, api } = setup(true);
		const write = deferred();
		const refetch = deferred<never[]>();
		api.createInvoice.mockImplementation(async (_account, invoice) => {
			await write.promise;
			return { ...invoice, id: 7, invoiceNumber: '0007' };
		});
		api.listClients.mockImplementation(async () => refetch.promise);

		const first = store.saveEditor();
		expect(await store.saveEditor()).toBe('skipped');
		write.resolve();
		await flush();
		// The invoice is written and the lists are being fetched again: still the same save.
		expect(store.saving).toBe(true);
		expect(await store.saveEditor()).toBe('skipped');
		refetch.resolve([]);
		expect(await first).toBe('saved');

		expect(api.createInvoice).toHaveBeenCalledTimes(1);
		expect(api.updateInvoice).not.toHaveBeenCalled();
		expect(store.saving).toBe(false);
		expect(store.editor.isEditing).toBe(false);
		expect(vi.mocked(goto)).toHaveBeenCalledWith(listPath('issued'));
		expect(store.detail?.invoice.id).toBe(7);
	});

	it('knows the saved id as soon as the invoice is written, so a later save is an update', async () => {
		const { store, api } = setup(true);
		const refetch = deferred<never[]>();
		api.listClients.mockImplementation(async () => refetch.promise);

		const pending = store.saveEditor();
		await flush();
		expect(store.editor.invoice.id).toBe(7);
		expect(store.editor.invoice.invoiceNumber).toBe('0007');
		expect(store.editor.isEditing).toBe(true);
		refetch.resolve([]);
		await pending;
		expect(api.createInvoice).toHaveBeenCalledTimes(1);
	});

	it('keeps an attachment that failed to upload pending on the saved invoice, and a retry updates it', async () => {
		const { store, api } = setup(true);
		const report = file('report.pdf');
		store.editor.pendingFiles = [report];
		api.uploadAttachments.mockRejectedValueOnce(new AppError({ kind: 'unexpected_response', status: 500 }));

		expect(await store.saveEditor()).toBe('kept');
		expect(store.editor.invoice.id).toBe(7);
		expect(store.editor.pendingFiles).toEqual([report]);
		expect(store.editor.isDirty).toBe(true);
		expect(store.toasts.filter((toast) => toast.error)).toHaveLength(1);
		expect(vi.mocked(goto)).not.toHaveBeenCalledWith(listPath('issued'));

		expect(await store.saveEditor()).toBe('saved');
		expect(api.createInvoice).toHaveBeenCalledTimes(1);
		expect(api.updateInvoice).toHaveBeenCalledTimes(1);
		expect(api.updateInvoice.mock.calls[0][1].id).toBe(7);
		expect(api.uploadAttachments).toHaveBeenLastCalledWith(1, 7, [report]);
		expect(store.editor.pendingFiles).toEqual([]);
		expect(store.editor.isEditing).toBe(false);
	});

	it('when the session ends after the invoice was written, ends the flow without a second invoice or a reload', async () => {
		const { store, api } = setup(true);
		store.editor.pendingFiles = [file('report.pdf')];
		api.uploadAttachments.mockRejectedValueOnce(new AppError({ kind: 'unauthorized', message: '' }));

		expect(await store.saveEditor()).toBe('ended');

		// The invoice was written once; the expired session wipes the editor like any sign-out, so nothing can be saved again.
		expect(api.createInvoice).toHaveBeenCalledTimes(1);
		expect(store.user).toBeNull();
		expect(store.editor.isEditing).toBe(false);
		expect(store.editor.pendingFiles).toEqual([]);
		expect(store.saving).toBe(false);
		expect(api.getInvoiceSummary).not.toHaveBeenCalled();
		expect(api.listClients).not.toHaveBeenCalled();
		expect(vi.mocked(goto)).not.toHaveBeenCalledWith(listPath('issued'));
		expect(vi.mocked(goto)).toHaveBeenCalledWith(paths.login);
		expect(await store.saveEditor()).toBe('skipped');
	});

	it('a save that returns after an account switch leaves the other account\'s editor alone', async () => {
		const { store, api } = setup(true);
		const write = deferred();
		api.createInvoice.mockImplementation(async (_account, invoice) => {
			await write.promise;
			return { ...invoice, id: 7, invoiceNumber: '0007' };
		});
		const pending = store.saveEditor();
		store.account = other;
		store.resetEditor();
		const current = store.editor;
		write.resolve();
		expect(await pending).toBe('ended');
		expect(store.editor).toBe(current);
		expect(store.editor.invoice.id).toBeNull();
		expect(store.editor.isEditing).toBe(false);
		expect(api.updateInvoice).not.toHaveBeenCalled();
		expect(vi.mocked(goto)).not.toHaveBeenCalledWith(listPath('issued'));
		expect(store.toasts.filter((toast) => !toast.error)).toHaveLength(1);
	});

	it('a save that returns after a sign-out leaves the editor and navigation alone', async () => {
		const { store, api } = setup(true);
		const write = deferred();
		api.createInvoice.mockImplementation(async (_account, invoice) => {
			await write.promise;
			return { ...invoice, id: 7, invoiceNumber: '0007' };
		});
		const pending = store.saveEditor();
		store.account = null;
		store.user = null;
		store.resetEditor();
		write.resolve();
		expect(await pending).toBe('ended');
		expect(store.editor.invoice.id).toBeNull();
		expect(vi.mocked(goto)).not.toHaveBeenCalledWith(listPath('issued'));
	});

	it('a save that keeps failed attachments still refreshes the lists', async () => {
		const { store, api } = setup(true);
		const report = file('report.pdf');
		store.editor.pendingFiles = [report];
		api.uploadAttachments.mockRejectedValueOnce(new AppError({ kind: 'unexpected_response', status: 500 }));
		expect(await store.saveEditor()).toBe('kept');
		expect(api.getInvoiceSummary).toHaveBeenCalled();
		expect(api.nextInvoiceNumber).toHaveBeenCalled();
		expect(store.editor.invoice.id).toBe(7);
		expect(store.editor.pendingFiles).toEqual([report]);
	});

	it('a removal that failed stays pending and only that removal is retried', async () => {
		const { store, api } = setup(true);
		const gone = { id: 1, invoiceId: 7, fileName: 'a.pdf' } as Attachment;
		const stuck = { id: 2, invoiceId: 7, fileName: 'b.pdf' } as Attachment;
		store.editor.removedAttachments = [gone, stuck];
		api.deleteAttachment.mockImplementation(async (_a: number, _i: number, id: number) => {
			if (id === 2) throw new AppError({ kind: 'unexpected_response', status: 500 });
		});
		api.listAttachments.mockRejectedValue(new AppError({ kind: 'unexpected_response', status: 500 }));
		store.editor.attachments = [gone, stuck];
		expect(await store.saveEditor()).toBe('kept');
		expect(store.editor.removedAttachments).toEqual([stuck]);
		// The read-back failed: the list falls back to what the save knows (the removed one is gone, the stuck one remains).
		expect(store.editor.attachments).toEqual([stuck]);
		api.deleteAttachment.mockClear();
		api.deleteAttachment.mockResolvedValue(undefined);
		await store.saveEditor();
		expect(api.deleteAttachment).toHaveBeenCalledTimes(1);
		expect(api.deleteAttachment.mock.calls[0][2]).toBe(2);
	});

	it('a client quick-add from a clean blank editor still picks the client after a reload', async () => {
		const { store } = setup();
		store.openClientForm(null, true);
		const form = store.clientForm!;
		await store.reload();
		store.assignClientFromForm(form, 9);
		expect(store.editor.invoice.clientId).toBe(9);
	});

	it('is locked from the first write until the flow settles, and a failed save unlocks it and keeps the draft', async () => {
		const { store, api } = setup(true);
		const write = deferred();
		api.createInvoice.mockImplementationOnce(async () => {
			await write.promise;
			throw new AppError({ kind: 'unexpected_response', status: 500 });
		});
		expect(store.saving).toBe(false);
		const pending = store.saveEditor();
		expect(store.saving).toBe(true);
		write.resolve();
		expect(await pending).toBe('failed');
		expect(store.saving).toBe(false);
		expect(store.editor.error).not.toBeNull();
		expect(store.editor.invoice.clientId).toBe(3);
		expect(store.toasts).toHaveLength(0);
	});

	it('updates an existing invoice keeping its id and number', async () => {
		const { store, api, stored } = setup(true);
		store.editor = (store as unknown as { editorFor: (i: Invoice, a: Attachment[]) => typeof store.editor }).editorFor(stored(4), []);
		expect(await store.saveEditor()).toBe('saved');
		expect(api.createInvoice).not.toHaveBeenCalled();
		expect(api.updateInvoice.mock.calls[0][1]).toMatchObject({ id: 4, invoiceNumber: '0004' });
		expect(store.detail?.invoice.id).toBe(4);
	});
});

describe('stale loads', () => {
	it('does not let a late editor load replace a newer one', async () => {
		const { store, api, stored } = setup();
		const slow = deferred<Invoice>();
		api.getInvoice.mockImplementationOnce(async () => slow.promise);
		store.editInvoice(1);
		store.editInvoice(2);
		await flush();
		expect(store.editor.invoice.id).toBe(2);
		slow.resolve(stored(1));
		await flush();
		expect(store.editor.invoice.id).toBe(2);
		expect(vi.mocked(goto)).not.toHaveBeenCalledWith(expect.stringContaining('id=1'));
	});

	it('does not let a late load replace an editor with unsaved changes', async () => {
		const { store, api, stored } = setup();
		const slow = deferred<Invoice>();
		api.getInvoice.mockImplementationOnce(async () => slow.promise);
		store.editInvoice(1);
		store.editor.invoice.notes = 'typed meanwhile';
		slow.resolve(stored(1));
		await flush();
		expect(store.editor.invoice.id).toBeNull();
		expect(store.editor.invoice.notes).toBe('typed meanwhile');
	});

	it('answers true for a load from the address that is no longer wanted, so the view does not report a missing note', async () => {
		const { store, api, stored } = setup();
		const slow = deferred<Invoice>();
		api.getInvoice.mockImplementationOnce(async () => slow.promise);
		const opened = store.openEditorFromAddress(1);
		store.editor.invoice.notes = 'typed meanwhile';
		slow.resolve(stored(1));
		expect(await opened).toBe(true);
		expect(store.editor.invoice.id).toBeNull();
	});

	it('does not let a late detail load win over a newer one', async () => {
		const { store, api, stored } = setup();
		const slow = deferred<Invoice>();
		api.getInvoice.mockImplementationOnce(async () => slow.promise);
		const first = store.openDetail(1);
		await store.openDetail(2);
		expect(store.detail?.invoice.id).toBe(2);
		slow.resolve(stored(1));
		await first;
		expect(store.detail?.invoice.id).toBe(2);
	});

	it('drops an answer that arrives after the account changed', async () => {
		const { store, api, stored } = setup();
		const slow = deferred<Invoice>();
		api.getInvoice.mockImplementationOnce(async () => slow.promise);
		const pending = store.openDetail(1);
		store.account = other;
		slow.resolve(stored(1));
		await pending;
		expect(store.detail).toBeNull();
	});

	it('fetches the invoice and its attachments in parallel', async () => {
		const { store, api, stored } = setup();
		const slow = deferred<Invoice>();
		api.getInvoice.mockImplementationOnce(async () => slow.promise);
		const pending = store.openDetail(1);
		await flush();
		expect(api.listAttachments).toHaveBeenCalledTimes(1);
		slow.resolve(stored(1));
		await pending;
		expect(store.detail?.invoice.id).toBe(1);
	});

	it('assigns the client saved from the form only to the editor it was opened from', () => {
		const { store } = setup();
		store.openClientForm(null, true);
		const form = store.clientForm!;
		store.resetEditor('received');
		store.assignClientFromForm(form, 9);
		expect(store.editor.invoice.clientId).not.toBe(9);

		store.openClientForm(null, true);
		store.assignClientFromForm(store.clientForm!, 9);
		expect(store.editor.invoice.clientId).toBe(9);
	});
});
