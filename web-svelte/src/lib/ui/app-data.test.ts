import { beforeEach, describe, expect, it, vi } from 'vitest';
import { goto } from '$app/navigation';
import { AppError } from '#lib/application/errors';
import { newClient, newTax, newWithholding, type AccountAccess, type Client, type Invoice, type InvoiceFilter, type Tax, type User, type Withholding } from '#lib/domain';
import { AppStore } from './app.svelte';
import { EditorState } from './editor.svelte';

vi.mock('$app/navigation', () => ({ goto: vi.fn(async () => {}) }));

const user: User = { id: 1, username: 'ana', displayName: 'Ana', role: 'user', adminGranted: false, canAdmin: false, disabled: false, mustChangePassword: false, createdAt: '', email: null, emailVerified: false, mfaEnabled: false, hasPasskeys: false };
const owner: AccountAccess = { owner: { id: 1, username: 'ana', displayName: 'Ana' }, permission: 'owner' };

function deferred<T = void>() {
	let resolve!: (value: T) => void;
	let reject!: (reason: unknown) => void;
	const promise = new Promise<T>((done, fail) => ((resolve = done), (reject = fail)));
	return { promise, resolve, reject };
}

const flush = () => new Promise((done) => setTimeout(done, 0));

/**
 * An in-memory server: the lists answer from what the writes stored, the way the real one does (a tax delete detaches the
 * invoice and withholding rows that pointed to it, the default flag moves, the next number advances on create).
 */
function fakeServer() {
	const db = {
		clients: [] as Client[],
		taxes: [] as Tax[],
		withholdings: [] as Withholding[],
		invoices: [] as Invoice[],
		sequence: { 'issued:true': 0, 'issued:false': 0, 'received:true': 0 } as Record<string, number>,
		id: 100
	};
	const nextOf = (direction: string, fiscal: boolean) => String((db.sequence[`${direction}:${direction === 'received' ? true : fiscal}`] ?? 0) + 1);
	const api = {
		setToken: vi.fn(),
		setLocale: vi.fn(),
		logout: vi.fn(async () => {}),
		listClients: vi.fn(async () => structuredClone(db.clients)),
		createClient: vi.fn(async (_a: number, client: Client) => {
			const saved = { ...client, id: ++db.id };
			db.clients.push(saved);
			return structuredClone(saved);
		}),
		updateClient: vi.fn(async (_a: number, client: Client) => {
			db.clients = db.clients.map((item) => (item.id === client.id ? { ...client } : item));
			return structuredClone(client);
		}),
		deleteClient: vi.fn(async (_a: number, id: number) => {
			db.clients = db.clients.filter((item) => item.id !== id);
		}),
		listTaxes: vi.fn(async () => structuredClone(db.taxes)),
		createTax: vi.fn(async (_a: number, tax: Tax) => {
			const saved = { ...tax, id: ++db.id };
			if (saved.isDefault) db.taxes.forEach((item) => (item.isDefault = false));
			db.taxes.push(saved);
			return structuredClone(saved);
		}),
		updateTax: vi.fn(async (_a: number, tax: Tax) => {
			if (tax.isDefault) db.taxes.forEach((item) => (item.isDefault = false));
			db.taxes = db.taxes.map((item) => (item.id === tax.id ? { ...tax } : item));
			return structuredClone(tax);
		}),
		deleteTax: vi.fn(async (_a: number, id: number) => {
			db.taxes = db.taxes.filter((item) => item.id !== id);
			for (const invoice of db.invoices) for (const line of invoice.taxes) if (line.taxId === id) line.taxId = null;
			for (const item of db.withholdings) if (item.baseTaxId === id) item.baseTaxId = null;
		}),
		listWithholdings: vi.fn(async () => structuredClone(db.withholdings)),
		createWithholding: vi.fn(async (_a: number, withholding: Withholding) => {
			const saved = { ...withholding, id: ++db.id };
			db.withholdings.push(saved);
			return structuredClone(saved);
		}),
		updateWithholding: vi.fn(async (_a: number, withholding: Withholding) => {
			db.withholdings = db.withholdings.map((item) => (item.id === withholding.id ? { ...withholding } : item));
			return structuredClone(withholding);
		}),
		deleteWithholding: vi.fn(async (_a: number, id: number) => {
			db.withholdings = db.withholdings.filter((item) => item.id !== id);
			for (const invoice of db.invoices) for (const line of invoice.withholdings) if (line.withholdingId === id) line.withholdingId = null;
		}),
		searchInvoices: vi.fn(async (_a: number, filter: InvoiceFilter, direction = 'issued', _signal?: AbortSignal) =>
			structuredClone(db.invoices.filter((item) => item.direction === direction && item.invoiceNumber.includes(filter.invoiceNumber)))
		),
		getInvoice: vi.fn(async (_a: number, id: number) => structuredClone(db.invoices.find((item) => item.id === id)!)),
		listAttachments: vi.fn(async () => []),
		uploadAttachments: vi.fn(async () => []),
		deleteAttachment: vi.fn(async () => {}),
		createInvoice: vi.fn(async (_a: number, invoice: Invoice) => {
			const key = `${invoice.direction}:${invoice.direction === 'received' ? true : invoice.fiscal}`;
			db.sequence[key] += 1;
			const saved = { ...structuredClone(invoice), id: ++db.id, invoiceNumber: String(db.sequence[key]) };
			db.invoices.push(saved);
			return structuredClone(saved);
		}),
		updateInvoice: vi.fn(async (_a: number, invoice: Invoice) => {
			db.invoices = db.invoices.map((item) => (item.id === invoice.id ? structuredClone(invoice) : item));
			return structuredClone(invoice);
		}),
		deleteInvoice: vi.fn(async (_a: number, id: number) => {
			db.invoices = db.invoices.filter((item) => item.id !== id);
		}),
		nextInvoiceNumber: vi.fn(async (_a: number, fiscal = true, direction = 'issued') => nextOf(direction, fiscal))
	};
	return { api, db };
}

const READS = ['listClients', 'listTaxes', 'listWithholdings', 'searchInvoices', 'nextInvoiceNumber'] as const;

/** The reads made since `start`, as `name` or `name:direction[:fiscal]`, sorted. */
function reads(api: ReturnType<typeof fakeServer>['api']): string[] {
	const out: string[] = [];
	for (const name of READS) {
		for (const call of api[name].mock.calls as unknown[][]) {
			if (name === 'searchInvoices') out.push(`${name}:${call[2] ?? 'issued'}`);
			else if (name === 'nextInvoiceNumber') out.push(`${name}:${call[2] ?? 'issued'}:${call[1] ?? true}`);
			else out.push(name);
		}
	}
	return out.sort();
}

function clearReads(api: ReturnType<typeof fakeServer>['api']) {
	for (const name of READS) api[name].mockClear();
}

async function setup() {
	const server = fakeServer();
	const store = new AppStore(server.api as never);
	store.user = user;
	store.account = owner;
	await store.reload();
	expect(store.dataStatus).toBe('ready');
	clearReads(server.api);
	return { ...server, store };
}

/** What a full reload would show, compared with what the store shows after a partial refresh. */
function lists(store: AppStore) {
	return JSON.parse(
		JSON.stringify({
			clients: store.clients,
			taxes: store.taxes,
			withholdings: store.withholdings,
			invoices: store.invoices,
			received: store.receivedInvoices,
			results: store.invoiceResults,
			next: [store.nextNumber, store.nextNonFiscalNumber, store.nextPaymentNumber],
			editorNumber: store.editor.invoice.invoiceNumber
		})
	);
}

async function matchesFullReload(store: AppStore, api: ReturnType<typeof fakeServer>['api']) {
	const partial = lists(store);
	await store.reload();
	expect(partial).toEqual(lists(store));
	clearReads(api);
}

beforeEach(() => vi.mocked(goto).mockClear());

describe('what a catalog or client write refreshes', () => {
	it('a tax save refreshes only the taxes, and the store equals a full reload', async () => {
		const { store, api } = await setup();
		await store.saveTax(owner, { ...newTax(), name: 'IVA', rate: 16, isDefault: true });
		expect(reads(api)).toEqual(['listTaxes']);
		expect(store.taxes.map((tax) => tax.name)).toEqual(['IVA']);
		await matchesFullReload(store, api);
		await store.saveTax(owner, { ...newTax(), name: 'IGTF', rate: 3, isDefault: true });
		expect(reads(api)).toEqual(['listTaxes']);
		expect(store.taxes.filter((tax) => tax.isDefault).map((tax) => tax.name)).toEqual(['IGTF']);
		await matchesFullReload(store, api);
	});

	it('a tax delete refreshes the taxes, the withholdings and both invoice lists (their rows lose the tax), and nothing else', async () => {
		const { store, api, db } = await setup();
		const tax = await store.saveTax(owner, { ...newTax(), name: 'IVA', rate: 16 });
		await store.saveWithholding(owner, { ...newWithholding(), name: 'Ret', rate: 75, base: 'tax', baseTaxId: tax.id });
		db.invoices.push({ ...store.blankInvoice(), id: 1, invoiceNumber: '1', taxes: [{ id: 1, taxId: tax.id, key: 't1', name: 'IVA', rate: 16 }] });
		await store.reload();
		clearReads(api);
		await store.deleteTax(owner, tax.id as number);
		expect(reads(api)).toEqual(['listTaxes', 'listWithholdings', 'searchInvoices:issued', 'searchInvoices:received']);
		expect(store.taxUsage.get(tax.id as number) ?? 0).toBe(0);
		expect(store.withholdings[0].baseTaxId).toBeNull();
		await matchesFullReload(store, api);
	});

	it('a withholding save refreshes only the withholdings', async () => {
		const { store, api } = await setup();
		await store.saveWithholding(owner, { ...newWithholding(), name: 'Ret', rate: 75 });
		expect(reads(api)).toEqual(['listWithholdings']);
		await matchesFullReload(store, api);
	});

	it('a withholding delete refreshes the withholdings and both invoice lists, and nothing else', async () => {
		const { store, api } = await setup();
		const saved = await store.saveWithholding(owner, { ...newWithholding(), name: 'Ret', rate: 75 });
		clearReads(api);
		await store.deleteWithholding(owner, saved.id as number);
		expect(reads(api)).toEqual(['listWithholdings', 'searchInvoices:issued', 'searchInvoices:received']);
		expect(store.withholdings).toEqual([]);
		await matchesFullReload(store, api);
	});

	it('a client save refreshes only the clients', async () => {
		const { store, api } = await setup();
		const saved = await store.saveClient(owner, { ...newClient(), name: 'Acme', documentNumber: 'J-1' });
		expect(reads(api)).toEqual(['listClients']);
		clearReads(api);
		await store.saveClient(owner, { ...saved, name: 'Acme SA' });
		expect(reads(api)).toEqual(['listClients']);
		expect(store.clients[0].name).toBe('Acme SA');
		await matchesFullReload(store, api);
	});

	it('a client delete refreshes only the clients', async () => {
		const { store, api } = await setup();
		const saved = await store.saveClient(owner, { ...newClient(), name: 'Acme', documentNumber: 'J-1' });
		clearReads(api);
		store.askDeleteClient(saved.id as number, 'Acme');
		await store.resolveConfirm(true);
		expect(reads(api)).toEqual(['listClients']);
		expect(store.clients).toEqual([]);
		await matchesFullReload(store, api);
	});

	it('a failed write refreshes nothing', async () => {
		const { store, api } = await setup();
		api.createTax.mockRejectedValueOnce(new AppError({ kind: 'transport', detail: 'down' }));
		await expect(store.saveTax(owner, { ...newTax(), name: 'IVA' })).rejects.toBeInstanceOf(AppError);
		expect(reads(api)).toEqual([]);
	});

	it('a save on a store that has not finished loading falls back to the full load', async () => {
		const server = fakeServer();
		const store = new AppStore(server.api as never);
		store.user = user;
		store.account = owner;
		await store.saveTax(owner, { ...newTax(), name: 'IVA' });
		expect(reads(server.api)).toEqual([
			'listClients',
			'listTaxes',
			'listWithholdings',
			'nextInvoiceNumber:issued:false',
			'nextInvoiceNumber:issued:true',
			'nextInvoiceNumber:received:true',
			'searchInvoices:issued',
			'searchInvoices:received'
		]);
		expect(store.dataStatus).toBe('ready');
	});
});

describe('what an invoice write refreshes', () => {
	function fill(store: AppStore) {
		store.editor.invoice.clientId = 3;
		store.editor.items[0].description = 'Service';
		store.editor.items[0].quantity = 1;
		store.editor.items[0].unitPrice = 10;
	}

	it('creating an invoice refreshes its direction list and the sequence it advanced, once each', async () => {
		const { store, api } = await setup();
		fill(store);
		expect(await store.saveEditor()).toBe('saved');
		expect(reads(api)).toEqual(['nextInvoiceNumber:issued:true', 'searchInvoices:issued']);
		expect(store.invoices.map((invoice) => invoice.invoiceNumber)).toEqual(['1']);
		expect(store.nextNumber).toBe('2');
		await matchesFullReload(store, api);
	});

	it('a non-fiscal note advances only its own sequence', async () => {
		const { store, api } = await setup();
		fill(store);
		store.editor.invoice.fiscal = false;
		await store.saveEditor();
		expect(reads(api)).toEqual(['nextInvoiceNumber:issued:false', 'searchInvoices:issued']);
		await matchesFullReload(store, api);
	});

	it('a received note refreshes the received list and the payment sequence', async () => {
		const { store, api } = await setup();
		fill(store);
		store.editor = new EditorState({ ...store.blankInvoice('received'), supplierReference: 'F-1' });
		fill(store);
		await store.saveEditor();
		expect(reads(api)).toEqual(['nextInvoiceNumber:received:true', 'searchInvoices:received']);
		expect(store.receivedInvoices).toHaveLength(1);
		await matchesFullReload(store, api);
	});

	it('updating an invoice refreshes only its direction list (no number moves)', async () => {
		const { store, api, db } = await setup();
		db.invoices.push({ ...store.blankInvoice(), id: 5, invoiceNumber: '1', clientId: 3 });
		await store.reload();
		clearReads(api);
		store.editor = new EditorState(structuredClone(db.invoices[0]));
		store.editor.items[0].description = 'Changed';
		store.editor.items[0].quantity = 1;
		store.editor.items[0].unitPrice = 5;
		expect(await store.saveEditor()).toBe('saved');
		expect(reads(api)).toEqual(['searchInvoices:issued']);
		await matchesFullReload(store, api);
	});

	it('deleting an invoice refreshes its direction list and its sequence', async () => {
		const { store, api, db } = await setup();
		db.invoices.push({ ...store.blankInvoice(), id: 5, invoiceNumber: '1', clientId: 3 });
		await store.reload();
		clearReads(api);
		store.askDeleteInvoice(5, '1');
		store.confirmRequest!.textEntry!.value = '1';
		await store.resolveConfirm(true);
		expect(reads(api)).toEqual(['nextInvoiceNumber:issued:true', 'searchInvoices:issued']);
		expect(store.invoices).toEqual([]);
		await matchesFullReload(store, api);
	});
});

describe('the account load', () => {
	it('requests the invoice list of the current direction once when the filter is empty', async () => {
		const server = fakeServer();
		const store = new AppStore(server.api as never);
		store.user = user;
		store.account = owner;
		await store.reload();
		expect(reads(server.api).filter((name) => name.startsWith('searchInvoices'))).toEqual(['searchInvoices:issued', 'searchInvoices:received']);
		expect(store.invoicesLoaded).toBe(true);
		expect(store.invoiceResults).toEqual(store.invoices);
	});

	it('requests the history search besides the lists only when a filter narrows it', async () => {
		const server = fakeServer();
		const store = new AppStore(server.api as never);
		store.user = user;
		store.account = owner;
		store.invoiceFilter.invoiceNumber = '7';
		await store.reload();
		expect(reads(server.api).filter((name) => name.startsWith('searchInvoices'))).toEqual(['searchInvoices:issued', 'searchInvoices:issued', 'searchInvoices:received']);
	});
});

describe('the history search', () => {
	async function searching() {
		const tab = await setup();
		const gates: ReturnType<typeof deferred<Invoice[]>>[] = [];
		const signals: (AbortSignal | undefined)[] = [];
		tab.api.searchInvoices.mockImplementation(async (_a: number, _filter: InvoiceFilter, _direction = 'issued', signal?: AbortSignal) => {
			const gate = deferred<Invoice[]>();
			gates.push(gate);
			signals.push(signal);
			return gate.promise;
		});
		return { ...tab, gates, signals };
	}

	it('shows the answer of the latest search even when an older one answers last', async () => {
		const { store, gates } = await searching();
		const row = (number: string) => ({ ...store.blankInvoice(), id: Number(number), invoiceNumber: number });
		store.invoiceFilter.invoiceNumber = 'A';
		const first = store.searchInvoicesAnew();
		store.invoiceFilter.invoiceNumber = 'B';
		const second = store.searchInvoicesAnew();
		gates[1].resolve([row('2')]);
		await second;
		gates[0].resolve([row('1')]);
		await first;
		expect(store.invoiceResults.map((invoice) => invoice.invoiceNumber)).toEqual(['2']);
		expect(store.invoicesLoaded).toBe(true);
	});

	it('aborts a superseded search, and the abort raises no toast and no error', async () => {
		const { store, gates, signals } = await searching();
		store.invoiceFilter.invoiceNumber = 'A';
		const first = store.searchInvoicesAnew();
		store.invoiceFilter.invoiceNumber = 'B';
		const second = store.searchInvoicesAnew();
		expect(signals[0]?.aborted).toBe(true);
		expect(signals[1]?.aborted).toBe(false);
		// What the HTTP client does when its signal is aborted.
		gates[0].reject(new AppError({ kind: 'cancelled' }));
		await first;
		expect(store.toasts).toEqual([]);
		expect(store.invoiceFilterError).toBeNull();
		expect(store.dataStatus).toBe('ready');
		gates[1].resolve([]);
		await second;
		expect(store.invoicesLoaded).toBe(true);
		expect(store.toasts).toEqual([]);
	});

	it('an aborted search does not end the session', async () => {
		const { store, gates } = await searching();
		const pending = store.runInvoiceSearch();
		store.invoiceFilter.invoiceNumber = 'B';
		void store.runInvoiceSearch();
		gates[0].reject(new AppError({ kind: 'cancelled' }));
		await pending;
		expect(store.signedIn).toBe(true);
		await flush();
	});
});
