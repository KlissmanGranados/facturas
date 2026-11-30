import { describe, expect, it } from 'vitest';
import { HttpApi } from './api';
import { fromNewTaxUnit, toTaxUnit } from './tax-unit-dto';

function fakeServer(status: number, body: unknown) {
	const calls: { url: string; method: string; body: unknown }[] = [];
	const fetcher = (async (input: RequestInfo | URL, init?: RequestInit) => {
		calls.push({ url: String(input), method: init?.method ?? 'GET', body: typeof init?.body === 'string' ? JSON.parse(init.body) : undefined });
		return new Response(status === 204 ? null : JSON.stringify(body), { status });
	}) as typeof fetch;
	return { calls, api: new HttpApi('http://h:8080', fetcher) };
}

const dto = { id: 2, valid_from: '2025-06-02', value: 43, gazette_ref: 'Gaceta Oficial 43.140', source: 'seed', created_at: '2026-01-01T00:00:00Z' };

describe('tax unit DTOs', () => {
	it('maps a wire entry, a missing gazette and an unknown source', () => {
		expect(toTaxUnit(dto)).toEqual({ id: 2, validFrom: '2025-06-02', value: 43, gazetteRef: 'Gaceta Oficial 43.140', source: 'seed', createdAt: '2026-01-01T00:00:00Z' });
		expect(toTaxUnit({ ...dto, gazette_ref: null, source: 'other' })).toMatchObject({ gazetteRef: null, source: 'manual' });
	});

	it('builds the create body and omits a blank gazette', () => {
		expect(fromNewTaxUnit({ validFrom: '2026-03-01', value: 60, gazetteRef: ' G-1 ' })).toEqual({ valid_from: '2026-03-01', value: 60, gazette_ref: 'G-1' });
		expect(fromNewTaxUnit({ validFrom: '2026-03-01', value: 60, gazetteRef: '  ' })).toEqual({ valid_from: '2026-03-01', value: 60 });
	});
});

describe('HttpApi tax units', () => {
	it('lists, resolves by date, creates and deletes on the right endpoints', async () => {
		const list = fakeServer(200, [dto]);
		expect(await list.api.listTaxUnits()).toHaveLength(1);
		expect(list.calls[0]).toMatchObject({ url: 'http://h:8080/api/v1/tax-units', method: 'GET' });

		const on = fakeServer(200, dto);
		expect((await on.api.taxUnitOn('2026-01-01')).value).toBe(43);
		expect(on.calls[0].url).toBe('http://h:8080/api/v1/tax-units/on/2026-01-01');

		const create = fakeServer(201, { ...dto, id: 3, source: 'manual' });
		const created = await create.api.createTaxUnit({ validFrom: '2026-03-01', value: 60, gazetteRef: '' });
		expect(created.source).toBe('manual');
		expect(create.calls[0]).toMatchObject({ url: 'http://h:8080/api/v1/tax-units', method: 'POST', body: { valid_from: '2026-03-01', value: 60 } });

		const del = fakeServer(204, null);
		await del.api.deleteTaxUnit(3);
		expect(del.calls[0]).toMatchObject({ url: 'http://h:8080/api/v1/tax-units/3', method: 'DELETE' });
	});
});
