import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AppError } from '#lib/application/errors';
import { defaultSettings, type AccountAccess, type AppSettings, type Attachment, type Export, type Invoice, type MailSender, type MailTemplate, type User } from '#lib/domain';
import { AppStore, pendingKey } from './app.svelte';
import { emptySummary, pageOf } from './invoice-page.support';

vi.mock('$app/navigation', () => ({ goto: vi.fn(async () => {}) }));

const FUTURE = '2099-01-01T00:00:00Z';
const base64url = (value: object) => btoa(JSON.stringify(value)).replace(/=+$/, '').replace(/\+/g, '-').replace(/\//g, '_');
const jwt = (sub: number) => `${base64url({ alg: 'HS256', typ: 'JWT' })}.${base64url({ sub: String(sub), sid: 1, exp: 4_000_000_000 })}.signature`;

const ana: User = { id: 1, username: 'ana', displayName: 'Ana', role: 'user', adminGranted: false, canAdmin: false, disabled: false, mustChangePassword: false, createdAt: '', email: null, emailVerified: false, mfaEnabled: false, hasPasskeys: false };
const own: AccountAccess = { owner: { id: 1, username: 'ana', displayName: 'Ana' }, permission: 'owner' };
const shared: AccountAccess = { owner: { id: 2, username: 'luis', displayName: 'Luis' }, permission: 'full' };

function deferred<T = void>() {
	let resolve!: (value: T) => void;
	let reject!: (reason: unknown) => void;
	const promise = new Promise<T>((done, fail) => ((resolve = done), (reject = fail)));
	return { promise, resolve, reject };
}
const settle = () => new Promise((done) => setTimeout(done, 0));
const offline = () => new AppError({ kind: 'transport', detail: 'offline' });

function memoryStorage(): Storage {
	const data = new Map<string, string>();
	return { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => void data.set(k, v), removeItem: (k: string) => void data.delete(k), clear: () => data.clear(), key: () => null, length: 0 } as Storage;
}

const sender = { id: 1, name: 'S1', isDefault: true } as MailSender;
const template: MailTemplate = { id: 1, name: 'T1', subject: 's', body: '', isDefault: true };

/** A signed-in store whose services answer from fakes, so every request is counted. */
async function setup() {
	vi.stubGlobal('localStorage', memoryStorage());
	vi.stubGlobal('location', { pathname: '/' });
	const api = {
		setToken: vi.fn(),
		setLocale: vi.fn(),
		login: vi.fn(async () => ({ token: jwt(1), expiresAt: FUTURE, user: ana })),
		me: vi.fn(async () => ana),
		accounts: vi.fn(async () => [own, shared]),
		getSettings: vi.fn(async (_id: number): Promise<AppSettings> => defaultSettings()),
		grants: vi.fn(async () => []),
		logout: vi.fn(async () => {}),
		setupNeeded: vi.fn(async () => false),
		listClients: vi.fn(async () => []),
		listInvoices: vi.fn(async () => []),
		getInvoiceSummary: vi.fn(async () => emptySummary()),
		listInvoicePage: vi.fn(async () => pageOf([])),
		listTaxes: vi.fn(async () => []),
		listWithholdings: vi.fn(async () => []),
		nextInvoiceNumber: vi.fn(async () => ({ invoiceNumber: '1' })),
		listMailSenders: vi.fn(async () => ({ senders: [sender], microsoftAvailable: false })),
		listMailTemplates: vi.fn(async () => [template]),
		previewMailTemplate: vi.fn(async () => ({ subject: 'r', body: '' }))
	};
	const store = new AppStore(api as never);
	expect(await store.signIn('ana', 'pw')).toBe(true);
	await settle();
	const invoice: Invoice = { ...store.blankInvoice(), id: 5, attachPdf: true, invoiceNumber: '0005' };
	const other: Invoice = { ...store.blankInvoice(), id: 6, attachPdf: true, invoiceNumber: '0006' };
	const attachment = { id: 3, fileName: 'a.pdf', sizeBytes: 1, sendByEmail: true } as Attachment;
	const requestExport = vi.spyOn(store.exportService, 'request').mockImplementation(async () => ({ id: 1 }) as never);
	const setStatus = vi.spyOn(store.invoiceService, 'setStatus').mockImplementation(async (_a, id) => ({ ...invoice, id, status: 'PAGADA' }) as Invoice);
	const openAttachment = vi.spyOn(store.invoiceService, 'openAttachment').mockImplementation(async () => {});
	const sendEmail = vi.spyOn(store.invoiceService, 'sendEmail').mockImplementation(async () => ({ invoiceNumber: '0005', email: { sentTo: 'a@b.c' } }) as never);
	return { store, api, invoice, other, attachment, requestExport, setStatus, openAttachment, sendEmail };
}

beforeEach(() => vi.useFakeTimers({ toFake: ['Date'] }));
afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe('one request per action and target at a time', () => {
	it('queues one PDF export when the download is started twice while it runs', async () => {
		const { store, invoice, requestExport } = await setup();
		const held = deferred<never>();
		requestExport.mockImplementationOnce(() => held.promise);
		const first = store.downloadInvoicePdf(invoice);
		const second = store.downloadInvoicePdf(invoice);
		await settle();
		expect(requestExport).toHaveBeenCalledTimes(1);
		held.resolve({ id: 1 } as never);
		await Promise.all([first, second]);
		expect(requestExport).toHaveBeenCalledTimes(1);
	});

	it('changes the status once when it is picked twice while it runs', async () => {
		const { store, invoice, setStatus } = await setup();
		const held = deferred<Invoice>();
		setStatus.mockImplementationOnce(() => held.promise);
		const first = store.setInvoiceStatus(5, 'PAGADA');
		const second = store.setInvoiceStatus(5, 'PAGADA');
		await settle();
		expect(setStatus).toHaveBeenCalledTimes(1);
		held.resolve({ ...invoice, status: 'PAGADA' });
		await Promise.all([first, second]);
		expect(setStatus).toHaveBeenCalledTimes(1);
	});

	it('opens an attachment once when it is tapped twice while it runs', async () => {
		const { store, attachment, openAttachment } = await setup();
		const held = deferred();
		openAttachment.mockImplementationOnce(() => held.promise);
		const first = store.openAttachment(attachment);
		const second = store.openAttachment(attachment);
		await settle();
		expect(openAttachment).toHaveBeenCalledTimes(1);
		held.resolve();
		await Promise.all([first, second]);
		expect(openAttachment).toHaveBeenCalledTimes(1);
	});

	it('runs an export download once when it is started twice while it runs', async () => {
		const { store } = await setup();
		const held = deferred<string>();
		const work = vi.fn(() => held.promise);
		const first = store.runOnce(pendingKey.exportDownload(7), work);
		const second = store.runOnce(pendingKey.exportDownload(7), work);
		await settle();
		expect(work).toHaveBeenCalledTimes(1);
		expect(store.isPending(pendingKey.exportDownload(7))).toBe(true);
		held.resolve('done');
		expect(await first).toBe('done');
		expect(await second).toBeUndefined();
	});

	it('does not block the same action on another target', async () => {
		const { store, invoice, other, requestExport } = await setup();
		requestExport.mockImplementation(() => new Promise<never>(() => {}));
		void store.downloadInvoicePdf(invoice);
		void store.downloadInvoicePdf(other);
		await settle();
		expect(requestExport).toHaveBeenCalledTimes(2);
		expect(store.isPending(pendingKey.invoicePdf(5))).toBe(true);
		expect(store.isPending(pendingKey.invoicePdf(6))).toBe(true);
	});

	it('is pending while the request runs and not after it succeeds', async () => {
		const { store, invoice, requestExport } = await setup();
		const held = deferred<never>();
		requestExport.mockImplementationOnce(() => held.promise);
		const running = store.downloadInvoicePdf(invoice);
		expect(store.isPending(pendingKey.invoicePdf(5))).toBe(true);
		held.resolve({ id: 1 } as never);
		await running;
		expect(store.isPending(pendingKey.invoicePdf(5))).toBe(false);
		await store.downloadInvoicePdf(invoice);
		expect(requestExport).toHaveBeenCalledTimes(2);
	});

	it('is not pending after the request fails, and the error is still shown', async () => {
		const { store, invoice, requestExport } = await setup();
		requestExport.mockRejectedValueOnce(offline());
		await store.downloadInvoicePdf(invoice);
		expect(store.isPending(pendingKey.invoicePdf(5))).toBe(false);
		expect(store.toasts.filter((toast) => toast.error)).toHaveLength(1);
	});

	it('clears the pending keys when the session ends', async () => {
		const { store, invoice, requestExport } = await setup();
		requestExport.mockImplementation(() => new Promise<never>(() => {}));
		void store.downloadInvoicePdf(invoice);
		expect(store.isPending(pendingKey.invoicePdf(5))).toBe(true);
		await store.signOut();
		expect(store.isPending(pendingKey.invoicePdf(5))).toBe(false);
	});

	it('clears the pending keys when the account is switched', async () => {
		const { store, invoice, requestExport } = await setup();
		requestExport.mockImplementation(() => new Promise<never>(() => {}));
		void store.downloadInvoicePdf(invoice);
		expect(store.isPending(pendingKey.invoicePdf(5))).toBe(true);
		store.switchAccount(2);
		await settle();
		expect(store.isPending(pendingKey.invoicePdf(5))).toBe(false);
	});

	it('does not let a request from a left account clear a key started after the switch', async () => {
		const { store, invoice, requestExport } = await setup();
		const old = deferred<never>();
		requestExport.mockImplementationOnce(() => old.promise);
		void store.downloadInvoicePdf(invoice);
		store.switchAccount(2);
		await settle();
		requestExport.mockImplementationOnce(() => new Promise<never>(() => {}));
		void store.downloadInvoicePdf(invoice);
		old.resolve({ id: 1 } as never);
		await settle();
		expect(store.isPending(pendingKey.invoicePdf(5))).toBe(true);
	});
});

describe('asking to send an invoice by email', () => {
	it('opens one dialog when asked twice quickly, and sends once when it is confirmed', async () => {
		const { store, api, invoice, sendEmail } = await setup();
		const senders = deferred<{ senders: MailSender[]; microsoftAvailable: boolean }>();
		api.listMailSenders.mockImplementationOnce(() => senders.promise);
		const first = store.askSendInvoiceEmail(invoice, 'a@b.c');
		const second = store.askSendInvoiceEmail(invoice, 'a@b.c');
		await settle();
		expect(store.isPending(pendingKey.invoiceEmail(5))).toBe(true);
		senders.resolve({ senders: [sender], microsoftAvailable: false });
		await Promise.all([first, second]);
		expect(api.listMailSenders).toHaveBeenCalledTimes(1);
		expect(store.confirmRequest).not.toBeNull();
		expect(store.isPending(pendingKey.invoiceEmail(5))).toBe(false);
		await store.resolveConfirm(true);
		expect(sendEmail).toHaveBeenCalledTimes(1);
		expect(store.confirmRequest).toBeNull();
	});
});

describe('the confirmation dialog while the confirmed work runs', () => {
	const request = (onConfirm: () => Promise<void>) => ({ title: 't', message: 'm', confirmLabel: 'go', onConfirm });

	it('stays open and pending until the work settles, then closes', async () => {
		const { store } = await setup();
		const held = deferred();
		const asked = request(() => held.promise);
		store.confirm(asked);
		const resolving = store.resolveConfirm(true);
		await settle();
		expect(store.confirmRequest).toBe(asked);
		expect(store.confirmBusy).toBe(true);
		held.resolve();
		await resolving;
		expect(store.confirmRequest).toBeNull();
		expect(store.confirmBusy).toBe(false);
	});

	it('ignores confirm and cancel while it is pending, so the work runs once', async () => {
		const { store } = await setup();
		const held = deferred();
		const onConfirm = vi.fn(() => held.promise);
		const asked = request(onConfirm);
		store.confirm(asked);
		const resolving = store.resolveConfirm(true);
		await store.resolveConfirm(true);
		await store.resolveConfirm(false);
		expect(onConfirm).toHaveBeenCalledTimes(1);
		expect(store.confirmRequest).toBe(asked);
		held.resolve();
		await resolving;
		expect(store.confirmRequest).toBeNull();
	});

	it('leaves a confirmation opened by the confirmed work open and usable', async () => {
		const { store } = await setup();
		const next = request(async () => {});
		store.confirm(request(async () => store.confirm(next)));
		await store.resolveConfirm(true);
		expect(store.confirmRequest).toBe(next);
		expect(store.confirmBusy).toBe(false);
	});

	it('closes when the confirmed work fails and reports the failure once', async () => {
		const { store } = await setup();
		store.confirm(request(async () => void (await store.take(Promise.reject(offline())))));
		await store.resolveConfirm(true);
		expect(store.confirmRequest).toBeNull();
		expect(store.confirmBusy).toBe(false);
		expect(store.toasts.filter((toast) => toast.error)).toHaveLength(1);
	});

	it('still closes at once when it is cancelled', async () => {
		const { store } = await setup();
		store.confirm(request(async () => {}));
		await store.resolveConfirm(false);
		expect(store.confirmRequest).toBeNull();
	});
});

describe('the rest of the store actions that start a request', () => {
	type Case = {
		name: string;
		key: string;
		/** Installs the held (or failing) request and returns how many requests were made. */
		install: (ctx: Awaited<ReturnType<typeof setup>>, behaviour: { held: Promise<unknown> } | { fail: unknown }) => () => number;
		start: (ctx: Awaited<ReturnType<typeof setup>>) => Promise<unknown>;
	};
	const recurring = { id: 4, name: 'R', active: true, autoSend: false } as never;
	const answer = (behaviour: { held: Promise<unknown> } | { fail: unknown }, value: unknown) => async () => {
		if ('fail' in behaviour) throw behaviour.fail;
		await behaviour.held;
		return value;
	};
	const cases: Case[] = [
		{
			name: 'flagging an attachment for the email',
			key: pendingKey.attachmentSend(3),
			install: ({ store }, behaviour) => {
				const spy = vi.spyOn(store.invoiceService, 'setAttachmentSendByEmail').mockImplementation(answer(behaviour, { id: 3, sendByEmail: false }) as never);
				return () => spy.mock.calls.length;
			},
			start: ({ store, attachment }) => store.setAttachmentSendByEmail(attachment, false)
		},
		{
			name: 'switching a recurring template on or off',
			key: pendingKey.recurringActive(4),
			install: ({ store }, behaviour) => {
				const spy = vi.spyOn(store.recurringService, 'setActive').mockImplementation(answer(behaviour, { id: 4, name: 'R' }) as never);
				return () => spy.mock.calls.length;
			},
			start: ({ store }) => store.setRecurringActive(recurring, false)
		},
		{
			name: 'switching the automatic send of a recurring template',
			key: pendingKey.recurringAutoSend(4),
			install: ({ store }, behaviour) => {
				const spy = vi.spyOn(store.recurringService, 'setAutoSend').mockImplementation(answer(behaviour, { id: 4, name: 'R' }) as never);
				return () => spy.mock.calls.length;
			},
			start: ({ store }) => store.setRecurringAutoSend(recurring, true)
		},
		{
			name: 'exporting the selected invoices',
			key: pendingKey.exportInvoices(),
			install: ({ requestExport }, behaviour) => {
				requestExport.mockReset();
				requestExport.mockImplementation(answer(behaviour, { id: 1 }) as never);
				return () => requestExport.mock.calls.length;
			},
			start: ({ store }) => store.exportSelectedInvoices()
		},
		{
			name: 'exporting a list as CSV',
			key: pendingKey.exportCsv('issued'),
			install: ({ requestExport }, behaviour) => {
				requestExport.mockReset();
				requestExport.mockImplementation(answer(behaviour, { id: 1 }) as never);
				return () => requestExport.mock.calls.length;
			},
			start: ({ store, invoice }) => store.exportAllInvoices('issued', 'all')
		},
		{
			name: 'exporting the selected movements',
			key: pendingKey.exportMovements(),
			install: ({ store }, behaviour) => {
				const spy = vi.spyOn(store.exportService, 'requestMovements').mockImplementation(answer(behaviour, { id: 1 }) as never);
				vi.spyOn(store.movementSelection, 'ids').mockReturnValue([9]);
				return () => spy.mock.calls.length;
			},
			start: ({ store }) => store.exportSelectedMovements([{ id: 9 } as never])
		}
	];

	describe.each(cases)('$name', (item) => {
		it('makes one request when started twice while it runs, and releases the key on success', async () => {
			const ctx = await setup();
			const held = deferred();
			const requests = item.install(ctx, { held: held.promise });
			const first = item.start(ctx);
			const second = item.start(ctx);
			await settle();
			expect(requests()).toBe(1);
			expect(ctx.store.isPending(item.key)).toBe(true);
			held.resolve();
			await Promise.all([first, second]);
			expect(requests()).toBe(1);
			expect(ctx.store.isPending(item.key)).toBe(false);
		});

		it('releases the key when the request fails, and shows the error', async () => {
			const ctx = await setup();
			const requests = item.install(ctx, { fail: offline() });
			await item.start(ctx);
			expect(requests()).toBe(1);
			expect(ctx.store.isPending(item.key)).toBe(false);
			expect(ctx.store.toasts.filter((toast) => toast.error)).toHaveLength(1);
		});
	});

	it('signs out once when asked twice while the server is revoking, and ends the session', async () => {
		const { store, api } = await setup();
		const held = deferred();
		api.logout.mockImplementationOnce(() => held.promise);
		const first = store.signOut();
		const second = store.signOut();
		await settle();
		expect(api.logout).toHaveBeenCalledTimes(1);
		expect(store.isPending(pendingKey.signOut())).toBe(true);
		held.resolve();
		await Promise.all([first, second]);
		expect(api.logout).toHaveBeenCalledTimes(1);
		expect(store.signedIn).toBe(false);
		expect(store.isPending(pendingKey.signOut())).toBe(false);
	});

	it('releases the sign-out key when revoking fails, the session still ends', async () => {
		const { store, api } = await setup();
		api.logout.mockRejectedValueOnce(offline());
		await store.signOut();
		expect(store.signedIn).toBe(false);
		expect(store.isPending(pendingKey.signOut())).toBe(false);
	});
});

describe('signing out and its confirmation', () => {
	const broadcasts = (store: AppStore) => vi.spyOn((store as unknown as { sync: { broadcast: (message: unknown) => void } }).sync, 'broadcast');

	it('signing out does not wait for a revoke that hangs', async () => {
		const { store, api } = await setup();
		vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] });
		api.logout.mockImplementationOnce(() => new Promise<void>(() => {}));
		api.setToken.mockClear();
		void store.signOut();
		await vi.advanceTimersByTimeAsync(4_000);
		expect(store.signedIn).toBe(true);
		await vi.advanceTimersByTimeAsync(2_000);
		expect(store.signedIn).toBe(false);
		expect(api.setToken).toHaveBeenCalledWith(null);
		expect(api.logout).toHaveBeenCalledTimes(1);
		expect(store.isPending(pendingKey.signOut())).toBe(false);
	});

	it('ignores a revoke that fails after the bound', async () => {
		const { store, api } = await setup();
		vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] });
		const late = deferred<void>();
		api.logout.mockImplementationOnce(() => late.promise);
		void store.signOut();
		await vi.advanceTimersByTimeAsync(6_000);
		expect(store.signedIn).toBe(false);
		late.reject(offline());
		await vi.advanceTimersByTimeAsync(0);
		expect(store.signedIn).toBe(false);
		expect(store.toasts).toHaveLength(0);
	});

	it('signs out with a dirty editor: the dialog stays open until the logout settles, then the session ends', async () => {
		const { store, api } = await setup();
		const send = broadcasts(store);
		store.editor.invoice.notes = 'unsaved';
		vi.spyOn(store.editor, 'isDirty', 'get').mockReturnValue(true);
		const held = deferred<void>();
		api.logout.mockImplementationOnce(() => held.promise);
		store.logout();
		const asked = store.confirmRequest;
		expect(asked).not.toBeNull();
		const confirming = store.resolveConfirm(true);
		await settle();
		expect(store.confirmBusy).toBe(true);
		expect(store.confirmRequest).toBe(asked);
		await store.resolveConfirm(true);
		expect(api.logout).toHaveBeenCalledTimes(1);
		held.resolve();
		await confirming;
		expect(store.confirmRequest).toBeNull();
		expect(store.signedIn).toBe(false);
		expect(send.mock.calls.filter(([message]) => (message as { type: string }).type === 'logout')).toHaveLength(1);
		expect(store.isPending(pendingKey.signOut())).toBe(false);
	});

	it('a confirmation whose work throws synchronously closes and reports once', async () => {
		const { store } = await setup();
		store.confirm({
			title: 't',
			message: 'm',
			confirmLabel: 'go',
			onConfirm: () => {
				throw offline();
			}
		});
		await store.resolveConfirm(true);
		expect(store.confirmRequest).toBeNull();
		expect(store.confirmBusy).toBe(false);
		expect(store.toasts.filter((toast) => toast.error)).toHaveLength(1);
	});

	it('a session end during a pending confirmation releases it and a later confirmation can be answered', async () => {
		const { store } = await setup();
		store.confirm({ title: 't', message: 'm', confirmLabel: 'go', onConfirm: () => new Promise<void>(() => {}) });
		void store.resolveConfirm(true);
		await settle();
		expect(store.confirmBusy).toBe(true);
		await store.signOut();
		expect(store.confirmRequest).toBeNull();
		expect(store.confirmBusy).toBe(false);
		const onConfirm = vi.fn(async () => {});
		store.confirm({ title: 't2', message: 'm', confirmLabel: 'go', onConfirm });
		await store.resolveConfirm(true);
		expect(onConfirm).toHaveBeenCalledTimes(1);
		expect(store.confirmRequest).toBeNull();
	});
});
