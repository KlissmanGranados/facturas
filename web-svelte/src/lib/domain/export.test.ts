import { describe, expect, it } from 'vitest';
import {
	EXPORT_STATUSES,
	POLL_INTERVAL_MS,
	ReloadOutage,
	isDownloadable,
	nextReloadIn,
	parseExportKind,
	parseExportStatus,
	shouldPoll,
	type Export,
	type ExportStatus
} from './export';

const exp = (id: number, status: ExportStatus): Export => ({
	id,
	kind: 'invoice_zip',
	direction: 'issued',
	status,
	fileName: '',
	invoiceCount: 0,
	recordCount: 0,
	sizeBytes: null,
	createdAt: '',
	finishedAt: null,
	expiresAt: null,
	errorCode: null
});

describe('export', () => {
	it('parses export kinds and defaults unknown values to invoice ZIP', () => {
		expect(parseExportKind('invoice_zip')).toBe('invoice_zip');
		expect(parseExportKind('invoice_csv')).toBe('invoice_csv');
		expect(parseExportKind('invoice_pdf')).toBe('invoice_pdf');
		expect(parseExportKind('movement_csv')).toBe('movement_csv');
		expect(parseExportKind('unknown')).toBe('invoice_zip');
	});

	it('round-trips statuses and reads unknown values as failed', () => {
		for (const status of EXPORT_STATUSES) expect(parseExportStatus(status)).toBe(status);
		expect(EXPORT_STATUSES).toEqual(['processing', 'finished', 'failed', 'expired']);
		expect(parseExportStatus(' Expired ')).toBe('expired');
		expect(parseExportStatus(' FINISHED ')).toBe('finished');
		expect(parseExportStatus('queued')).toBe('failed');
		expect(parseExportStatus('')).toBe('failed');
	});

	it('only offers finished exports for download', () => {
		expect(isDownloadable(exp(1, 'finished'))).toBe(true);
		expect(isDownloadable(exp(1, 'processing'))).toBe(false);
		expect(isDownloadable(exp(1, 'failed'))).toBe(false);
		expect(isDownloadable(exp(1, 'expired'))).toBe(false);
	});

	it('polls only while something is processing', () => {
		expect(shouldPoll([])).toBe(false);
		expect(shouldPoll([exp(1, 'finished'), exp(2, 'failed'), exp(3, 'expired')])).toBe(false);
		expect(shouldPoll([exp(1, 'finished'), exp(2, 'processing')])).toBe(true);
	});

	it('waits for the interval and stops when idle', () => {
		const busy = [exp(1, 'processing')];
		expect(nextReloadIn([exp(1, 'finished')], 10_000)).toBeNull();
		expect(nextReloadIn([], 0)).toBeNull();
		expect(nextReloadIn(busy, 1_000)).toBe(2_000);
		expect(nextReloadIn(busy, POLL_INTERVAL_MS)).toBe(0);
		expect(nextReloadIn(busy, 60_000)).toBe(0);
	});

	it('reports automatic reload failures once per outage', () => {
		const outage = new ReloadOutage();
		expect(outage.failed(false)).toBe(true);
		expect(outage.failed(false)).toBe(false);
		outage.succeeded();
		expect(outage.failed(false)).toBe(true);
	});

	it('always reports reloads the user asked for', () => {
		const outage = new ReloadOutage();
		expect(outage.failed(true)).toBe(true);
		expect(outage.failed(true)).toBe(true);
		expect(outage.failed(false)).toBe(false);
		outage.succeeded();
		expect(outage.failed(false)).toBe(true);
	});
});
