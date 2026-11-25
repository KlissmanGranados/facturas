import { describe, expect, it } from 'vitest';
import {
	BACKUP_POLL_INTERVAL_MS,
	defaultBackupSettings,
	hasActiveBackup,
	isBackupDownloadable,
	nextBackupReloadIn,
	parseBackupStatus,
	validateBackupSettings,
	type Backup,
	type BackupSettings,
	type BackupStatus
} from './backup';

const backup = (id: number, status: BackupStatus): Backup => ({
	id,
	kind: 'manual',
	status,
	fileName: null,
	sizeBytes: null,
	sha256: null,
	error: null,
	createdBy: null,
	createdAt: '',
	startedAt: null,
	finishedAt: null
});

const settings = (patch: Partial<BackupSettings>): BackupSettings => ({ ...defaultBackupSettings(), ...patch });

describe('backup', () => {
	it('reads unknown statuses as failed so they are never polled nor downloaded', () => {
		expect(parseBackupStatus('Running')).toBe('running');
		expect(parseBackupStatus('weird')).toBe('failed');
	});

	it('detects active backups and only offers succeeded ones for download', () => {
		expect(hasActiveBackup([backup(1, 'succeeded'), backup(2, 'failed')])).toBe(false);
		expect(hasActiveBackup([backup(1, 'pending')])).toBe(true);
		expect(hasActiveBackup([backup(1, 'succeeded'), backup(2, 'running')])).toBe(true);
		expect(isBackupDownloadable(backup(1, 'succeeded'))).toBe(true);
		expect(isBackupDownloadable(backup(1, 'running'))).toBe(false);
	});

	it('polls only while a backup is active', () => {
		expect(nextBackupReloadIn([backup(1, 'succeeded')], 0)).toBeNull();
		expect(nextBackupReloadIn([backup(1, 'running')], 1000)).toBe(BACKUP_POLL_INTERVAL_MS - 1000);
		expect(nextBackupReloadIn([backup(1, 'pending')], BACKUP_POLL_INTERVAL_MS * 2)).toBe(0);
	});

	it('defaults to a disabled daily backup at 02:00 in Caracas keeping 7', () => {
		expect(defaultBackupSettings()).toEqual({
			enabled: false,
			frequency: 'daily',
			weekday: null,
			dayOfMonth: null,
			time: '02:00',
			timezone: 'America/Caracas',
			retention: 7,
			nextRunAt: null
		});
	});

	it('validates settings like the server', () => {
		expect(validateBackupSettings(settings({}))).toBeNull();
		expect(validateBackupSettings(settings({ frequency: 'weekly' }))).toBe('backups.err_weekday');
		expect(validateBackupSettings(settings({ frequency: 'weekly', weekday: 'monday' }))).toBeNull();
		expect(validateBackupSettings(settings({ frequency: 'monthly', dayOfMonth: 29 }))).toBe('backups.err_day_of_month');
		expect(validateBackupSettings(settings({ frequency: 'monthly', dayOfMonth: 0 }))).toBe('backups.err_day_of_month');
		expect(validateBackupSettings(settings({ frequency: 'monthly', dayOfMonth: 28 }))).toBeNull();
		expect(validateBackupSettings(settings({ time: '24:00' }))).toBe('backups.err_time');
		expect(validateBackupSettings(settings({ time: '9:00' }))).toBe('backups.err_time');
		expect(validateBackupSettings(settings({ time: '23:59' }))).toBeNull();
		expect(validateBackupSettings(settings({ timezone: '  ' }))).toBe('backups.err_timezone');
		expect(validateBackupSettings(settings({ retention: 0 }))).toBe('backups.err_retention');
		expect(validateBackupSettings(settings({ retention: 366 }))).toBe('backups.err_retention');
		expect(validateBackupSettings(settings({ retention: 1.5 }))).toBe('backups.err_retention');
		expect(validateBackupSettings(settings({ retention: 365 }))).toBeNull();
	});
});
