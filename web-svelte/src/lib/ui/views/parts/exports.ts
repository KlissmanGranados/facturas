import {
	displayLocalTimestamp,
	displayTimestampIn,
	fileSize,
	type Export,
	type ExportStatus,
	type InvoiceDirection,
	type Locale,
	type ReloadOutage
} from '#lib/domain';
import { icons } from '../../icons';

export interface ExportTypeLabels {
	bankMovements: string;
	direction: (direction: InvoiceDirection) => string;
}

export function exportTypeLabel(item: Export, labels: ExportTypeLabels): string {
	return item.kind === 'movement_csv' ? labels.bankMovements : labels.direction(item.direction);
}

export function exportRecordCount(item: Export): number {
	return item.recordCount;
}

/** The "available until" cell at a UTC offset (minutes east), or a dash. */
export function availableUntilIn(item: Export, offsetMinutes: number): string {
	return item.expiresAt ? displayTimestampIn(item.expiresAt, offsetMinutes) : icons.emptyCell;
}

/** The "available until" cell in the browser's time zone, like the request date. */
export function availableUntil(item: Export): string {
	return item.expiresAt ? displayLocalTimestamp(item.expiresAt) : icons.emptyCell;
}

export function sizeText(item: Export, locale: Locale): string {
	return item.sizeBytes === null ? icons.emptyCell : fileSize(item.sizeBytes, locale);
}

/** Badge tone class of each status; expired uses the neutral badge. */
export function exportStatusTone(status: ExportStatus): 'warning' | 'success' | 'danger' | '' {
	switch (status) {
		case 'processing':
			return 'warning';
		case 'finished':
			return 'success';
		case 'failed':
			return 'danger';
		case 'expired':
			return '';
	}
}

export interface ExportsState {
	list: Export[];
	loadedAt: number | null;
}

export interface ReloadDeps {
	state: ExportsState;
	outage: ReloadOutage;
	/** Lists the exports of the account that was active when called. */
	load: () => Promise<Export[]>;
	/** False once the active account changed while loading. */
	isCurrent: () => boolean;
	report: (error: unknown) => void;
	/** Handles an error without showing it (still ends an expired session). */
	fail: (error: unknown) => void;
	now: () => number;
}

/**
 * Reloads the exports list. The load time is kept even when it fails so a
 * broken server is not retried at once, and a failing automatic reload is
 * reported once per outage; user-initiated failures are always reported.
 */
export async function reloadExports(deps: ReloadDeps, userInitiated: boolean): Promise<void> {
	try {
		const list = await deps.load();
		if (!deps.isCurrent()) return;
		deps.state.loadedAt = deps.now();
		deps.outage.succeeded();
		deps.state.list = list;
	} catch (error) {
		if (!deps.isCurrent()) return;
		deps.state.loadedAt = deps.now();
		if (deps.outage.failed(userInitiated)) deps.report(error);
		else deps.fail(error);
	}
}
