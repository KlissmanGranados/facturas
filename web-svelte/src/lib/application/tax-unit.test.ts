import { describe, expect, it, vi } from 'vitest';
import { TaxUnitService } from './tax-unit';
import type { TaxUnitPort } from './ports';

const port = () =>
	({
		listTaxUnits: vi.fn().mockResolvedValue([]),
		taxUnitOn: vi.fn().mockResolvedValue({ id: 1, value: 43 }),
		createTaxUnit: vi.fn().mockResolvedValue({ id: 3 }),
		deleteTaxUnit: vi.fn().mockResolvedValue(undefined)
	}) as unknown as TaxUnitPort & Record<string, ReturnType<typeof vi.fn>>;

describe('TaxUnitService', () => {
	it('calls the port for list, on, create and delete', async () => {
		const p = port();
		const service = new TaxUnitService(p);
		await service.all();
		expect(p.listTaxUnits).toHaveBeenCalledTimes(1);
		expect((await service.taxUnitOn('2026-01-01')).value).toBe(43);
		expect(p.taxUnitOn).toHaveBeenCalledWith('2026-01-01');
		const draft = { validFrom: '2026-03-01', value: 60, gazetteRef: '' };
		await service.add(draft);
		expect(p.createTaxUnit).toHaveBeenCalledWith(draft);
		await service.remove(3);
		expect(p.deleteTaxUnit).toHaveBeenCalledWith(3);
	});

	it('rejects an invalid draft before calling the server', async () => {
		const p = port();
		const service = new TaxUnitService(p);
		await expect(service.add({ validFrom: '', value: 60, gazetteRef: '' })).rejects.toThrow();
		await expect(service.add({ validFrom: '2026-03-01', value: 0, gazetteRef: '' })).rejects.toThrow();
		expect(p.createTaxUnit).not.toHaveBeenCalled();
	});
});
