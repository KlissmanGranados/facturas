import { describe, expect, it } from 'vitest';
import { HttpApi } from './api';

function fakeServer(status: number, body: unknown) {
	const calls: { url: string; method: string; body: unknown }[] = [];
	const fetcher = (async (input: RequestInfo | URL, init?: RequestInit) => {
		calls.push({ url: String(input), method: init?.method ?? 'GET', body: typeof init?.body === 'string' ? JSON.parse(init.body) : init?.body });
		return new Response(status === 204 ? null : JSON.stringify(body), { status });
	}) as typeof fetch;
	return { calls, api: new HttpApi('http://h', fetcher) };
}

const BASE = 'http://h/api/v1/accounts/2/pockets';
const pocketDto = {
	id: 3,
	name: 'Vacaciones',
	description: 'd',
	currency_code: 'USD',
	movement_count: 2,
	balance: 60,
	balance_cents: 6000,
	deposited: 100,
	deposited_cents: 10000,
	withdrawn: 40,
	withdrawn_cents: 4000,
	fees: 1,
	fees_cents: 100,
	created_at: '2026-11-01T00:00:00Z'
};
const movementDto = {
	id: 9,
	pocket_id: 3,
	kind: 'withdrawal',
	booked_on: '2026-11-02',
	description: 'pasajes',
	amount: -40,
	amount_cents: -4000,
	fee: 1,
	fee_cents: 100,
	received_cents: 3900,
	balance_change_cents: -4000,
	bank_movement: { id: 5, booked_on: '2026-11-02', reference: '77', description: 'TRF', amount: -40, amount_cents: -4000, account_alias: 'Main', currency_code: 'USD' },
	attachment_count: 1,
	created_by: 2,
	created_at: '2026-11-02T00:00:00Z'
};

describe('HttpApi pockets', () => {
	it('reads the balance and sends trimmed drafts', async () => {
		const list = fakeServer(200, [pocketDto]);
		expect(await list.api.listPockets(2)).toEqual([
			{
				id: 3,
				name: 'Vacaciones',
				description: 'd',
				currencyCode: 'USD',
				movementCount: 2,
				balanceCents: 6000,
				depositedCents: 10000,
				withdrawnCents: 4000,
				feesCents: 100,
				createdAt: '2026-11-01T00:00:00Z'
			}
		]);
		expect(list.calls[0].url).toBe(BASE);
		const update = fakeServer(200, pocketDto);
		await update.api.updatePocket(2, 3, { id: 3, name: ' Vacaciones ', description: ' ', currencyCode: 'usd' });
		expect(update.calls[0]).toEqual({ method: 'PUT', url: `${BASE}/3`, body: { name: 'Vacaciones', description: '', currency_code: 'USD' } });
		const del = fakeServer(204, '');
		await del.api.deletePocket(2, 3);
		expect(del.calls[0]).toMatchObject({ method: 'DELETE', url: `${BASE}/3` });
	});

	it('pages the history and maps the bank movement', async () => {
		const { api, calls } = fakeServer(200, [movementDto, { ...movementDto, id: 8, bank_movement: null }]);
		const [first, second] = await api.listPocketMovements(2, 3, 50, 100);
		expect(calls[0].url).toBe(`${BASE}/3/movements?limit=50&offset=100`);
		expect(first).toMatchObject({ kind: 'withdrawal', amountCents: -4000, feeCents: 100, balanceChangeCents: -4000, attachmentCount: 1, bankMovement: { id: 5, accountAlias: 'Main', amountCents: -4000 } });
		expect(second.bankMovement).toBeNull();
	});

	it('sends a positive amount, the bank movement and the confirmation', async () => {
		const { api, calls } = fakeServer(201, movementDto);
		await api.createPocketMovement(2, 3, { id: null, kind: 'withdrawal', bookedOn: '2026-11-02', amount: 40, fee: 1, description: ' p ', bankMovementId: 5 }, true);
		expect(calls[0]).toEqual({
			method: 'POST',
			url: `${BASE}/3/movements`,
			body: { kind: 'withdrawal', booked_on: '2026-11-02', amount: 40, fee: 1, description: 'p', bank_movement_id: 5, confirm_amount_mismatch: true }
		});
	});

	it('uploads the receipts in one multipart request', async () => {
		const { api, calls } = fakeServer(201, [{ id: 4, movement_id: 9, file_name: 'a.pdf' }]);
		const stored = await api.uploadPocketAttachments(2, 3, 9, [new File(['a'], 'a.pdf'), new File(['b'], 'b.pdf')]);
		expect(calls[0].url).toBe(`${BASE}/3/movements/9/attachments`);
		expect((calls[0].body as FormData).getAll('file').map((file) => (file as File).name)).toEqual(['a.pdf', 'b.pdf']);
		expect(stored[0]).toMatchObject({ id: 4, movementId: 9, fileName: 'a.pdf' });
	});
});
