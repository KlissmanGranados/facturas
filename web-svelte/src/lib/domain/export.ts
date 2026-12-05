import type { InvoiceDirection } from './invoice';

export const EXPORT_STATUSES = ['processing', 'finished', 'failed', 'expired'] as const;
export const EXPORT_KINDS = ['invoice_zip', 'invoice_csv', 'invoice_pdf', 'movement_csv'] as const;
export type ExportKind = (typeof EXPORT_KINDS)[number];
/**
 * `failed` also stands for any status this client does not know, so an
 * unexpected export is never offered for download nor polled forever.
 * `expired`: finished more than 48 hours ago; the server deleted its file.
 */
export type ExportStatus = (typeof EXPORT_STATUSES)[number];

export function parseExportKind(value: string): ExportKind {
	const lower = value.trim().toLowerCase();
	return EXPORT_KINDS.find((kind) => kind === lower) ?? 'invoice_zip';
}

/** Error code of downloading an export whose file was already deleted (410). */
export const ERROR_EXPORT_EXPIRED = 'export.expired';
/** How often the Exports view reloads the list while an export is processing. */
export const POLL_INTERVAL_MS = 3_000;

export function parseExportStatus(value: string): ExportStatus {
	const lower = value.trim().toLowerCase();
	return EXPORT_STATUSES.find((status) => status === lower) ?? 'failed';
}

/** One generated export requested by the signed-in user on an account. */
export interface Export {
	id: number;
	kind: ExportKind;
	/** Invoice receivables (issued) or payables (received); unused for movement exports. */
	direction: InvoiceDirection;
	status: ExportStatus;
	fileName: string;
	invoiceCount: number;
	recordCount: number;
	sizeBytes: number | null;
	createdAt: string;
	finishedAt: string | null;
	/** RFC 3339 instant until which the file can be downloaded. */
	expiresAt: string | null;
	errorCode: string | null;
}

export function isDownloadable(item: Export): boolean {
	return item.status === 'finished';
}

export function shouldPoll(exports: Export[]): boolean {
	return exports.some((item) => item.status === 'processing');
}

/** Milliseconds until the next reload; `null` when nothing is processing. */
export function nextReloadIn(exports: Export[], sinceLastReloadMs: number): number | null {
	return shouldPoll(exports) ? Math.max(POLL_INTERVAL_MS - sinceLastReloadMs, 0) : null;
}

/**
 * Decides which failed reloads deserve an error toast, so an outage while
 * polling is reported once. An outage lasts until the next successful reload.
 */
export class ReloadOutage {
	private reported = false;

	succeeded(): void {
		this.reported = false;
	}

	/** Returns whether to show this failure; user-initiated ones always show. */
	failed(userInitiated: boolean): boolean {
		const show = userInitiated || !this.reported;
		this.reported = true;
		return show;
	}
}
