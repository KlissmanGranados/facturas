import { type BackupFrequency, DEFAULT_BACKUP_TIMEZONE, MAX_DAY_OF_MONTH, MIN_DAY_OF_MONTH, type Weekday } from './backup';

/* Automatic bank sync: the admin schedule and cycles, and the per-account automation of a client. */

/** How often the admin view reloads the active cycle. */
export const BANK_SYNC_POLL_INTERVAL_MS = 5_000;
export const BANK_SYNC_PAGE_SIZE = 10;

export const MIN_LOOKBACK_DAYS = 1;
export const MAX_LOOKBACK_DAYS = 31;
export const MIN_MAX_RETRIES = 0;
export const MAX_MAX_RETRIES = 5;
export const MIN_RETRY_DELAY_MINUTES = 1;
export const MAX_RETRY_DELAY_MINUTES = 1440;
export const MIN_SUSPEND_AFTER_FAILURES = 0;
export const MAX_SUSPEND_AFTER_FAILURES = 20;
export const MIN_ACCOUNT_SUFFIX_DIGITS = 4;

/** Global schedule of the sync cycles (one per server). */
export interface BankSyncSettings {
	enabled: boolean;
	frequency: BackupFrequency;
	weekday: Weekday | null;
	dayOfMonth: number | null;
	time: string;
	timezone: string;
	lookbackDays: number;
	maxRetries: number;
	retryDelayMinutes: number;
	/** Consecutive failed runs after which an account is suspended; 0 never suspends. */
	suspendAfterFailures: number;
	nextRunAt: string | null;
	/** False when the server has no queue or payload key: cycles cannot run. */
	available: boolean;
}

export type BankSyncCycleStatus = 'queued' | 'running' | 'completed';
export type BankSyncRunStatus = 'queued' | 'running' | 'retry_scheduled' | 'succeeded' | 'failed';
export type BankSyncAttemptStatus = 'succeeded' | 'failed';
export type BankSyncDisabledReason = 'login_rejected' | 'suspended_after_failures';

/** A failure or note: `code` is the catalog key, `message` the server text in the request language. */
export interface BankSyncReason {
	code: string;
	params: Record<string, string | number>;
	message: string;
}

export interface BankSyncCycle {
	id: string;
	trigger: 'scheduled' | 'manual';
	triggeredBy: number | null;
	status: BankSyncCycleStatus;
	createdAt: string;
	startedAt: string | null;
	finishedAt: string | null;
	runsTotal: number;
	runsSucceeded: number;
	runsFailed: number;
}

/** A run as the admin sees it, inside a cycle. */
export interface BankSyncCycleRun {
	id: string;
	bankAccountId: number;
	ownerId: number | null;
	bankAccountAlias: string;
	bankCode: string;
	status: BankSyncRunStatus;
	attempt: number;
	periodFrom: string | null;
	periodTo: string | null;
	rowsTotal: number;
	rowsInserted: number;
	rowsDuplicated: number;
	statementImportId: number | null;
	failure: BankSyncReason | null;
	createdAt: string;
	finishedAt: string | null;
}

export interface BankSyncCycleDetail {
	cycle: BankSyncCycle;
	runs: BankSyncCycleRun[];
}

export interface Paged<T> {
	items: T[];
	total: number;
	limit: number;
	offset: number;
}

export type ProviderFieldKind = 'text' | 'secret' | 'question_answer_list' | 'digits';

export interface ProviderField {
	key: string;
	kind: ProviderFieldKind;
	required: boolean;
	min: number | null;
}

export interface BankSyncProvider {
	id: string;
	bankCode: string;
	name: string;
	fields: ProviderField[];
}

/** What the server offers for one bank account; no providers means the feature is not offered. */
export interface BankSyncOffer {
	providers: BankSyncProvider[];
	defaultAccountSuffix: string | null;
}

export interface BankSyncLastRun {
	id: string;
	status: BankSyncRunStatus;
	createdAt: string;
	finishedAt: string | null;
	failure: BankSyncReason | null;
}

/** One row of the account-wide list: enough for the status indicator. */
export interface BankSyncConfigSummary {
	bankAccountId: number;
	provider: string;
	accountSuffix: string;
	enabled: boolean;
	disabledReason: BankSyncDisabledReason | null;
	disabledAt: string | null;
	lastRun: BankSyncLastRun | null;
}

export interface SecurityQuestionView {
	question: string;
	answerSet: boolean;
}

/** The saved configuration; secrets are never returned, only whether they are set. */
export interface BankSyncConfig {
	bankAccountId: number;
	provider: string;
	accountSuffix: string;
	enabled: boolean;
	disabledReason: BankSyncDisabledReason | null;
	disabledAt: string | null;
	consecutiveFailures: number;
	username: string;
	passwordSet: boolean;
	/** Binance only: the API key is stored (never returned). */
	apiKeySet: boolean;
	securityQuestions: SecurityQuestionView[];
	updatedAt: string | null;
}

export interface BankSyncAttempt {
	attempt: number;
	status: BankSyncAttemptStatus;
	startedAt: string | null;
	finishedAt: string | null;
	failure: BankSyncReason | null;
	note: BankSyncReason | null;
}

export interface BankSyncRun {
	id: string;
	cycleId: string | null;
	status: BankSyncRunStatus;
	attempt: number;
	maxAttempts: number;
	periodFrom: string | null;
	periodTo: string | null;
	rowsTotal: number;
	rowsInserted: number;
	rowsDuplicated: number;
	statementImportId: number | null;
	createdAt: string;
	finishedAt: string | null;
	nextAttemptAt: string | null;
	failure: BankSyncReason | null;
	note: BankSyncReason | null;
	attempts: BankSyncAttempt[];
}

/* Settings */

export function defaultBankSyncSettings(): BankSyncSettings {
	return {
		enabled: false,
		frequency: 'daily',
		weekday: null,
		dayOfMonth: null,
		time: '02:00',
		timezone: DEFAULT_BACKUP_TIMEZONE,
		lookbackDays: 3,
		maxRetries: 2,
		retryDelayMinutes: 15,
		suspendAfterFailures: 3,
		nextRunAt: null,
		available: true
	};
}

const TIME_PATTERN = /^([01]\d|2[0-3]):[0-5]\d$/;

function outside(value: number, min: number, max: number): boolean {
	return !Number.isInteger(value) || value < min || value > max;
}

/** i18n key of the first problem the server would reject (same ranges), or null. */
export function validateBankSyncSettings(settings: BankSyncSettings): string | null {
	if (settings.frequency === 'weekly' && settings.weekday === null) return 'bank_sync.err_weekday';
	if (settings.frequency === 'monthly') {
		const day = settings.dayOfMonth;
		if (day === null || outside(day, MIN_DAY_OF_MONTH, MAX_DAY_OF_MONTH)) return 'bank_sync.err_day_of_month';
	}
	if (!TIME_PATTERN.test(settings.time)) return 'bank_sync.err_time';
	if (settings.timezone.trim() === '') return 'bank_sync.err_timezone';
	if (outside(settings.lookbackDays, MIN_LOOKBACK_DAYS, MAX_LOOKBACK_DAYS)) return 'bank_sync.err_lookback';
	if (outside(settings.maxRetries, MIN_MAX_RETRIES, MAX_MAX_RETRIES)) return 'bank_sync.err_retries';
	if (outside(settings.retryDelayMinutes, MIN_RETRY_DELAY_MINUTES, MAX_RETRY_DELAY_MINUTES)) return 'bank_sync.err_retry_delay';
	if (outside(settings.suspendAfterFailures, MIN_SUSPEND_AFTER_FAILURES, MAX_SUSPEND_AFTER_FAILURES)) return 'bank_sync.err_suspend';
	return null;
}

/* Cycles */

export function isCycleActive(cycle: BankSyncCycle | null): boolean {
	return cycle !== null && (cycle.status === 'queued' || cycle.status === 'running');
}

/** Runs that reached a final state in the cycle so far. */
export function cycleRunsDone(cycle: BankSyncCycle): number {
	return Math.min(cycle.runsSucceeded + cycle.runsFailed, cycle.runsTotal);
}

/** Milliseconds until the next reload of the active cycle; null when none is active. */
export function nextCycleReloadIn(active: BankSyncCycle | null, sinceLastReloadMs: number): number | null {
	return isCycleActive(active) ? Math.max(BANK_SYNC_POLL_INTERVAL_MS - sinceLastReloadMs, 0) : null;
}

/* Runs */

export const BANK_SYNC_RUN_STATUSES: readonly BankSyncRunStatus[] = ['queued', 'running', 'retry_scheduled', 'succeeded', 'failed'];

/** `failed` also stands for any status this client does not know. */
export function parseBankSyncRunStatus(value: string): BankSyncRunStatus {
	const lower = value.trim().toLowerCase();
	return BANK_SYNC_RUN_STATUSES.find((status) => status === lower) ?? 'failed';
}

export function parseBankSyncCycleStatus(value: string): BankSyncCycleStatus {
	const lower = value.trim().toLowerCase();
	return lower === 'queued' || lower === 'running' ? lower : 'completed';
}

export function parseBankSyncDisabledReason(value: string | null | undefined): BankSyncDisabledReason | null {
	const lower = (value ?? '').trim().toLowerCase();
	return lower === 'login_rejected' || lower === 'suspended_after_failures' ? lower : null;
}

/** A run still moving: queued, running or waiting for its next attempt. */
export function isRunInProgress(status: BankSyncRunStatus): boolean {
	return status !== 'succeeded' && status !== 'failed';
}

/* Per-account automation */

export type BankSyncIndicator = 'active' | 'paused' | 'login_rejected' | 'suspended' | 'not_configured';

/** What the status indicator of a bank account shows. */
export function bankSyncIndicator(config: Pick<BankSyncConfigSummary, 'enabled' | 'disabledReason'> | null): BankSyncIndicator {
	if (config === null) return 'not_configured';
	if (config.disabledReason === 'login_rejected') return 'login_rejected';
	if (config.disabledReason === 'suspended_after_failures') return 'suspended';
	return config.enabled ? 'active' : 'paused';
}

/** The provider whose bank code matches the account's, when the server offers one. */
export function providerFor(offer: BankSyncOffer | undefined, bankCode: string): BankSyncProvider | null {
	return offer?.providers.find((provider) => provider.bankCode === bankCode.trim()) ?? offer?.providers[0] ?? null;
}

/** Key of the account's field in the form (`username`, `password`, `securityAnswers`, `accountSuffix`). */
export const FIELD_USERNAME = 'username';
export const FIELD_PASSWORD = 'password';
export const FIELD_SECURITY_ANSWERS = 'securityAnswers';
export const FIELD_ACCOUNT_SUFFIX = 'accountSuffix';
/** Binance: the key travels as the canonical `username` and the secret as `password`, so the draft holds them there. */
export const FIELD_API_KEY = 'apiKey';
export const FIELD_API_SECRET = 'apiSecret';

export interface SecurityAnswerDraft {
	question: string;
	/** Typed answer; empty keeps the stored one. */
	answer: string;
	/** An answer is already stored for this question. */
	answerSet: boolean;
}

/** The form state: secrets are typed here and never prefilled. */
export interface BankSyncDraft {
	username: string;
	password: string;
	securityAnswers: SecurityAnswerDraft[];
	accountSuffix: string;
	enabled: boolean;
}

/** The saved facts the form needs to know about secrets. */
export interface BankSyncSaved {
	/** The password, or the Binance API secret, is stored. */
	passwordSet: boolean;
	/** Binance: the API key is stored. */
	apiKeySet?: boolean;
}

export function emptySecurityAnswer(): SecurityAnswerDraft {
	return { question: '', answer: '', answerSet: false };
}

export function emptyBankSyncDraft(defaultSuffix: string | null): BankSyncDraft {
	return { username: '', password: '', securityAnswers: [emptySecurityAnswer()], accountSuffix: defaultSuffix ?? '', enabled: true };
}

export function draftFromConfig(config: BankSyncConfig): BankSyncDraft {
	return {
		username: config.username,
		password: '',
		securityAnswers: config.securityQuestions.map((item) => ({ question: item.question, answer: '', answerSet: item.answerSet })),
		accountSuffix: config.accountSuffix,
		enabled: config.enabled
	};
}

/** A deep-enough copy to edit without touching the original. */
export function cloneDraft(draft: BankSyncDraft): BankSyncDraft {
	return { ...draft, securityAnswers: draft.securityAnswers.map((item) => ({ ...item })) };
}

export function sameBankSyncDraft(a: BankSyncDraft, b: BankSyncDraft): boolean {
	return (
		a.username === b.username &&
		a.password === b.password &&
		a.accountSuffix === b.accountSuffix &&
		a.enabled === b.enabled &&
		a.securityAnswers.length === b.securityAnswers.length &&
		a.securityAnswers.every((item, i) => item.question === b.securityAnswers[i].question && item.answer === b.securityAnswers[i].answer)
	);
}

function untouchedAnswer(row: SecurityAnswerDraft): boolean {
	return row.question.trim() === '' && row.answer.trim() === '' && !row.answerSet;
}

/** The i18n key and the form field of the first problem, or null. Required secrets only count while none is stored. */
export function validateBankSyncDraft(
	draft: BankSyncDraft,
	fields: ProviderField[],
	saved: BankSyncSaved
): { field: string; key: string } | null {
	for (const field of fields) {
		if (field.kind === 'question_answer_list') {
			const rows = draft.securityAnswers.filter((row) => !untouchedAnswer(row));
			if (field.required && rows.length === 0) return { field: field.key, key: 'bank_sync.err_questions_required' };
			for (const [index, row] of draft.securityAnswers.entries()) {
				if (row.question.trim() === '') return { field: `${field.key}[${index}].question`, key: 'bank_sync.err_question_required' };
				if (row.answer.trim() === '' && !row.answerSet) return { field: `${field.key}[${index}].answer`, key: 'bank_sync.err_answer_required' };
			}
		} else if (field.kind === 'digits') {
			const value = draft.accountSuffix.trim();
			const min = field.min ?? MIN_ACCOUNT_SUFFIX_DIGITS;
			if (value === '' ? field.required : !/^\d+$/.test(value) || value.length < min) return { field: field.key, key: 'bank_sync.err_suffix' };
		} else if (field.kind === 'secret' && field.key === FIELD_API_KEY) {
			if (field.required && draft.username.trim() === '' && !saved.apiKeySet) return { field: field.key, key: 'bank_sync.err_api_key_required' };
		} else if (field.kind === 'secret' && field.key === FIELD_API_SECRET) {
			if (field.required && draft.password === '' && !saved.passwordSet) return { field: field.key, key: 'bank_sync.err_api_secret_required' };
		} else if (field.kind === 'secret') {
			if (field.required && draft.password === '' && !saved.passwordSet) return { field: field.key, key: 'bank_sync.err_password_required' };
		} else if (field.required && draft.username.trim() === '') return { field: field.key, key: 'bank_sync.err_username_required' };
	}
	return null;
}

/** Wire-ready body of the save: a blank password or answer is left out so the stored one is kept, and an untouched
 * row (no question, no answer, none stored) is dropped, so a provider without questions sends none. */
export interface BankSyncSavePayload {
	username: string;
	password?: string;
	securityAnswers: { question: string; answer?: string }[];
	accountSuffix: string;
	enabled: boolean;
}

export function buildBankSyncPayload(draft: BankSyncDraft): BankSyncSavePayload {
	const payload: BankSyncSavePayload = {
		username: draft.username.trim(),
		securityAnswers: draft.securityAnswers.filter((row) => !untouchedAnswer(row)).map((row) => {
			const question = row.question.trim();
			return row.answer.trim() === '' ? { question } : { question, answer: row.answer };
		}),
		accountSuffix: draft.accountSuffix.trim(),
		enabled: draft.enabled
	};
	if (draft.password !== '') payload.password = draft.password;
	return payload;
}

/** `securityAnswers[2].answer` → `securityAnswers`, with the row index when there is one. */
export function parseFieldPath(path: string): { key: string; index: number | null; part: string | null } {
	const match = /^([A-Za-z]+)(?:\[(\d+)\](?:\.([A-Za-z]+))?)?$/.exec(path.trim());
	if (!match) return { key: path.trim(), index: null, part: null };
	return { key: match[1], index: match[2] === undefined ? null : Number(match[2]), part: match[3] ?? null };
}

/** What the bank accounts list knows about the automation of one account the server offers it for. */
export interface BankSyncAccountInfo {
	provider: BankSyncProvider;
	defaultAccountSuffix: string | null;
	/** The saved configuration summary; null while the account is not set up. */
	config: BankSyncConfigSummary | null;
}
