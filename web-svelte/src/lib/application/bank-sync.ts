import {
	accountId,
	isWritable,
	parseFieldPath,
	type AccountAccess,
	type BankSyncConfig,
	type BankSyncConfigSummary,
	type BankSyncCycle,
	type BankSyncCycleDetail,
	type BankSyncOffer,
	type BankSyncReason,
	type BankSyncRun,
	type BankSyncSavePayload,
	type BankSyncSettings,
	type Paged
} from '#lib/domain';
import { AppError, toAppError } from './errors';
import type { BankSyncPort } from './ports';

type Translate = (key: string, params?: Record<string, string | number>) => string;

function ensureWritable(account: AccountAccess): void {
	if (!isWritable(account)) throw new AppError({ kind: 'read_only' });
}

/** Cycles and schedule of the automatic bank sync. Administrators only (the server enforces it). */
export class BankSyncAdminService {
	constructor(private readonly port: BankSyncPort) {}

	settings(): Promise<BankSyncSettings> {
		return this.port.getBankSyncSettings();
	}

	saveSettings(settings: BankSyncSettings): Promise<BankSyncSettings> {
		return this.port.putBankSyncSettings(settings);
	}

	runNow(): Promise<BankSyncCycle> {
		return this.port.triggerBankSyncCycle();
	}

	cycles(limit: number, offset: number): Promise<Paged<BankSyncCycle>> {
		return this.port.listBankSyncCycles(limit, offset);
	}

	active(): Promise<BankSyncCycle | null> {
		return this.port.activeBankSyncCycle();
	}

	cycle(cycleId: string): Promise<BankSyncCycleDetail> {
		return this.port.getBankSyncCycle(cycleId);
	}
}

/** Per-account automation of the client; writes are owner only, grantees read. */
export class BankSyncService {
	constructor(private readonly port: BankSyncPort) {}

	configs(account: AccountAccess): Promise<BankSyncConfigSummary[]> {
		return this.port.listBankSyncConfigs(accountId(account));
	}

	offer(account: AccountAccess, bankAccountId: number): Promise<BankSyncOffer> {
		return this.port.getBankSyncOffer(accountId(account), bankAccountId);
	}

	config(account: AccountAccess, bankAccountId: number): Promise<BankSyncConfig | null> {
		return this.port.getBankSyncConfig(accountId(account), bankAccountId);
	}

	save(account: AccountAccess, bankAccountId: number, payload: BankSyncSavePayload): Promise<BankSyncConfig> {
		ensureWritable(account);
		return this.port.putBankSyncConfig(accountId(account), bankAccountId, payload);
	}

	async enable(account: AccountAccess, bankAccountId: number): Promise<BankSyncConfig> {
		ensureWritable(account);
		return this.port.enableBankSync(accountId(account), bankAccountId);
	}

	async disable(account: AccountAccess, bankAccountId: number): Promise<BankSyncConfig> {
		ensureWritable(account);
		return this.port.disableBankSync(accountId(account), bankAccountId);
	}

	runs(account: AccountAccess, bankAccountId: number, limit: number, offset: number): Promise<Paged<BankSyncRun>> {
		return this.port.listBankSyncRuns(accountId(account), bankAccountId, limit, offset);
	}
}

/** Failure and note codes the catalog has a text for (the code is the catalog key). */
const REASON_CODES = new Set([
	'bank_sync.run.login_rejected',
	'bank_sync.run.security_question_unknown',
	'bank_sync.run.account_not_found',
	'bank_sync.run.bank_unavailable',
	'bank_sync.run.export_failed',
	'bank_sync.run.timeout',
	'bank_sync.run.session_busy',
	'bank_sync.run.capacity_exceeded',
	'bank_sync.run.parse_failed',
	'bank_sync.run.invalid_input',
	'bank_sync.run.unknown_bank',
	'bank_sync.run.worker_unresponsive',
	'bank_sync.run.import_invalid',
	'bank_sync.run.binance_key_rejected',
	'bank_sync.retry_scheduled',
	'bank_sync.retries_exhausted'
]);

/** API error codes the catalog has a text for. */
const ERROR_CODES = new Set([
	'bank_sync.already_running',
	'bank_sync.unavailable',
	'bank_sync.secret_key_missing',
	'bank_sync.provider_unsupported',
	'bank_sync.config_not_found',
	'bank_sync.field_required',
	'bank_sync.field_invalid',
	'bank_sync.settings_invalid',
	'bank_sync.cycle_not_found',
	'bank_sync.binance_key_not_read_only',
	'bank_sync.binance_key_invalid',
	'bank_sync.binance_unavailable'
]);

const FIELD_LABEL_KEYS: Record<string, string> = {
	username: 'bank_sync.field_username',
	password: 'bank_sync.field_password',
	apiKey: 'bank_sync.field_api_key',
	apiSecret: 'bank_sync.field_api_secret',
	currency: 'bank_sync.field_currency',
	securityAnswers: 'bank_sync.field_security_answers',
	accountSuffix: 'bank_sync.field_account_suffix',
	enabled: 'bank_sync.field_enabled',
	frequency: 'bank_sync.field_frequency',
	weekday: 'bank_sync.field_weekday',
	dayOfMonth: 'bank_sync.field_day_of_month',
	time: 'bank_sync.field_time',
	timezone: 'bank_sync.field_timezone',
	lookbackDays: 'bank_sync.field_lookback_days',
	maxRetries: 'bank_sync.field_max_retries',
	retryDelayMinutes: 'bank_sync.field_retry_delay',
	suspendAfterFailures: 'bank_sync.field_suspend_after'
};

/** Snake-case names the server may send map to the same labels. */
function camel(name: string): string {
	return name.replace(/_([a-z])/g, (_all, letter: string) => letter.toUpperCase());
}

/** The name of a form field as the person knows it, from the server's `params.field` path. */
export function bankSyncFieldLabel(path: string, translate: Translate): string {
	const { key, index, part } = parseFieldPath(path);
	if (key === 'securityAnswers' && index !== null && part === 'answer') return translate('bank_sync.field_answer_row', { n: index + 1 });
	if (key === 'securityAnswers' && index !== null && part === 'question') return translate('bank_sync.field_question_row', { n: index + 1 });
	const labelKey = FIELD_LABEL_KEYS[camel(key)];
	return labelKey ? translate(labelKey) : path;
}

/** Text of a run failure or note: the client's own text by code with its parameters, else the server's. */
export function bankSyncReasonText(reason: BankSyncReason, translate: Translate): string {
	if (!REASON_CODES.has(reason.code)) return reason.message.trim() || reason.code;
	const text = translate(reason.code, { detail: '', ...reason.params });
	// A failure without detail leaves "()" behind.
	return text.replace(/\s*\(\s*\)/g, '');
}

/** The text of a bank sync API error: client text by code, then the server message, then the generic text. */
export function bankSyncErrorMessage(error: unknown, translate: Translate): string {
	const appError = toAppError(error);
	const code = appError.detail.kind === 'server' ? appError.detail.code : '';
	if (ERROR_CODES.has(code)) {
		const field = appError.field();
		const params: Record<string, string | number> = {};
		for (const [name, value] of Object.entries(appError.params())) {
			if (typeof value === 'string' || typeof value === 'number') params[name] = value;
		}
		if (field) params.field = bankSyncFieldLabel(field, translate);
		return translate(code, params);
	}
	const server = appError.serverMessage();
	if (server && server.trim()) return server;
	const [fallback, params] = appError.messageKey();
	return translate(fallback, params);
}

/**
 * Whether the active cycle changed in a way the history list shows (it started, ended, changed status or finished
 * another run). While it has not, polling the active cycle alone is enough and the history is left alone.
 */
export function activeCycleChanged(before: BankSyncCycle | null, after: BankSyncCycle | null): boolean {
	if (before === null || after === null) return before !== after;
	return (
		before.id !== after.id ||
		before.status !== after.status ||
		before.runsTotal !== after.runsTotal ||
		before.runsSucceeded !== after.runsSucceeded ||
		before.runsFailed !== after.runsFailed
	);
}
