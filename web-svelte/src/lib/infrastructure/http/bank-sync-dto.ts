import {
	parseBackupFrequency,
	parseBankSyncCycleStatus,
	parseBankSyncDisabledReason,
	parseBankSyncRunStatus,
	parseWeekday,
	type BankSyncAttempt,
	type BankSyncConfig,
	type BankSyncConfigSummary,
	type BankSyncCycle,
	type BankSyncCycleDetail,
	type BankSyncCycleRun,
	type BankSyncLastRun,
	type BankSyncOffer,
	type BankSyncProvider,
	type BankSyncReason,
	type BankSyncRun,
	type BankSyncSavePayload,
	type BankSyncSettings,
	type Paged,
	type ProviderField,
	type ProviderFieldKind
} from '#lib/domain';

/* Wire shapes of the bank sync endpoints (snake_case JSON). */

export interface BankSyncSettingsDto {
	enabled: boolean;
	frequency: string;
	weekday?: string | null;
	day_of_month?: number | null;
	time: string;
	timezone: string;
	lookback_days: number;
	max_retries: number;
	retry_delay_minutes: number;
	suspend_after_failures: number;
	next_run_at?: string | null;
	available?: boolean;
}

export interface ReasonDto {
	code: string;
	params?: Record<string, string | number> | null;
	message?: string | null;
}

export interface CycleDto {
	id: string;
	trigger?: string | null;
	triggered_by?: number | null;
	status?: string | null;
	created_at?: string | null;
	started_at?: string | null;
	finished_at?: string | null;
	runs_total?: number;
	runs_succeeded?: number;
	runs_failed?: number;
}

export interface CycleRunDto {
	id: string;
	bank_account_id: number;
	owner_id?: number | null;
	bank_account_alias?: string | null;
	bank_code?: string | null;
	status?: string | null;
	attempt?: number;
	period_from?: string | null;
	period_to?: string | null;
	rows_total?: number;
	rows_inserted?: number;
	rows_duplicated?: number;
	statement_import_id?: number | null;
	failure?: ReasonDto | null;
	created_at?: string | null;
	finished_at?: string | null;
}

export interface PagedDto<T> {
	items?: T[];
	total?: number;
	limit?: number;
	offset?: number;
}

export interface ProviderDto {
	id: string;
	bank_code: string;
	name: string;
	fields?: { key: string; kind: string; required?: boolean; min?: number | null }[];
}

export interface OfferDto {
	providers?: ProviderDto[];
	default_account_suffix?: string | null;
}

export interface LastRunDto {
	id: string;
	status?: string | null;
	created_at?: string | null;
	finished_at?: string | null;
	failure?: ReasonDto | null;
}

export interface ConfigSummaryDto {
	bank_account_id: number;
	provider: string;
	account_suffix?: string | null;
	enabled?: boolean;
	disabled_reason?: string | null;
	disabled_at?: string | null;
	last_run?: LastRunDto | null;
}

export interface ConfigDto extends Omit<ConfigSummaryDto, 'last_run'> {
	consecutive_failures?: number;
	username?: string | null;
	password_set?: boolean;
	api_key_set?: boolean;
	security_questions?: { question: string; answer_set?: boolean }[];
	updated_at?: string | null;
}

export interface AttemptDto {
	attempt: number;
	status?: string | null;
	started_at?: string | null;
	finished_at?: string | null;
	failure?: ReasonDto | null;
	note?: ReasonDto | null;
}

export interface RunDto {
	id: string;
	cycle_id?: string | null;
	status?: string | null;
	attempt?: number;
	max_attempts?: number;
	period_from?: string | null;
	period_to?: string | null;
	rows_total?: number;
	rows_inserted?: number;
	rows_duplicated?: number;
	statement_import_id?: number | null;
	created_at?: string | null;
	finished_at?: string | null;
	next_attempt_at?: string | null;
	failure?: ReasonDto | null;
	note?: ReasonDto | null;
	attempts?: AttemptDto[];
}

export const toBankSyncSettings = (dto: BankSyncSettingsDto): BankSyncSettings => ({
	enabled: dto.enabled,
	frequency: parseBackupFrequency(dto.frequency),
	weekday: parseWeekday(dto.weekday),
	dayOfMonth: dto.day_of_month ?? null,
	time: dto.time,
	timezone: dto.timezone,
	lookbackDays: dto.lookback_days,
	maxRetries: dto.max_retries,
	retryDelayMinutes: dto.retry_delay_minutes,
	suspendAfterFailures: dto.suspend_after_failures,
	nextRunAt: dto.next_run_at ?? null,
	available: dto.available ?? true
});

/** The server derives `next_run_at` and `available`; neither is sent. */
export const fromBankSyncSettings = (settings: BankSyncSettings): Omit<BankSyncSettingsDto, 'next_run_at' | 'available'> => ({
	enabled: settings.enabled,
	frequency: settings.frequency,
	weekday: settings.frequency === 'weekly' ? settings.weekday : null,
	day_of_month: settings.frequency === 'monthly' ? settings.dayOfMonth : null,
	time: settings.time,
	timezone: settings.timezone.trim(),
	lookback_days: settings.lookbackDays,
	max_retries: settings.maxRetries,
	retry_delay_minutes: settings.retryDelayMinutes,
	suspend_after_failures: settings.suspendAfterFailures
});

export const toReason = (dto: ReasonDto | null | undefined): BankSyncReason | null =>
	dto ? { code: dto.code, params: dto.params ?? {}, message: dto.message ?? '' } : null;

export const toCycle = (dto: CycleDto): BankSyncCycle => ({
	id: dto.id,
	trigger: dto.trigger === 'scheduled' ? 'scheduled' : 'manual',
	triggeredBy: dto.triggered_by ?? null,
	status: parseBankSyncCycleStatus(dto.status ?? ''),
	createdAt: dto.created_at ?? '',
	startedAt: dto.started_at ?? null,
	finishedAt: dto.finished_at ?? null,
	runsTotal: dto.runs_total ?? 0,
	runsSucceeded: dto.runs_succeeded ?? 0,
	runsFailed: dto.runs_failed ?? 0
});

export const toCycleRun = (dto: CycleRunDto): BankSyncCycleRun => ({
	id: dto.id,
	bankAccountId: dto.bank_account_id,
	ownerId: dto.owner_id ?? null,
	bankAccountAlias: dto.bank_account_alias ?? '',
	bankCode: dto.bank_code ?? '',
	status: parseBankSyncRunStatus(dto.status ?? ''),
	attempt: dto.attempt ?? 1,
	periodFrom: dto.period_from ?? null,
	periodTo: dto.period_to ?? null,
	rowsTotal: dto.rows_total ?? 0,
	rowsInserted: dto.rows_inserted ?? 0,
	rowsDuplicated: dto.rows_duplicated ?? 0,
	statementImportId: dto.statement_import_id ?? null,
	failure: toReason(dto.failure),
	createdAt: dto.created_at ?? '',
	finishedAt: dto.finished_at ?? null
});

export const toCycleDetail = (dto: { cycle: CycleDto; runs?: CycleRunDto[] }): BankSyncCycleDetail => ({
	cycle: toCycle(dto.cycle),
	runs: (dto.runs ?? []).map(toCycleRun)
});

export const toPaged = <D, T>(dto: PagedDto<D>, map: (item: D) => T): Paged<T> => ({
	items: (dto.items ?? []).map(map),
	total: dto.total ?? 0,
	limit: dto.limit ?? 0,
	offset: dto.offset ?? 0
});

const FIELD_KINDS: ProviderFieldKind[] = ['text', 'secret', 'question_answer_list', 'digits'];

const toProviderField = (dto: NonNullable<ProviderDto['fields']>[number]): ProviderField => ({
	key: dto.key,
	kind: FIELD_KINDS.find((kind) => kind === dto.kind) ?? 'text',
	required: dto.required ?? false,
	min: dto.min ?? null
});

const toProvider = (dto: ProviderDto): BankSyncProvider => ({
	id: dto.id,
	bankCode: dto.bank_code,
	name: dto.name,
	fields: (dto.fields ?? []).map(toProviderField)
});

export const toOffer = (dto: OfferDto): BankSyncOffer => ({
	providers: (dto.providers ?? []).map(toProvider),
	defaultAccountSuffix: dto.default_account_suffix ?? null
});

const toLastRun = (dto: LastRunDto | null | undefined): BankSyncLastRun | null =>
	dto
		? { id: dto.id, status: parseBankSyncRunStatus(dto.status ?? ''), createdAt: dto.created_at ?? '', finishedAt: dto.finished_at ?? null, failure: toReason(dto.failure) }
		: null;

export const toConfigSummary = (dto: ConfigSummaryDto): BankSyncConfigSummary => ({
	bankAccountId: dto.bank_account_id,
	provider: dto.provider,
	accountSuffix: dto.account_suffix ?? '',
	enabled: dto.enabled ?? false,
	disabledReason: parseBankSyncDisabledReason(dto.disabled_reason),
	disabledAt: dto.disabled_at ?? null,
	lastRun: toLastRun(dto.last_run)
});

export const toConfig = (dto: ConfigDto): BankSyncConfig => ({
	bankAccountId: dto.bank_account_id,
	provider: dto.provider,
	accountSuffix: dto.account_suffix ?? '',
	enabled: dto.enabled ?? false,
	disabledReason: parseBankSyncDisabledReason(dto.disabled_reason),
	disabledAt: dto.disabled_at ?? null,
	consecutiveFailures: dto.consecutive_failures ?? 0,
	username: dto.username ?? '',
	passwordSet: dto.password_set ?? false,
	apiKeySet: dto.api_key_set ?? false,
	securityQuestions: (dto.security_questions ?? []).map((item) => ({ question: item.question, answerSet: item.answer_set ?? false })),
	updatedAt: dto.updated_at ?? null
});

/** Blank secrets are already left out of the payload, so the server keeps the stored ones. */
export const fromConfigPayload = (payload: BankSyncSavePayload) => ({
	username: payload.username,
	...(payload.password === undefined ? {} : { password: payload.password }),
	security_answers: payload.securityAnswers,
	account_suffix: payload.accountSuffix,
	enabled: payload.enabled
});

const toAttempt = (dto: AttemptDto): BankSyncAttempt => ({
	attempt: dto.attempt,
	status: dto.status === 'succeeded' ? 'succeeded' : 'failed',
	startedAt: dto.started_at ?? null,
	finishedAt: dto.finished_at ?? null,
	failure: toReason(dto.failure),
	note: toReason(dto.note)
});

export const toRun = (dto: RunDto): BankSyncRun => ({
	id: dto.id,
	cycleId: dto.cycle_id ?? null,
	status: parseBankSyncRunStatus(dto.status ?? ''),
	attempt: dto.attempt ?? 1,
	maxAttempts: dto.max_attempts ?? 1,
	periodFrom: dto.period_from ?? null,
	periodTo: dto.period_to ?? null,
	rowsTotal: dto.rows_total ?? 0,
	rowsInserted: dto.rows_inserted ?? 0,
	rowsDuplicated: dto.rows_duplicated ?? 0,
	statementImportId: dto.statement_import_id ?? null,
	createdAt: dto.created_at ?? '',
	finishedAt: dto.finished_at ?? null,
	nextAttemptAt: dto.next_attempt_at ?? null,
	failure: toReason(dto.failure),
	note: toReason(dto.note),
	attempts: (dto.attempts ?? []).map(toAttempt)
});
