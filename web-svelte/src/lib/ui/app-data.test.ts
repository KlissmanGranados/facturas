import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { goto } from '$app/navigation';
import { AppError } from '#lib/application/errors';
import { newClient, newTax, newWithholding, total, type AccountAccess, type Client, type Invoice, type InvoicePageRequest, type InvoiceSort, type Tax, type User, type Withholding } from '#lib/domain';
import { AppStore } from './app.svelte';
import { EditorState } from './editor.svelte';
import { emptyDirection, emptySummary, pageOf } from './invoice-page.support';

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
		id: 100,
		/** The most ids a page answer carries (the server's is 500). */
		idsLimit: 500
	};
	const countOf = (matches: (invoice: Invoice) => boolean) => db.invoices.filter(matches).length;
	const nextOf = (direction: string, fiscal: boolean) => String((db.sequence[`${direction}:${direction === 'received' ? true : fiscal}`] ?? 0) + 1);
	const api = {
		setToken: vi.fn(),
		setLocale: vi.fn(),
		logout: vi.fn(async () => {}),
		listClients: vi.fn(async () => db.clients.map((client) => ({ ...structuredClone(client), invoiceCount: countOf((invoice) => invoice.clientId === client.id) }))),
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
		listTaxes: vi.fn(async () => db.taxes.map((tax) => ({ ...structuredClone(tax), invoiceCount: countOf((invoice) => invoice.taxes.some((line) => line.taxId === tax.id)) }))),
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
		listWithholdings: vi.fn(async () =>
			db.withholdings.map((item) => ({ ...structuredClone(item), invoiceCount: countOf((invoice) => invoice.withholdings.some((line) => line.withholdingId === item.id)) }))
		),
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
		listInvoicePage: vi.fn(async (_a: number, request: InvoicePageRequest, _signal?: AbortSignal) => {
			const matching = db.invoices.filter((item) => item.direction === request.direction && item.invoiceNumber.includes(request.filter.invoiceNumber));
			const [column, way] = request.sort.split('_');
			const key = (invoice: Invoice) => (column === 'date' ? invoice.date : column === 'number' ? invoice.invoiceNumber : column === 'client' ? invoice.clientId : total(invoice));
			const sign = way === 'asc' ? 1 : -1;
			// The browser's order: the sort key in the direction asked, then date and id, newest first, never reversed.
			const ordered = [...matching].sort((x, y) => (key(x) < key(y) ? -sign : key(x) > key(y) ? sign : 0) || y.date.localeCompare(x.date) || (y.id ?? 0) - (x.id ?? 0));
			const ids = ordered.flatMap((invoice) => (invoice.id === null ? [] : [invoice.id]));
			const from = (request.page - 1) * request.pageSize;
			return structuredClone(
				pageOf(ordered.slice(from, from + request.pageSize), {
					page: request.page,
					pageSize: request.pageSize,
					count: matching.length,
					ids: ids.slice(0, db.idsLimit),
					idsLimit: db.idsLimit,
					idsTruncated: ids.length > db.idsLimit,
					totals: { converted: matching.length * 10, others: [] }
				})
			);
		}),
		getInvoiceSummary: vi.fn(async (_a: number, currency: string, today: string, _signal?: AbortSignal) => {
			const newest = (list: Invoice[]) => [...list].sort((x, y) => y.date.localeCompare(x.date) || (y.id ?? 0) - (x.id ?? 0)).slice(0, 6);
			const issued = db.invoices.filter((invoice) => invoice.direction === 'issued');
			const received = db.invoices.filter((invoice) => invoice.direction === 'received');
			const figures = (list: Invoice[]) => ({
				...emptyDirection(),
				count: list.length,
				pending: { converted: list.filter((invoice) => invoice.status === 'PENDIENTE').length * 10, others: [] },
				recent: structuredClone(newest(list))
			});
			return emptySummary({ displayCurrency: currency, today, issued: figures(issued), received: figures(received), recent: structuredClone(newest(db.invoices)) });
		}),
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

const READS = ['listClients', 'listTaxes', 'listWithholdings', 'listInvoicePage', 'getInvoiceSummary', 'nextInvoiceNumber'] as const;

/** The reads made since `start`, as `name`, `name:direction:pN:sort[:filter]` for a page or `name:direction[:fiscal]`, sorted. */
function reads(api: ReturnType<typeof fakeServer>['api']): string[] {
	const out: string[] = [];
	for (const name of READS) {
		for (const call of api[name].mock.calls as unknown[][]) {
			if (name === 'listInvoicePage') {
				const request = call[1] as InvoicePageRequest;
				const filter = request.filter.invoiceNumber ? `:number=${request.filter.invoiceNumber}` : '';
				out.push(`${name}:${request.direction}:p${request.page}:${request.sort}${filter}`);
			} else if (name === 'nextInvoiceNumber') out.push(`${name}:${call[2] ?? 'issued'}:${call[1] ?? true}`);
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

/** The same with the invoice list on screen (as its view does), its first page read. */
async function setupWithList(invoices: Invoice[] = []) {
	const server = fakeServer();
	server.db.invoices.push(...invoices);
	const store = new AppStore(server.api as never);
	store.user = user;
	store.account = owner;
	await store.enterList('issued');
	await store.reload();
	expect(store.dataStatus).toBe('ready');
	expect(store.invoicesLoaded).toBe(true);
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
			summary: store.summary && { issued: { ...store.summary.issued, recent: store.summary.issued.recent.map((invoice) => invoice.id) }, received: { ...store.summary.received, recent: store.summary.received.recent.map((invoice) => invoice.id) } },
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

const note = (store: AppStore, fields: Partial<Invoice>): Invoice => ({ ...store.blankInvoice(), clientId: 3, ...fields });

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

	it('a tax delete refreshes the taxes and the withholdings, and nothing else (no invoice list is read)', async () => {
		const { store, api, db } = await setup();
		const tax = await store.saveTax(owner, { ...newTax(), name: 'IVA', rate: 16 });
		await store.saveWithholding(owner, { ...newWithholding(), name: 'Ret', rate: 75, base: 'tax', baseTaxId: tax.id });
		db.invoices.push({ ...store.blankInvoice(), id: 1, invoiceNumber: '1', taxes: [{ id: 1, taxId: tax.id, key: 't1', name: 'IVA', rate: 16 }] });
		await store.reload();
		expect(store.taxUsage.get(tax.id as number)).toBe(1);
		clearReads(api);
		await store.deleteTax(owner, tax.id as number);
		expect(reads(api)).toEqual(['listTaxes', 'listWithholdings']);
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

	it('a withholding delete refreshes only the withholdings', async () => {
		const { store, api } = await setup();
		const saved = await store.saveWithholding(owner, { ...newWithholding(), name: 'Ret', rate: 75 });
		clearReads(api);
		await store.deleteWithholding(owner, saved.id as number);
		expect(reads(api)).toEqual(['listWithholdings']);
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

	it('a save on a store that has not finished loading falls back to the full load: no invoice list, one summary', async () => {
		const server = fakeServer();
		const store = new AppStore(server.api as never);
		store.user = user;
		store.account = owner;
		await store.saveTax(owner, { ...newTax(), name: 'IVA' });
		expect(reads(server.api)).toEqual([
			'getInvoiceSummary',
			'listClients',
			'listTaxes',
			'listWithholdings',
			'nextInvoiceNumber:issued:false',
			'nextInvoiceNumber:issued:true',
			'nextInvoiceNumber:received:true'
		]);
		expect(store.dataStatus).toBe('ready');
	});
});

describe('the usage counts', () => {
	it('come from the server: the clients, taxes and withholdings answers carry them, and no invoice list is read', async () => {
		const { store, api, db } = await setup();
		const client = await store.saveClient(owner, { ...newClient(), name: 'Acme', documentNumber: 'J-1' });
		const tax = await store.saveTax(owner, { ...newTax(), name: 'IVA', rate: 16 });
		const withholding = await store.saveWithholding(owner, { ...newWithholding(), name: 'Ret', rate: 5 });
		db.invoices.push(
			note(store, { id: 1, invoiceNumber: '1', clientId: client.id as number, taxes: [{ id: 1, taxId: tax.id, key: 't1', name: 'IVA', rate: 16 }], withholdings: [{ id: 1, withholdingId: withholding.id, name: 'Ret', rate: 5, base: 'subtotal' }] }),
			note(store, { id: 2, invoiceNumber: '2', clientId: client.id as number, direction: 'received' })
		);
		await store.reload();
		expect(store.invoiceCounts.get(client.id as number)).toBe(2);
		expect(store.taxUsage.get(tax.id as number)).toBe(1);
		expect(store.withholdingUsage.get(withholding.id as number)).toBe(1);
		expect(reads(api).filter((name) => name.startsWith('listInvoicePage'))).toEqual([]);
	});
});

describe('what an invoice write refreshes', () => {
	function fill(store: AppStore) {
		store.editor.invoice.clientId = 3;
		store.editor.items[0].description = 'Service';
		store.editor.items[0].quantity = 1;
		store.editor.items[0].unitPrice = 10;
	}
	const AFTER_WRITE = ['getInvoiceSummary', 'listClients', 'listTaxes', 'listWithholdings'];

	it('creating an invoice reads the summary, the usage counts, the sequence it advanced and the page of its list, once each', async () => {
		const { store, api } = await setupWithList();
		fill(store);
		expect(await store.saveEditor()).toBe('saved');
		expect(reads(api)).toEqual([...AFTER_WRITE, 'listInvoicePage:issued:p1:date_desc', 'nextInvoiceNumber:issued:true'].sort());
		expect(store.invoiceResults.map((invoice) => invoice.invoiceNumber)).toEqual(['1']);
		expect(store.invoiceCount).toBe(1);
		expect(store.summary?.issued.count).toBe(1);
		expect(store.nextNumber).toBe('2');
		await matchesFullReload(store, api);
	});

	it('with the list off screen a write reads no page, and the next visit reads it once', async () => {
		const { store, api } = await setupWithList();
		store.leaveList();
		fill(store);
		await store.saveEditor();
		expect(reads(api).filter((name) => name.startsWith('listInvoicePage'))).toEqual([]);
		clearReads(api);
		await store.enterList('issued');
		expect(reads(api)).toEqual(['listInvoicePage:issued:p1:date_desc']);
		expect(store.invoiceResults).toHaveLength(1);
		clearReads(api);
		await store.enterList('issued');
		expect(reads(api)).toEqual([]);
	});

	it('a non-fiscal note advances only its own sequence', async () => {
		const { store, api } = await setupWithList();
		fill(store);
		store.editor.invoice.fiscal = false;
		await store.saveEditor();
		expect(reads(api)).toEqual([...AFTER_WRITE, 'listInvoicePage:issued:p1:date_desc', 'nextInvoiceNumber:issued:false'].sort());
		await matchesFullReload(store, api);
	});

	it('a received note leaves the issued page alone and advances the payment sequence', async () => {
		const { store, api } = await setupWithList();
		store.editor = new EditorState({ ...store.blankInvoice('received'), supplierReference: 'F-1' });
		fill(store);
		await store.saveEditor();
		expect(reads(api)).toEqual([...AFTER_WRITE, 'nextInvoiceNumber:received:true'].sort());
		expect(store.summary?.received.count).toBe(1);
		await matchesFullReload(store, api);
	});

	it('updating an invoice reads the summary, the usage counts and its page (no number moves)', async () => {
		const { store, api, db } = await setupWithList();
		db.invoices.push(note(store, { id: 5, invoiceNumber: '1' }));
		await store.reload();
		clearReads(api);
		store.editor = new EditorState(structuredClone(db.invoices[0]));
		store.editor.items[0].description = 'Changed';
		store.editor.items[0].quantity = 1;
		store.editor.items[0].unitPrice = 5;
		expect(await store.saveEditor()).toBe('saved');
		expect(reads(api)).toEqual([...AFTER_WRITE, 'listInvoicePage:issued:p1:date_desc'].sort());
		await matchesFullReload(store, api);
	});

	it('deleting an invoice reads the summary, the usage counts, its sequence and its page', async () => {
		const { store, api, db } = await setupWithList([]);
		db.invoices.push(note(store, { id: 5, invoiceNumber: '1' }));
		await store.loadInvoicePage();
		clearReads(api);
		store.askDeleteInvoice(5, '1');
		store.confirmRequest!.textEntry!.value = '1';
		await store.resolveConfirm(true);
		expect(reads(api)).toEqual([...AFTER_WRITE, 'listInvoicePage:issued:p1:date_desc', 'nextInvoiceNumber:issued:true'].sort());
		expect(store.invoiceResults).toEqual([]);
		await matchesFullReload(store, api);
	});

	it('deleting the only note of the last page shows the last page that still exists', async () => {
		const { store, api, db } = await setupWithList();
		for (let n = 1; n <= 26; n++) db.invoices.push(note(store, { id: n, invoiceNumber: String(n).padStart(2, '0'), date: `2026-01-${String(n).padStart(2, '0')}` }));
		await store.loadInvoicePage();
		await store.goToInvoicePage(1);
		expect(store.invoiceResults).toHaveLength(1);
		clearReads(api);
		store.askDeleteInvoice(1, '01');
		store.confirmRequest!.textEntry!.value = '01';
		await store.resolveConfirm(true);
		expect(store.invoicePage).toBe(0);
		expect(store.invoiceCount).toBe(25);
		expect(store.invoiceResults).toHaveLength(25);
		expect(reads(api).filter((name) => name.startsWith('listInvoicePage'))).toEqual(['listInvoicePage:issued:p1:date_desc', 'listInvoicePage:issued:p2:date_desc']);
	});
});

describe('the account load', () => {
	it('on the dashboard reads the summary once and no invoice list at all', async () => {
		const server = fakeServer();
		const store = new AppStore(server.api as never);
		store.user = user;
		store.account = owner;
		await store.reload();
		expect(reads(server.api).filter((name) => name.startsWith('listInvoicePage'))).toEqual([]);
		expect(reads(server.api).filter((name) => name === 'getInvoiceSummary')).toHaveLength(1);
		expect(store.invoicesLoaded).toBe(false);
	});

	it('with the list on screen also reads its first page, once', async () => {
		const server = fakeServer();
		const store = new AppStore(server.api as never);
		store.user = user;
		store.account = owner;
		const entering = store.enterList('issued');
		await store.reload();
		await entering;
		expect(reads(server.api).filter((name) => name.startsWith('listInvoicePage'))).toEqual(['listInvoicePage:issued:p1:date_desc']);
		expect(store.invoicesLoaded).toBe(true);
	});

	it('a list opened before the account is known reads its page when the account loads', async () => {
		const server = fakeServer();
		const store = new AppStore(server.api as never);
		store.user = user;
		await store.enterList('issued');
		expect(server.api.listInvoicePage).not.toHaveBeenCalled();
		store.account = owner;
		await store.reload();
		expect(reads(server.api).filter((name) => name.startsWith('listInvoicePage'))).toEqual(['listInvoicePage:issued:p1:date_desc']);
	});
});

describe('the pages of a list', () => {
	function rows(store: AppStore, count: number, fields: (n: number) => Partial<Invoice> = () => ({})) {
		return Array.from({ length: count }, (_, index) => {
			const n = index + 1;
			return note(store, {
				id: n,
				invoiceNumber: `F-${String(n).padStart(3, '0')}`,
				date: `2026-02-${String((n % 27) + 1).padStart(2, '0')}`,
				items: [{ id: null, invoiceId: null, description: 'x', quantity: 1, unitPrice: n }],
				...fields(n)
			});
		});
	}

	async function listing(count: number, fields?: (n: number) => Partial<Invoice>) {
		const tab = await setupWithList();
		tab.db.invoices.push(...rows(tab.store, count, fields));
		await tab.store.loadInvoicePage();
		clearReads(tab.api);
		return tab;
	}

	it('opening the list reads page 1 of its direction in the default order, with 25 rows', async () => {
		const server = fakeServer();
		const store = new AppStore(server.api as never);
		store.user = user;
		store.account = owner;
		server.db.invoices.push(...rows(store, 60));
		await store.enterList('issued');
		expect(reads(server.api)).toEqual(['listInvoicePage:issued:p1:date_desc']);
		expect(store.invoiceResults).toHaveLength(25);
		expect(store.invoiceCount).toBe(60);
	});

	it('the header is the server count and totals, not computed from the rows on screen', async () => {
		const { store } = await listing(60);
		expect(store.invoiceResults).toHaveLength(25);
		expect(store.invoiceCount).toBe(60);
		expect(store.invoiceTotals).toEqual({ converted: 600, others: [] });
	});

	it('changing the page reads that page, with the same filters and order', async () => {
		const { store, api } = await listing(60);
		await store.goToInvoicePage(2);
		expect(reads(api)).toEqual(['listInvoicePage:issued:p3:date_desc']);
		expect(store.invoicePage).toBe(2);
		expect(store.invoiceResults).toHaveLength(10);
	});

	it('changing the filter goes back to page 1 and starts the selection over', async () => {
		const { store, api } = await listing(60);
		await store.goToInvoicePage(1);
		store.invoiceSelection.toggleAll();
		clearReads(api);
		store.invoiceFilter.invoiceNumber = '00';
		await store.searchInvoicesAnew();
		expect(reads(api)).toEqual(['listInvoicePage:issued:p1:date_desc:number=00']);
		expect(store.invoicePage).toBe(0);
		expect(store.invoiceSelection.count).toBe(0);
	});

	it('changing the order goes back to page 1, sends the order and keeps the selection and the filters', async () => {
		const { store, api } = await listing(60);
		store.invoiceFilter.invoiceNumber = 'F-';
		await store.searchInvoicesAnew();
		await store.goToInvoicePage(2);
		store.invoiceSelection.toggleAll();
		clearReads(api);
		await store.sortInvoices({ id: 'total', direction: 'desc' });
		expect(reads(api)).toEqual(['listInvoicePage:issued:p1:total_desc:number=F-']);
		expect(store.invoicePage).toBe(0);
		expect(store.invoiceFilter.invoiceNumber).toBe('F-');
		expect(store.invoiceSelection.count).toBe(60);
		expect(store.invoiceResults[0].invoiceNumber).toBe('F-060');
		await store.sortInvoices(null);
		expect(reads(api)).toContain('listInvoicePage:issued:p1:date_desc:number=F-');
	});

	it('ties are broken newest first whichever way the column is sorted', async () => {
		const { store } = await listing(4, (n) => ({ clientId: 3, date: `2026-03-0${n}` }));
		await store.sortInvoices({ id: 'client', direction: 'asc' });
		expect(store.invoiceResults.map((invoice) => invoice.id)).toEqual([4, 3, 2, 1]);
		await store.sortInvoices({ id: 'client', direction: 'desc' });
		expect(store.invoiceResults.map((invoice) => invoice.id)).toEqual([4, 3, 2, 1]);
	});

	describe('superseding and stale answers', () => {
		async function gated() {
			const tab = await listing(60);
			const gates: ReturnType<typeof deferred<ReturnType<typeof pageOf>>>[] = [];
			const signals: (AbortSignal | undefined)[] = [];
			tab.api.listInvoicePage.mockImplementation(async (_a: number, _request: InvoicePageRequest, signal?: AbortSignal) => {
				const gate = deferred<ReturnType<typeof pageOf>>();
				gates.push(gate);
				signals.push(signal);
				return gate.promise;
			});
			return { ...tab, gates, signals };
		}
		const answer = (store: AppStore, number: string) => pageOf([note(store, { id: Number(number), invoiceNumber: number })], { count: 60 });

		it('cancels the page request a newer one replaces, and a late answer does not overwrite the newer one', async () => {
			const { store, gates, signals } = await gated();
			const first = store.goToInvoicePage(1);
			const second = store.goToInvoicePage(2);
			expect(signals[0]?.aborted).toBe(true);
			expect(signals[1]?.aborted).toBe(false);
			gates[1].resolve(answer(store, '2'));
			await second;
			gates[0].resolve(answer(store, '1'));
			await first;
			expect(store.invoiceResults.map((invoice) => invoice.invoiceNumber)).toEqual(['2']);
			expect(store.invoicePage).toBe(2);
		});

		it('the abort raises no toast, no error and does not end the session', async () => {
			const { store, gates } = await gated();
			const first = store.goToInvoicePage(1);
			const second = store.goToInvoicePage(2);
			gates[0].reject(new AppError({ kind: 'cancelled' }));
			await first;
			expect(store.toasts).toEqual([]);
			expect(store.invoiceFilterError).toBeNull();
			expect(store.signedIn).toBe(true);
			gates[1].resolve(answer(store, '2'));
			await second;
			expect(store.toasts).toEqual([]);
		});

		it('an answer that arrives after the account changed is dropped', async () => {
			const { store, gates } = await gated();
			const pending = store.goToInvoicePage(1);
			store.account = { owner: { id: 2, username: 'bea', displayName: 'Bea' }, permission: 'owner' };
			const before = store.invoiceResults;
			gates[0].resolve(answer(store, '9'));
			await pending;
			expect(store.invoiceResults).toBe(before);
		});

		it('an answer that arrives after the direction changed is dropped', async () => {
			const { store, gates } = await gated();
			const pending = store.goToInvoicePage(1);
			const switching = store.enterList('received');
			gates[0].resolve(answer(store, '9'));
			await pending;
			gates[1].resolve(pageOf([]));
			await switching;
			expect(store.invoiceResults).toEqual([]);
			expect(store.listDirection).toBe('received');
		});

		it('a failed read keeps the page on screen, shows the error and puts the controls back', async () => {
			const { store, api } = await listing(60);
			api.listInvoicePage.mockRejectedValueOnce(new AppError({ kind: 'unexpected_response', status: 500 }));
			const shown = store.invoiceResults;
			await store.goToInvoicePage(2);
			expect(store.invoiceResults).toBe(shown);
			expect(store.invoicePage).toBe(0);
			expect(store.invoiceFilterError).not.toBeNull();
			await store.sortInvoices({ id: 'number', direction: 'asc' });
			await store.goToInvoicePage(0);
		});
	});

	describe('selection', () => {
		it('select all takes the ids of the whole filtered set, and the selection survives a page change', async () => {
			const { store } = await listing(60);
			store.invoiceSelection.toggleAll();
			expect(store.invoiceSelection.count).toBe(60);
			await store.goToInvoicePage(1);
			expect(store.invoiceSelection.count).toBe(60);
			expect(store.invoiceSelection.ids()).toHaveLength(60);
			expect(store.invoiceSelection.isSelected(60)).toBe(true);
		});

		it('when the server cut the ids, select all covers only them and the store says so', async () => {
			const { store, db } = await listing(60);
			db.idsLimit = 40;
			await store.loadInvoicePage();
			expect(store.invoiceIdsTruncated).toBe(true);
			expect(store.invoiceIdsLimit).toBe(40);
			expect(store.invoiceCount).toBe(60);
			store.invoiceSelection.toggleAll();
			expect(store.invoiceSelection.count).toBe(40);
		});

		it('a row outside the capped ids can be ticked and stays ticked across two page changes', async () => {
			const { store, db } = await listing(60);
			db.idsLimit = 40;
			await store.loadInvoicePage();
			// Page 3 holds notes 1..10 (newest first), which are past the 40 ids the server sent.
			await store.goToInvoicePage(2);
			const outside = store.invoiceResults[0].id as number;
			expect(store.invoiceIdsTruncated).toBe(true);
			store.invoiceSelection.toggle(outside);
			expect(store.invoiceSelection.isSelected(outside)).toBe(true);
			await store.goToInvoicePage(1);
			await store.goToInvoicePage(0);
			expect(store.invoiceSelection.isSelected(outside)).toBe(true);
			store.invoiceSelection.toggle(outside);
			expect(store.invoiceSelection.isSelected(outside)).toBe(false);
		});

		it('without a cap a selected note that is no longer in the ids is dropped', async () => {
			const { store, db } = await listing(30);
			store.invoiceSelection.toggle(5);
			db.invoices = db.invoices.filter((invoice) => invoice.id !== 5);
			await store.loadInvoicePage();
			expect(store.invoiceSelection.isSelected(5)).toBe(false);
		});

		it('select all on a capped list is the ids the server sent, and a deleted note leaves a capped selection', async () => {
			const { store, db } = await listing(60);
			db.idsLimit = 40;
			await store.loadInvoicePage();
			store.invoiceSelection.toggleAll();
			expect(store.invoiceSelection.ids()).toHaveLength(40);
			const sent = store.invoiceSelection.ids();
			expect(sent).toEqual(db.invoices.map((invoice) => invoice).sort((x, y) => y.date.localeCompare(x.date) || (y.id ?? 0) - (x.id ?? 0)).slice(0, 40).map((invoice) => invoice.id));
			await store.goToInvoicePage(2);
			const outside = store.invoiceResults[0].id as number;
			store.invoiceSelection.toggle(outside);
			store.askDeleteInvoice(outside, store.invoiceResults[0].invoiceNumber);
			store.confirmRequest!.textEntry!.value = store.invoiceResults[0].invoiceNumber;
			await store.resolveConfirm(true);
			expect(store.invoiceSelection.isSelected(outside)).toBe(false);
		});

		it('exporting the selection sends the ids of every page', async () => {
			const { store } = await listing(60);
			const request = vi.spyOn(store.exportService, 'request').mockResolvedValue({ id: 1 } as never);
			store.invoiceSelection.toggleAll();
			await store.exportSelectedInvoices();
			expect(request.mock.calls[0][1]).toHaveLength(60);
		});
	});
});

describe('the dashboard summary', () => {
	afterEach(() => vi.useRealTimers());

	it('is asked for with the date of the browser and the currency of the settings', async () => {
		vi.useFakeTimers({ toFake: ['Date'] });
		vi.setSystemTime(new Date(2026, 11, 12, 10));
		const { store, api } = await setup();
		store.settings.currencyCode = 'EUR';
		await store.refresh(['summary']);
		expect(api.getInvoiceSummary.mock.calls[0].slice(0, 3)).toEqual([1, 'EUR', '2026-12-12']);
		expect(store.summary?.displayCurrency).toBe('EUR');
	});

	it('every figure on screen is the one the server sent', async () => {
		const { store, api, db } = await setup();
		db.invoices.push(note(store, { id: 1, invoiceNumber: '1' }), note(store, { id: 2, invoiceNumber: '2', direction: 'received' }));
		await store.refresh(['summary']);
		expect(store.summary?.issued.count).toBe(1);
		expect(store.summary?.received.count).toBe(1);
		expect(store.summary?.recent).toHaveLength(2);
		expect(reads(api)).toEqual(['getInvoiceSummary']);
	});

	it('is read again when the day changes, and not while it has not', async () => {
		vi.useFakeTimers({ toFake: ['Date'] });
		vi.setSystemTime(new Date(2026, 11, 12, 23, 59));
		const { store, api } = await setup();
		await store.refreshSummaryIfStale();
		expect(reads(api)).toEqual([]);
		vi.setSystemTime(new Date(2026, 11, 13, 0, 1));
		await store.refreshSummaryIfStale();
		expect(reads(api)).toEqual(['getInvoiceSummary']);
		expect(api.getInvoiceSummary.mock.calls[0][2]).toBe('2026-12-13');
	});

	it('is read again when the settings currency changes', async () => {
		const { store, api } = await setup();
		store.settings.currencyCode = 'USD';
		await store.refresh(['summary']);
		clearReads(api);
		const saved = { ...structuredClone({ ...store.settings }), currencyCode: 'EUR' };
		vi.spyOn(store.settingsService, 'save').mockResolvedValue(saved);
		await store.saveSettings(owner, saved);
		await flush();
		expect(reads(api)).toEqual(['getInvoiceSummary']);
		expect(api.getInvoiceSummary.mock.calls[0][1]).toBe('EUR');
	});
});

describe('a summary left on screen overnight', () => {
	afterEach(() => vi.useRealTimers());

	it('is read once for the new day when the dashboard opens, and again for a currency changed meanwhile', async () => {
		vi.useFakeTimers({ toFake: ['Date'] });
		vi.setSystemTime(new Date(2026, 4, 31, 23, 0));
		const { store, api } = await setup();
		vi.setSystemTime(new Date(2026, 5, 1, 12, 0));
		// What the dashboard does when it mounts.
		await store.refreshSummaryIfStale();
		expect(reads(api)).toEqual(['getInvoiceSummary']);
		expect(api.getInvoiceSummary.mock.calls[0][2]).toBe('2026-06-01');
		clearReads(api);
		await store.refreshSummaryIfStale();
		expect(reads(api)).toEqual([]);
		store.settings.currencyCode = 'EUR';
		await store.refreshSummaryIfStale();
		expect(api.getInvoiceSummary.mock.calls[0].slice(1, 3)).toEqual(['EUR', '2026-06-01']);
	});
});

describe('the first page of a list that fails', () => {
	it('is an error state the retry reads again, not an empty list', async () => {
		const server = fakeServer();
		const store = new AppStore(server.api as never);
		store.user = user;
		store.account = owner;
		await store.reload();
		server.api.listInvoicePage.mockRejectedValueOnce(new AppError({ kind: 'unexpected_response', status: 500 }));
		await store.enterList('issued');
		expect(store.invoicePageFailed).toBe(true);
		expect(store.invoiceFilterError).not.toBeNull();
		server.api.listInvoicePage.mockClear();
		await store.loadInvoicePage();
		expect(server.api.listInvoicePage).toHaveBeenCalledTimes(1);
		expect(store.invoicePageFailed).toBe(false);
		expect(store.invoicesLoaded).toBe(true);
	});

	it('leaving and coming back reads the page again while it is still failed', async () => {
		const server = fakeServer();
		const store = new AppStore(server.api as never);
		store.user = user;
		store.account = owner;
		await store.reload();
		server.api.listInvoicePage.mockRejectedValueOnce(new AppError({ kind: 'unexpected_response', status: 500 }));
		await store.enterList('issued');
		store.leaveList();
		await store.enterList('issued');
		expect(store.invoicePageFailed).toBe(false);
	});

	it('a failed refresh of a page that was read keeps it and is not the error state', async () => {
		const { store, api } = await setupWithList();
		api.listInvoicePage.mockRejectedValueOnce(new AppError({ kind: 'unexpected_response', status: 500 }));
		await store.loadInvoicePage();
		expect(store.invoicePageFailed).toBe(false);
	});
});

describe('a write while a page read is in flight and the list is off screen', () => {
	it('still leaves the page to be read on the next visit', async () => {
		const { store, api } = await setupWithList();
		const gate = deferred<ReturnType<typeof pageOf>>();
		api.listInvoicePage.mockImplementationOnce(async () => gate.promise);
		const inFlight = store.loadInvoicePage();
		store.leaveList();
		store.editor.invoice.clientId = 3;
		store.editor.items[0].description = 'Service';
		store.editor.items[0].quantity = 1;
		store.editor.items[0].unitPrice = 10;
		await store.saveEditor();
		gate.resolve(pageOf([]));
		await inFlight;
		clearReads(api);
		await store.enterList('issued');
		expect(reads(api)).toEqual(['listInvoicePage:issued:p1:date_desc']);
		expect(store.invoiceResults).toHaveLength(1);
	});
});

describe('a status or an email change', () => {
	async function withNote() {
		const tab = await setupWithList([]);
		const first = note(tab.store, { id: 5, invoiceNumber: '1', status: 'PENDIENTE' });
		tab.db.invoices.push(first);
		await tab.store.loadInvoicePage();
		await tab.store.refresh(['summary']);
		await tab.store.openDetail(5);
		(tab.api as Record<string, unknown>).updateInvoiceStatus = vi.fn(async (_a: number, id: number, status: Invoice['status']) => {
			tab.db.invoices = tab.db.invoices.map((item) => (item.id === id ? { ...item, status } : item));
			return structuredClone(tab.db.invoices.find((item) => item.id === id)!);
		}) as never;
		clearReads(tab.api);
		return tab;
	}

	it('patches the page, the open detail and the recent notes, and reads only the summary', async () => {
		const { store, api } = await withNote();
		await store.setInvoiceStatus(5, 'PAGADA');
		expect(store.invoiceResults[0].status).toBe('PAGADA');
		expect(store.detail?.invoice.status).toBe('PAGADA');
		expect(store.summary?.recent[0].status).toBe('PAGADA');
		expect(store.summary?.issued.recent[0].status).toBe('PAGADA');
		expect(store.summary?.issued.pending.converted).toBe(0);
		expect(reads(api)).toEqual(['getInvoiceSummary']);
	});

	it('an email sent patches the same copies and reads nothing', async () => {
		const { store, api } = await withNote();
		const email = { ...store.invoiceResults[0].email, sentAt: '2026-12-12T10:00:00Z', sentTo: 'a@b.c' };
		(store as unknown as { applyInvoiceEmail(id: number, value: typeof email): void }).applyInvoiceEmail(5, email);
		expect(store.invoiceResults[0].email.sentTo).toBe('a@b.c');
		expect(store.detail?.invoice.email.sentTo).toBe('a@b.c');
		expect(store.summary?.recent[0].email.sentTo).toBe('a@b.c');
		expect(reads(api)).toEqual([]);
	});

	it('a reconciliation link that marked the note paid patches it and reads the summary', async () => {
		const { store, api, db } = await withNote();
		db.invoices[0].status = 'PAGADA';
		await store.refreshInvoiceStatus(5);
		expect(store.invoiceResults[0].status).toBe('PAGADA');
		expect(reads(api)).toEqual(['getInvoiceSummary']);
	});
});

describe('exporting every note from the dashboard', () => {
	it('sends the ids of an unfiltered first page', async () => {
		const { store, db } = await setup();
		db.invoices.push(note(store, { id: 1, invoiceNumber: '1' }), note(store, { id: 2, invoiceNumber: '2' }));
		store.invoiceFilter.invoiceNumber = '1';
		const request = vi.spyOn(store.exportService, 'request').mockResolvedValue({ id: 1 } as never);
		await store.exportAllInvoices('issued', 'all');
		expect(request.mock.calls[0][1]).toEqual([2, 1]);
	});

	it('refuses to export a set the server cut at its limit, with the notice the list shows', async () => {
		const { store, db } = await setup();
		db.invoices.push(note(store, { id: 1, invoiceNumber: '1' }), note(store, { id: 2, invoiceNumber: '2' }));
		db.idsLimit = 1;
		const request = vi.spyOn(store.exportService, 'request').mockResolvedValue({ id: 1 } as never);
		await store.exportAllInvoices('issued', 'all');
		expect(request).not.toHaveBeenCalled();
		expect(store.toasts.filter((toast) => toast.error)).toHaveLength(1);
		expect(store.toasts[0].text).toContain('1');
	});
});
