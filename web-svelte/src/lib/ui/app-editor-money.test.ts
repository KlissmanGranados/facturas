import { describe, expect, it, vi } from 'vitest';
import type { AccountAccess, Invoice, User } from '#lib/domain';
import { AppStore } from './app.svelte';
import { emptySummary, pageOf } from './invoice-page.support';

vi.mock('$app/navigation', () => ({ goto: vi.fn(async () => {}) }));

const user: User = { id: 1, username: 'ana', displayName: 'Ana', role: 'user', adminGranted: false, canAdmin: false, disabled: false, mustChangePassword: false, createdAt: '', email: null, emailVerified: false, mfaEnabled: false, hasPasskeys: false };
const owner: AccountAccess = { owner: { id: 1, username: 'ana', displayName: 'Ana' }, permission: 'owner' };

function setup() {
	let blank!: Invoice;
	const api = {
		setToken: vi.fn(),
		setLocale: vi.fn(),
		createInvoice: vi.fn(async (_account: number, invoice: Invoice) => ({ ...invoice, id: 7, invoiceNumber: '0007' })),
		updateInvoice: vi.fn(async (_account: number, invoice: Invoice) => invoice),
		getInvoice: vi.fn(async (_account: number, id: number) => ({ ...blank, id, invoiceNumber: '0007', clientId: 3 })),
		deleteAttachment: vi.fn(async () => {}),
		listAttachments: vi.fn(async () => []),
		uploadAttachments: vi.fn(async () => []),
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
	blank = store.blankInvoice();
	store.editor.invoice.clientId = 3;
	store.editor.items[0].description = 'Service';
	store.editor.items[0].unitPrice = 10;
	return { store, api };
}

describe('saving a note whose tax unit preview is not final (S37)', () => {
	it('does not save while the lookup failed: it says why and sends nothing', async () => {
		const { store, api } = setup();
		store.editor.taxUnit = 'failed';
		expect(await store.saveEditor()).toBe('failed');
		expect(api.createInvoice).not.toHaveBeenCalled();
		expect(store.editor.error).toBeTruthy();
	});

	it('does not save while the lookup is pending either', async () => {
		const { store, api } = setup();
		store.editor.taxUnit = 'pending';
		expect(await store.saveEditor()).toBe('failed');
		expect(api.createInvoice).not.toHaveBeenCalled();
		expect(store.editor.error).toBeTruthy();
	});

	it('saves as before once the lookup is settled', async () => {
		const { store, api } = setup();
		store.editor.taxUnit = 'idle';
		expect(await store.saveEditor()).toBe('saved');
		expect(api.createInvoice).toHaveBeenCalledOnce();
	});
});

describe('saving a note with an exchange rate that is not above zero (S38)', () => {
	const differing = (rate: number) => {
		const ctx = setup();
		Object.assign(ctx.store.editor.invoice, { currencyCode: 'USD', rateCurrencyCode: 'VES', exchangeRate: rate });
		return ctx;
	};

	it.each([0, -3, Number.NaN, Number.POSITIVE_INFINITY])('refuses rate %s before any request, with the message on the field', async (rate) => {
		const { store, api } = differing(rate);
		expect(await store.saveEditor()).toBe('skipped');
		expect(api.createInvoice).not.toHaveBeenCalled();
		expect(store.editor.errors.exchangeRate).toBeTruthy();
	});

	it('saves a valid rate as before', async () => {
		const { store, api } = differing(36.5);
		expect(await store.saveEditor()).toBe('saved');
		expect(api.createInvoice).toHaveBeenCalledOnce();
		expect(store.editor.errors.exchangeRate).toBeUndefined();
	});

	it('needs no rate when both currencies are the same', async () => {
		const { store, api } = setup();
		Object.assign(store.editor.invoice, { currencyCode: 'USD', rateCurrencyCode: 'usd', exchangeRate: 0 });
		expect(await store.saveEditor()).toBe('saved');
		expect(api.createInvoice).toHaveBeenCalledOnce();
	});
});
