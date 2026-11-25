import { POLL_INTERVAL_MS } from './export';

export const BACKUP_FREQUENCIES = ['daily', 'weekly', 'monthly'] as const;
export type BackupFrequency = (typeof BACKUP_FREQUENCIES)[number];

export const WEEKDAYS = ['monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday'] as const;
export type Weekday = (typeof WEEKDAYS)[number];

export const BACKUP_STATUSES = ['pending', 'running', 'succeeded', 'failed'] as const;
/** `failed` also stands for any status this client does not know. */
export type BackupStatus = (typeof BACKUP_STATUSES)[number];

export type BackupKind = 'manual' | 'scheduled';

export const MIN_DAY_OF_MONTH = 1;
export const MAX_DAY_OF_MONTH = 28;
export const MIN_RETENTION = 1;
export const MAX_RETENTION = 365;
export const DEFAULT_BACKUP_TIMEZONE = 'America/Caracas';
/** How often the Backups view reloads the list while a backup is pending or running. */
export const BACKUP_POLL_INTERVAL_MS = POLL_INTERVAL_MS;

/** Suggestions for the time zone field; any IANA name is accepted by the server. */
export const COMMON_TIMEZONES = [
	'America/Caracas',
	'America/Bogota',
	'America/Lima',
	'America/Mexico_City',
	'America/New_York',
	'America/Argentina/Buenos_Aires',
	'America/Santiago',
	'Europe/Madrid',
	'UTC'
] as const;

/** Schedule of the automatic backups (global, one per server). */
export interface BackupSettings {
	enabled: boolean;
	frequency: BackupFrequency;
	/** Only for weekly. */
	weekday: Weekday | null;
	/** Only for monthly, 1..28. */
	dayOfMonth: number | null;
	/** Local time `HH:MM` in `timezone`. */
	time: string;
	timezone: string;
	/** How many scheduled backups are kept. */
	retention: number;
	/** RFC 3339 instant of the next scheduled run; read-only. */
	nextRunAt: string | null;
}

export interface Backup {
	id: number;
	kind: BackupKind;
	status: BackupStatus;
	fileName: string | null;
	sizeBytes: number | null;
	sha256: string | null;
	error: string | null;
	createdBy: number | null;
	createdAt: string;
	startedAt: string | null;
	finishedAt: string | null;
}

export function defaultBackupSettings(): BackupSettings {
	return {
		enabled: false,
		frequency: 'daily',
		weekday: null,
		dayOfMonth: null,
		time: '02:00',
		timezone: DEFAULT_BACKUP_TIMEZONE,
		retention: 7,
		nextRunAt: null
	};
}

export function parseBackupStatus(value: string): BackupStatus {
	const lower = value.trim().toLowerCase();
	return BACKUP_STATUSES.find((status) => status === lower) ?? 'failed';
}

export function parseBackupKind(value: string): BackupKind {
	return value.trim().toLowerCase() === 'scheduled' ? 'scheduled' : 'manual';
}

export function parseBackupFrequency(value: string): BackupFrequency {
	const lower = value.trim().toLowerCase();
	return BACKUP_FREQUENCIES.find((frequency) => frequency === lower) ?? 'daily';
}

export function parseWeekday(value: string | null | undefined): Weekday | null {
	const lower = (value ?? '').trim().toLowerCase();
	return WEEKDAYS.find((day) => day === lower) ?? null;
}

export function isBackupActive(item: Backup): boolean {
	return item.status === 'pending' || item.status === 'running';
}

/** A backup is pending or running: "Back up now" and deleting are blocked. */
export function hasActiveBackup(list: Backup[]): boolean {
	return list.some(isBackupActive);
}

export function isBackupDownloadable(item: Backup): boolean {
	return item.status === 'succeeded';
}

/** Milliseconds until the next reload; `null` when no backup is active. */
export function nextBackupReloadIn(list: Backup[], sinceLastReloadMs: number): number | null {
	return hasActiveBackup(list) ? Math.max(BACKUP_POLL_INTERVAL_MS - sinceLastReloadMs, 0) : null;
}

const TIME_PATTERN = /^([01]\d|2[0-3]):[0-5]\d$/;

/** i18n key of the first problem the server would reject (same ranges), or null. */
export function validateBackupSettings(settings: BackupSettings): string | null {
	if (settings.frequency === 'weekly' && settings.weekday === null) return 'backups.err_weekday';
	if (settings.frequency === 'monthly') {
		const day = settings.dayOfMonth;
		if (day === null || !Number.isInteger(day) || day < MIN_DAY_OF_MONTH || day > MAX_DAY_OF_MONTH) {
			return 'backups.err_day_of_month';
		}
	}
	if (!TIME_PATTERN.test(settings.time)) return 'backups.err_time';
	if (settings.timezone.trim() === '') return 'backups.err_timezone';
	if (!Number.isInteger(settings.retention) || settings.retention < MIN_RETENTION || settings.retention > MAX_RETENTION) {
		return 'backups.err_retention';
	}
	return null;
}

/** Server error codes of an invalid schedule, shown next to the form. */
export const BACKUP_VALIDATION_CODES = [
	'backup.frequency_invalid',
	'backup.weekday_invalid',
	'backup.day_of_month_invalid',
	'backup.time_invalid',
	'backup.timezone_invalid',
	'backup.retention_invalid'
] as const;
