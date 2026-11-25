import { describe, expect, it } from 'vitest';
import { emptyMovementFilter } from '#lib/domain';
import { HttpApi } from './api';

interface Call {
	url: string;
	method: string;
	body: unknown;
}

function fakeServer(status: number, body: unknown) {
	const calls: Call[] = [];
	const fetcher = (async (input: RequestInfo | URL, init?: RequestInit) => {
		calls.push({
			url: String(input),
			method: init?.method ?? 'GET',
			body: typeof init?.body === 'string' ? JSON.parse(init.body) : init?.body
		});
		return new Response(status === 204 ? null : JSON.stringify(body), { status });
	}) as typeof fetch;
	return { calls, api: new HttpApi('http://h', fetcher) };
}

const BASE = 'http://h/api/v1/accounts/2';

const movementDto = {
	id: 7,
	bank_account_id: 1,
	import_id: 3,
	booked_on: '2026-11-05',
	reference: '0012345',
	description: 'TRANSFERENCIA',
	amount: -92.5,
	amount_cents: -9250,
	direction: 'debit',
	balance: 1,
	balance_cents: 100,
	bank_tx_code: null,
	line_no: 4,
	reconciliation_status: 'MATCHED',
	linked_invoice_id: 11
};

const movement = {
	id: 7,
	bankAccountId: 1,
	importId: 3,
	bookedOn: '2026-11-05',
	reference: '0012345',
	description: 'TRANSFERENCIA',
	amount: -92.5,
	amountCents: -9250,
	direction: 'debit',
	reconciliationStatus: 'MATCHED',
	linkedInvoiceId: 11
};

describe('HttpApi bank accounts', () => {
	it('lists, creates, updates and deletes accounts', async () => {
		const dto = { id: 1, bank_code: '0134', bank_name: 'Banesco', alias: 'Main', account_mask: '0134****1', currency_code: 'VES' };
		const list = fakeServer(200, [dto]);
		expect(await list.api.listBankAccounts(2)).toEqual([
			{ id: 1, bankCode: '0134', bankName: 'Banesco', alias: 'Main', accountMask: '0134****1', currencyCode: 'VES' }
		]);
		expect(list.calls[0].url).toBe(`${BASE}/bank-accounts`);

		const input = { id: null, bankCode: '0134', bankName: null, alias: ' Main ', accountMask: '', currencyCode: 'ves' };
		const create = fakeServer(201, dto);
		await create.api.createBankAccount(2, input);
		expect(create.calls[0]).toMatchObject({ method: 'POST', url: `${BASE}/bank-accounts` });
		expect(create.calls[0].body).toEqual({ bank_code: '0134', alias: 'Main', account_mask: '', currency_code: 'VES' });

		const update = fakeServer(200, dto);
		await update.api.updateBankAccount(2, { ...input, id: 1 });
		expect(update.calls[0]).toMatchObject({ method: 'PUT', url: `${BASE}/bank-accounts/1` });

		const del = fakeServer(204, '');
		await del.api.deleteBankAccount(2, 1);
		expect(del.calls[0]).toMatchObject({ method: 'DELETE', url: `${BASE}/bank-accounts/1` });
	});
});

describe('HttpApi statements', () => {
	const file = new File(['data'], 'mov.txt', { type: 'text/plain' });
	const previewDto = {
		dry_run: true,
		format: 'BANESCO_TXT',
		period_from: '2026-11-01',
		period_to: '2026-11-30',
		rows_total: 2,
		rows_new: 1,
		rows_duplicated: 1,
		total_credits: 10,
		total_debits: -5,
		rows: [
			{
				line_no: 1,
				booked_on: '2026-11-01',
				reference: '1',
				description: 'd',
				amount: 10,
				amount_cents: 1000,
				direction: 'credit',
				is_duplicate: true
			}
		]
	};

	it('previews with dry_run and the multipart file field', async () => {
		const { calls, api } = fakeServer(200, previewDto);
		const preview = await api.previewStatement(2, 1, file);
		expect(calls[0].method).toBe('POST');
		expect(calls[0].url).toBe(`${BASE}/bank-accounts/1/statements?dry_run=true`);
		const form = calls[0].body as FormData;
		expect((form.get('file') as File).name).toBe('mov.txt');
		expect(preview).toMatchObject({ format: 'BANESCO_TXT', rowsNew: 1, rowsDuplicated: 1, totalCredits: 10, totalDebits: -5 });
		expect(preview.rows[0]).toMatchObject({ lineNo: 1, bookedOn: '2026-11-01', amountCents: 1000, isDuplicate: true });
	});

	it('imports without dry_run and reads the history row', async () => {
		const dto = {
			id: 5,
			bank_account_id: 1,
			format: 'BDV_PDF',
			file_name: 'a.pdf',
			status: 'COMPLETED',
			period_from: '2026-11-01',
			period_to: '2026-11-30',
			rows_total: 3,
			rows_inserted: 2,
			rows_duplicated: 1,
			error_code: null,
			error_line: null,
			uploaded_at: '2026-11-25T10:00:00Z'
		};
		const { calls, api } = fakeServer(201, dto);
		const done = await api.importStatement(2, 1, file);
		expect(calls[0].url).toBe(`${BASE}/bank-accounts/1/statements`);
		expect((calls[0].body as FormData).get('file')).toBeInstanceOf(File);
		expect(done).toMatchObject({ id: 5, format: 'BDV_PDF', status: 'COMPLETED', rowsInserted: 2, rowsDuplicated: 1, uploadedAt: '2026-11-25T10:00:00Z' });
	});

	it('lists and deletes statements', async () => {
		const list = fakeServer(200, []);
		await list.api.listStatements(2, 1);
		expect(list.calls[0].url).toBe(`${BASE}/bank-accounts/1/statements`);
		const del = fakeServer(204, '');
		await del.api.deleteStatement(2, 5);
		expect(del.calls[0]).toMatchObject({ method: 'DELETE', url: `${BASE}/statements/5` });
	});
});

describe('HttpApi movements and links', () => {
	it('sends only the filters that have a value', async () => {
		const { calls, api } = fakeServer(200, [movementDto]);
		const result = await api.listBankMovements(2, {
			...emptyMovementFilter(),
			status: 'UNMATCHED',
			direction: 'credit',
			q: ' 123 ',
			amount: '92,50',
			dateFrom: '2026-11-01',
			bankAccountId: 1,
			limit: 50,
			offset: 100
		});
		expect(calls[0].url).toBe(
			`${BASE}/bank-movements?status=UNMATCHED&direction=credit&q=123&amount=92%2C50&from=2026-11-01&bank_account_id=1&limit=50&offset=100`
		);
		expect(result).toEqual([movement]);
	});

	it('keeps booked_on as the calendar date it came as', async () => {
		const { api } = fakeServer(200, [{ ...movementDto, booked_on: '2026-01-01' }]);
		expect((await api.listBankMovements(2, emptyMovementFilter()))[0].bookedOn).toBe('2026-01-01');
	});

	it('ignores and restores a movement', async () => {
		const { calls, api } = fakeServer(200, { ...movementDto, reconciliation_status: 'IGNORED', linked_invoice_id: null });
		const updated = await api.setBankMovementStatus(2, 7, 'IGNORED');
		expect(calls[0]).toMatchObject({ method: 'PATCH', url: `${BASE}/bank-movements/7`, body: { status: 'IGNORED' } });
		expect(updated.reconciliationStatus).toBe('IGNORED');
	});

	it('reads the links with their totals', async () => {
		const dto = {
			currency_code: 'VES',
			links: [{ id: 1, invoice_id: 11, movement_id: 7, linked_by: 1, linked_at: '2026-11-25T10:00:00Z', movement: movementDto }],
			applied: 92.5,
			applied_cents: 9250,
			amount_due: 100,
			amount_due_cents: 10000,
			remaining: 7.5,
			remaining_cents: 750
		};
		const { calls, api } = fakeServer(200, dto);
		const links = await api.listBankLinks(2, 11);
		expect(calls[0].url).toBe(`${BASE}/invoices/11/bank-links`);
		expect(links).toMatchObject({ currencyCode: 'VES', appliedCents: 9250, amountDueCents: 10000, remainingCents: 750 });
		expect(links.links[0]).toMatchObject({ id: 1, movementId: 7, movement });
	});

	it('keeps null totals when the invoice has no amount due in that currency', async () => {
		const { api } = fakeServer(200, { currency_code: 'VES', links: [], applied: 0, applied_cents: 0, amount_due: null, amount_due_cents: null, remaining: null, remaining_cents: null });
		expect(await api.listBankLinks(2, 11)).toMatchObject({ amountDueCents: null, remainingCents: null });
	});

	it('links with the confirmation and mark-paid flags and unlinks', async () => {
		const empty = { currency_code: 'VES', links: [], applied: 0, applied_cents: 0, amount_due: 1, amount_due_cents: 100, remaining: 1, remaining_cents: 100 };
		const link = fakeServer(201, empty);
		await link.api.linkBankMovement(2, 11, { movementId: 7, confirmAmountMismatch: true, markPaid: true });
		expect(link.calls[0]).toMatchObject({
			method: 'POST',
			url: `${BASE}/invoices/11/bank-links`,
			body: { movement_id: 7, confirm_amount_mismatch: true, mark_paid: true }
		});
		const unlink = fakeServer(204, '');
		await unlink.api.unlinkBankMovement(2, 11, 7);
		expect(unlink.calls[0]).toMatchObject({ method: 'DELETE', url: `${BASE}/invoices/11/bank-links/7` });
	});

	it('maps the amount mismatch error code', async () => {
		const { api } = fakeServer(422, { error: { code: 'reconciliation.amount_mismatch', message: 'x' } });
		await expect(api.linkBankMovement(2, 11, { movementId: 7, confirmAmountMismatch: false, markPaid: false })).rejects.toSatisfy(
			(e: { hasCode: (c: string) => boolean }) => e.hasCode('reconciliation.amount_mismatch')
		);
	});
});
