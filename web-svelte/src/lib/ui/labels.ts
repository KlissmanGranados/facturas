import type { BackupKind, BackupStatus, BankSyncCycleStatus, BankSyncIndicator, BankSyncRunStatus, ExportStatus, MovementDirection, MovementStatus, InvoiceDirection, InvoiceStatus, Locale, Role } from '#lib/domain';
import { t } from '#lib/i18n/index.svelte';

const CURRENCY_KEYS: Record<string, string> = {
	USD: 'currency.usd',
	USDT: 'currency.usdt',
	VES: 'currency.ves',
	EUR: 'currency.eur',
	COP: 'currency.cop',
	ARS: 'currency.ars',
	GBP: 'currency.gbp'
};

const DOCUMENT_TYPE_KEYS: Record<string, string> = {
	RIF: 'document.type_rif',
	Cédula: 'document.type_id_card',
	NIT: 'document.type_nit',
	Pasaporte: 'document.type_passport'
};

const INVOICE_STATUS_KEYS: Record<InvoiceStatus, string> = {
	PENDIENTE: 'invoice_status.pending',
	PAGADA: 'invoice_status.paid',
	ANULADA: 'invoice_status.void'
};

const EXPORT_STATUS_KEYS: Record<ExportStatus, string> = {
	processing: 'export_status.processing',
	finished: 'export_status.finished',
	failed: 'export_status.failed',
	expired: 'export_status.expired'
};

const BACKUP_STATUS_KEYS: Record<BackupStatus, string> = {
	pending: 'backups.status_pending',
	running: 'backups.status_running',
	succeeded: 'backups.status_succeeded',
	failed: 'backups.status_failed'
};

export function backupStatusLabel(status: BackupStatus): string {
	return t(BACKUP_STATUS_KEYS[status]);
}

export function backupKindLabel(kind: BackupKind): string {
	return t(kind === 'scheduled' ? 'backups.kind_scheduled' : 'backups.kind_manual');
}

/** Badge tone class of each backup status. */
export const BACKUP_STATUS_TONE: Record<BackupStatus, 'warning' | 'success' | 'danger'> = {
	pending: 'warning',
	running: 'warning',
	succeeded: 'success',
	failed: 'danger'
};

export function bankSyncStatusLabel(status: BankSyncRunStatus): string {
	return t(`bank_sync.status_${status}`);
}

/** Badge tone class of each bank sync run status. */
export const BANK_SYNC_STATUS_TONE: Record<BankSyncRunStatus, 'warning' | 'success' | 'danger'> = {
	queued: 'warning',
	running: 'warning',
	retry_scheduled: 'warning',
	succeeded: 'success',
	failed: 'danger'
};

export function bankSyncCycleLabel(status: BankSyncCycleStatus): string {
	return t(`bank_sync.cycle_${status}`);
}

export const BANK_SYNC_CYCLE_TONE: Record<BankSyncCycleStatus, 'warning' | 'success'> = {
	queued: 'warning',
	running: 'warning',
	completed: 'success'
};

export function bankSyncIndicatorLabel(indicator: BankSyncIndicator): string {
	return t(`bank_sync.indicator_${indicator}`);
}

/** Badge tone class of the automation indicator of a bank account; empty is the plain badge. */
export const BANK_SYNC_INDICATOR_TONE: Record<BankSyncIndicator, 'success' | 'warning' | 'danger' | ''> = {
	active: 'success',
	paused: '',
	login_rejected: 'danger',
	suspended: 'warning',
	not_configured: ''
};

export function currencyName(code: string): string {
	const key = CURRENCY_KEYS[code.trim().toUpperCase()];
	return key ? t(key) : code;
}

export function documentType(value: string): string {
	const key = DOCUMENT_TYPE_KEYS[value];
	return key ? t(key) : value;
}

export function roleLabel(role: Role): string {
	return t(role === 'admin' ? 'role.admin' : 'role.user');
}

/** Direction-aware labels: received notes read "Por pagar"/"Pagada"; issued paid notes read "Cobrada". */
export function invoiceStatusLabel(status: InvoiceStatus, direction: InvoiceDirection = 'issued'): string {
	if (status === 'PENDIENTE' && direction === 'received') return t('status.to_pay');
	if (status === 'PAGADA' && direction === 'issued') return t('status.collected');
	return t(INVOICE_STATUS_KEYS[status]);
}

export function directionLabel(direction: InvoiceDirection): string {
	return t(direction === 'received' ? 'direction.received' : 'direction.issued');
}

export function exportStatusLabel(status: ExportStatus): string {
	return t(EXPORT_STATUS_KEYS[status]);
}

export function localeName(locale: Locale): string {
	return t(locale === 'es' ? 'locale.es' : 'locale.en');
}

/** Badge tone of each payment status. */
export const INVOICE_STATUS_TONE: Record<InvoiceStatus, 'warning' | 'success' | 'danger'> = {
	PENDIENTE: 'warning',
	PAGADA: 'success',
	ANULADA: 'danger'
};

const MOVEMENT_STATUS_KEYS: Record<MovementStatus, string> = {
	UNMATCHED: 'banks.movement_unmatched',
	MATCHED: 'banks.movement_matched'
};

export function movementStatusLabel(status: MovementStatus): string {
	return t(MOVEMENT_STATUS_KEYS[status]);
}

/** Badge tone of each reconciliation status ('' is the neutral grey). */
export const MOVEMENT_STATUS_TONE: Record<MovementStatus, 'warning' | 'success'> = {
	UNMATCHED: 'warning',
	MATCHED: 'success'
};

export function movementDirectionLabel(direction: MovementDirection): string {
	return t(direction === 'debit' ? 'banks.debit' : 'banks.credit');
}
