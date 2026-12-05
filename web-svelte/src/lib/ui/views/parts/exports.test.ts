import { describe, expect, it, vi } from 'vitest';
import { displayLocalTimestamp, displayTimestampIn, ReloadOutage, type Export } from '#lib/domain';
import { availableUntil, availableUntilIn, exportRecordCount, exportStatusTone, exportTypeLabel, reloadExports, sizeText, type ExportsState } from './exports';

function exportWith(fields: Partial<Export> = {}): Export {
	return {
		id: 1,
		direction: 'issued',
		kind: 'invoice_zip',
		status: 'finished',
		fileName: 'facturas.zip',
		invoiceCount: 2,
		recordCount: 2,
		sizeBytes: null,
		createdAt: '2026-11-21T10:00:00Z',
		finishedAt: null,
		expiresAt: null,
		errorCode: null,
		...fields
	};
}

describe('exports cells', () => {
	it('labels movements by kind instead of invoice direction', () => {
		expect(
			exportTypeLabel(
				exportWith({ kind: 'movement_csv', direction: 'received' }),
				{ bankMovements: 'Bank movements', direction: (value) => `Invoice ${value}` }
			)
		).toBe('Bank movements');
	});

	it('keeps invoice direction labels for invoice exports', () => {
		expect(
			exportTypeLabel(
				exportWith({ kind: 'invoice_pdf', direction: 'received' }),
				{ bankMovements: 'Bank movements', direction: (value) => `Invoice ${value}` }
			)
		).toBe('Invoice received');
	});

	it('shows the generic record count', () => {
		expect(exportRecordCount(exportWith({ invoiceCount: 0, recordCount: 7 }))).toBe(7);
	});

	it('available until uses the request date format or a dash', () => {
		expect(availableUntilIn(exportWith(), 0)).toBe('—');
		expect(availableUntilIn(exportWith({ expiresAt: '2026-11-23T19:30:04Z' }), 0)).toBe('23/11/2026 19:30');
		const caracas = -4 * 60;
		expect(availableUntilIn(exportWith({ expiresAt: '2026-11-23T19:30:04Z' }), caracas)).toBe(
			displayTimestampIn('2026-11-23T19:30:04Z', caracas)
		);
		expect(availableUntil(exportWith({ expiresAt: '2026-11-23T19:30:04Z' }))).toBe(
			displayLocalTimestamp('2026-11-23T19:30:04Z')
		);
	});

	it('size is shown in the locale or as a dash while unknown', () => {
		expect(sizeText(exportWith(), 'es')).toBe('—');
		expect(sizeText(exportWith({ sizeBytes: 1536 }), 'es')).toBe('1,5 KB');
		expect(sizeText(exportWith({ sizeBytes: 1536 }), 'en')).toBe('1.5 KB');
	});

	it('each status has its badge tone', () => {
		expect(exportStatusTone('processing')).toBe('warning');
		expect(exportStatusTone('finished')).toBe('success');
		expect(exportStatusTone('failed')).toBe('danger');
		expect(exportStatusTone('expired')).toBe('');
	});
});

describe('reloadExports', () => {
	function setup(load: () => Promise<Export[]>, current = () => true) {
		const state: ExportsState = { list: [], loadedAt: null };
		const deps = {
			state,
			outage: new ReloadOutage(),
			load,
			isCurrent: current,
			report: vi.fn(),
			fail: vi.fn(),
			now: () => 1_000
		};
		return deps;
	}

	it('stores the list and the load time on success', async () => {
		const list = [exportWith({ id: 7 })];
		const deps = setup(() => Promise.resolve(list));
		await reloadExports(deps, false);
		expect(deps.state.list).toEqual(list);
		expect(deps.state.loadedAt).toBe(1_000);
		expect(deps.report).not.toHaveBeenCalled();
	});

	it('reports user-initiated failures every time and keeps the load time', async () => {
		const deps = setup(() => Promise.reject(new Error('down')));
		await reloadExports(deps, true);
		await reloadExports(deps, true);
		expect(deps.report).toHaveBeenCalledTimes(2);
		expect(deps.state.loadedAt).toBe(1_000);
	});

	it('reports automatic failures once per outage', async () => {
		let fail = true;
		const deps = setup(() => (fail ? Promise.reject(new Error('down')) : Promise.resolve([])));
		await reloadExports(deps, false);
		await reloadExports(deps, false);
		expect(deps.report).toHaveBeenCalledTimes(1);
		expect(deps.fail).toHaveBeenCalledTimes(1);
		fail = false;
		await reloadExports(deps, false);
		fail = true;
		await reloadExports(deps, false);
		expect(deps.report).toHaveBeenCalledTimes(2);
	});

	it('drops the answer of an account that is no longer active', async () => {
		const deps = setup(() => Promise.resolve([exportWith()]), () => false);
		await reloadExports(deps, true);
		expect(deps.state.list).toEqual([]);
		expect(deps.state.loadedAt).toBeNull();
	});
});
