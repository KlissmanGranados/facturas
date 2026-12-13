import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AccountAccess, Invoice, MailSender, MailTemplate, User } from '#lib/domain';
import { AppError } from '#lib/application/errors';
import { AppStore } from './app.svelte';

vi.mock('$app/navigation', () => ({ goto: vi.fn(async () => {}) }));

const user: User = { id: 1, username: 'ana', displayName: 'Ana', role: 'user', adminGranted: false, canAdmin: false, disabled: false, mustChangePassword: false, createdAt: '', email: null, emailVerified: false, mfaEnabled: false, hasPasskeys: false };
const owner: AccountAccess = { owner: { id: 1, username: 'ana', displayName: 'Ana' }, permission: 'owner' };

function deferred<T = void>() {
	let resolve!: (value: T) => void;
	const promise = new Promise<T>((done) => (resolve = done));
	return { promise, resolve };
}
const flush = () => new Promise((done) => setTimeout(done, 0));

const sender = (id: number, isDefault = false) => ({ id, name: `S${id}`, isDefault }) as MailSender;
const template = (id: number, isDefault = false): MailTemplate => ({ id, name: `T${id}`, subject: `s${id}`, body: '', isDefault });

function setup(templates: MailTemplate[] = [template(1, true), template(2), template(3)], senders: MailSender[] = [sender(1, true), sender(2)]) {
	const api = {
		setToken: vi.fn(),
		setLocale: vi.fn(),
		logout: vi.fn(async () => {}),
		listMailSenders: vi.fn(async (_account: number) => ({ senders: structuredClone(senders), microsoftAvailable: false })),
		listMailTemplates: vi.fn(async (_account: number) => structuredClone(templates)),
		createMailSender: vi.fn(async () => sender(9)),
		createMailTemplate: vi.fn(async () => template(9)),
		previewMailTemplate: vi.fn(async (_account: number, item: { subject: string }, _invoice?: number) => ({ subject: `rendered ${item.subject}`, body: '' }))
	};
	const store = new AppStore(api as never);
	store.user = user;
	store.account = owner;
	const invoice: Invoice = { ...store.blankInvoice(), id: 5, attachPdf: true, invoiceNumber: '0005' };
	return { store, api, invoice };
}

beforeEach(() => vi.useFakeTimers({ toFake: ['Date'] }));
afterEach(() => vi.useRealTimers());

describe('opening the send dialog', () => {
	it('asks for senders and templates without waiting for one another, and for one preview only', async () => {
		const { store, api, invoice } = setup();
		const senders = deferred<{ senders: MailSender[]; microsoftAvailable: boolean }>();
		api.listMailSenders.mockImplementationOnce(() => senders.promise);
		const opening = store.askSendInvoiceEmail(invoice, 'a@b.c');
		await flush();
		// The templates were requested while the senders were still pending.
		expect(api.listMailTemplates).toHaveBeenCalledTimes(1);
		senders.resolve({ senders: [sender(1, true)], microsoftAvailable: false });
		await opening;
		// Three templates, one shown: one preview, for the selected one.
		expect(api.previewMailTemplate).toHaveBeenCalledTimes(1);
		expect(api.previewMailTemplate.mock.calls[0][1]).toMatchObject({ subject: 's1' });
		expect(store.confirmRequest?.extraSelect?.value).toBe(1);
		expect(store.confirmRequest?.extraSelect?.hints).toEqual({ 1: expect.stringContaining('rendered s1') });
	});

	it('asks for the preview of another template when it is selected, once, and reuses it afterwards', async () => {
		const { store, api, invoice } = setup();
		await store.askSendInvoiceEmail(invoice, 'a@b.c');
		const select = store.confirmRequest!.extraSelect!;
		select.value = 2;
		await flush();
		expect(api.previewMailTemplate).toHaveBeenCalledTimes(2);
		expect(store.confirmRequest?.extraSelect?.hints?.[2]).toContain('rendered s2');
		select.value = 1;
		select.value = 2;
		await flush();
		expect(api.previewMailTemplate).toHaveBeenCalledTimes(2);
		expect(store.confirmRequest?.extraSelect?.hints?.[1]).toContain('rendered s1');
	});

	it('shows the single template of an account with one, with one preview', async () => {
		const { store, api, invoice } = setup([template(4, true)]);
		await store.askSendInvoiceEmail(invoice, 'a@b.c');
		expect(api.previewMailTemplate).toHaveBeenCalledTimes(1);
		expect(store.confirmRequest?.message).toContain('rendered s4');
	});

	it('sends with the template and the sender that were picked', async () => {
		const { store, api, invoice } = setup();
		const send = vi.fn(async () => ({ invoiceNumber: '0005', email: { sentTo: 'a@b.c' } }));
		(api as Record<string, unknown>).sendInvoiceEmail = send;
		await store.askSendInvoiceEmail(invoice, 'a@b.c');
		store.confirmRequest!.extraSelect!.value = 3;
		await store.resolveConfirm(true);
		expect(send).toHaveBeenCalledWith(1, 5, 1, 3);
	});
});

describe('reusing the sender and template lists', () => {
	it('reuses a list within its lifetime and asks again after it', async () => {
		const { store, api } = setup();
		await store.loadMailSenders();
		await store.loadMailSenders();
		expect(api.listMailSenders).toHaveBeenCalledTimes(1);
		vi.setSystemTime(Date.now() + 31_000);
		await store.loadMailSenders();
		expect(api.listMailSenders).toHaveBeenCalledTimes(2);
	});

	it('drops the lists when a sender or a template is written', async () => {
		const { store, api } = setup();
		await store.loadMailSenders();
		await store.loadMailTemplates();
		await store.api.createMailSender(1, {} as never, '');
		await store.loadMailSenders();
		expect(api.listMailSenders).toHaveBeenCalledTimes(2);
		await store.api.createMailTemplate(1, {} as never);
		await store.loadMailTemplates();
		expect(api.listMailTemplates).toHaveBeenCalledTimes(2);
	});

	it('drops the lists on sign-out and never serves them to another account', async () => {
		const { store, api } = setup();
		await store.loadMailSenders();
		await store.signOut();
		store.user = user;
		store.account = owner;
		await store.loadMailSenders();
		expect(api.listMailSenders).toHaveBeenCalledTimes(2);
		store.account = { owner: { id: 2, username: 'luis', displayName: 'Luis' }, permission: 'full' };
		await store.loadMailSenders();
		expect(api.listMailSenders).toHaveBeenCalledTimes(3);
		expect(api.listMailSenders.mock.calls.map((call) => call[0])).toEqual([1, 1, 2]);
	});
});

describe('views that manage a list', () => {
	it('request the senders and templates again inside the cache lifetime, and consulting places reuse the fresh answer', async () => {
		const { store, api } = setup();
		await store.loadMailSenders();
		await store.loadMailSenders(true);
		expect(api.listMailSenders).toHaveBeenCalledTimes(2);
		await store.loadMailSenders();
		expect(api.listMailSenders).toHaveBeenCalledTimes(2);
		await store.loadMailTemplates();
		await store.loadMailTemplates(true);
		expect(api.listMailTemplates).toHaveBeenCalledTimes(2);
	});

	it('request the bank accounts again inside the cache lifetime', async () => {
		const { store, api } = setup();
		const list = vi.fn(async () => []);
		(api as Record<string, unknown>).listBankAccounts = list;
		await store.bankService.accounts(owner);
		await store.freshly(() => store.bankService.accounts(owner));
		expect(list).toHaveBeenCalledTimes(2);
		await store.bankService.accounts(owner);
		expect(list).toHaveBeenCalledTimes(2);
	});
});

describe('resending an invoice whose earlier email is unconfirmed', () => {
	const unconfirmedInvoice = (invoice: Invoice): Invoice => ({ ...invoice, email: { ...invoice.email, unconfirmed: true } });
	const answer = { invoiceNumber: '0005', email: { sentTo: 'a@b.c' } };

	it('names the risk in the confirmation and sends exactly one request with confirm_resend', async () => {
		const { store, api, invoice } = setup();
		const send = vi.fn(async () => answer);
		(api as Record<string, unknown>).sendInvoiceEmail = send;
		await store.askSendInvoiceEmail(unconfirmedInvoice(invoice), 'a@b.c');
		expect(store.confirmRequest?.title).toMatch(/de nuevo/);
		expect(store.confirmRequest?.message).toMatch(/ya haya recibido/);
		expect(store.confirmRequest?.message).not.toMatch(/Solo se puede enviar una vez/);
		expect(send).not.toHaveBeenCalled();
		await store.resolveConfirm(true);
		expect(send).toHaveBeenCalledTimes(1);
		expect(send).toHaveBeenCalledWith(1, 5, 1, 1, true);
	});

	it('sends a first send and the retry after a refused delivery without the confirmation', async () => {
		const { store, api, invoice } = setup();
		const send = vi.fn(async () => answer);
		(api as Record<string, unknown>).sendInvoiceEmail = send;
		await store.askSendInvoiceEmail(invoice, 'a@b.c');
		await store.resolveConfirm(true);
		await store.askSendInvoiceEmail({ ...invoice, email: { ...invoice.email, error: '550 refused' } }, 'a@b.c');
		expect(store.confirmRequest?.message).toMatch(/Solo se puede enviar una vez/);
		await store.resolveConfirm(true);
		expect(send).toHaveBeenCalledTimes(2);
		for (const call of send.mock.calls) expect(call).toHaveLength(4);
	});

	it('does not remember the confirmation for the next send', async () => {
		const { store, api, invoice } = setup();
		const send = vi.fn(async () => answer);
		(api as Record<string, unknown>).sendInvoiceEmail = send;
		await store.askSendInvoiceEmail(unconfirmedInvoice(invoice), 'a@b.c');
		await store.resolveConfirm(true);
		await store.askSendInvoiceEmail(invoice, 'a@b.c');
		await store.resolveConfirm(true);
		expect(send.mock.calls[0]).toHaveLength(5);
		expect(send.mock.calls[1]).toHaveLength(4);
	});

	it('reports the server message once, refetches the invoice and sends nothing else when a first send is refused as unconfirmed', async () => {
		const { store, api, invoice } = setup();
		const refused = new AppError({ kind: 'server', status: 409, code: 'invoice.email_unconfirmed', message: 'It may have been delivered' });
		const send = vi.fn(async () => {
			throw refused;
		});
		const fresh = { ...invoice, email: { ...invoice.email, unconfirmed: true } };
		const getInvoice = vi.fn(async () => fresh);
		Object.assign(api, { sendInvoiceEmail: send, getInvoice });
		store.invoiceResults = [invoice];
		await store.askSendInvoiceEmail(invoice, 'a@b.c');
		await store.resolveConfirm(true);
		expect(send).toHaveBeenCalledTimes(1);
		expect(getInvoice).toHaveBeenCalledTimes(1);
		expect(store.toasts.filter((toast) => toast.error)).toHaveLength(1);
		expect(store.toasts[0].text).toContain('It may have been delivered');
		expect(store.invoiceResults[0].email.unconfirmed).toBe(true);
		expect(store.confirmRequest).toBeNull();
	});

	it('makes no second request when the button is tapped while the dialog opens or the send runs', async () => {
		const { store, api, invoice } = setup();
		const senders = deferred<{ senders: MailSender[]; microsoftAvailable: boolean }>();
		api.listMailSenders.mockImplementationOnce(() => senders.promise);
		const running = deferred<typeof answer>();
		const send = vi.fn(() => running.promise);
		(api as Record<string, unknown>).sendInvoiceEmail = send;
		const target = unconfirmedInvoice(invoice);
		const first = store.askSendInvoiceEmail(target, 'a@b.c');
		const second = store.askSendInvoiceEmail(target, 'a@b.c');
		await flush();
		senders.resolve({ senders: [sender(1, true)], microsoftAvailable: false });
		await Promise.all([first, second]);
		expect(api.listMailSenders).toHaveBeenCalledTimes(1);
		const confirming = store.resolveConfirm(true);
		const again = store.resolveConfirm(true);
		await flush();
		expect(send).toHaveBeenCalledTimes(1);
		running.resolve(answer);
		await Promise.all([confirming, again]);
		expect(send).toHaveBeenCalledTimes(1);
	});
});
