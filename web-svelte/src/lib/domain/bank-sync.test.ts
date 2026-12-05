import { describe, expect, it } from 'vitest';
import {
	bankSyncIndicator,
	buildBankSyncPayload,
	cycleRunsDone,
	defaultBankSyncSettings,
	draftFromConfig,
	emptyBankSyncDraft,
	isCycleActive,
	nextCycleReloadIn,
	parseBankSyncRunStatus,
	parseFieldPath,
	sameBankSyncDraft,
	validateBankSyncDraft,
	validateBankSyncSettings,
	type BankSyncConfig,
	type BankSyncCycle,
	type ProviderField
} from './bank-sync';

const cycle = (patch: Partial<BankSyncCycle> = {}): BankSyncCycle => ({
	id: 'c1',
	trigger: 'manual',
	triggeredBy: 1,
	status: 'running',
	createdAt: '2026-11-27T10:00:00Z',
	startedAt: null,
	finishedAt: null,
	runsTotal: 4,
	runsSucceeded: 1,
	runsFailed: 1,
	...patch
});

const FIELDS: ProviderField[] = [
	{ key: 'username', kind: 'text', required: true, min: null },
	{ key: 'password', kind: 'secret', required: true, min: null },
	{ key: 'securityAnswers', kind: 'question_answer_list', required: true, min: 1 },
	{ key: 'accountSuffix', kind: 'digits', required: true, min: 4 }
];

const config: BankSyncConfig = {
	bankAccountId: 4,
	provider: 'banesco',
	accountSuffix: '4508',
	enabled: false,
	disabledReason: 'login_rejected',
	disabledAt: null,
	consecutiveFailures: 0,
	username: 'ana',
	passwordSet: true,
	apiKeySet: false,
	securityQuestions: [{ question: 'Mascota', answerSet: true }],
	updatedAt: null
};

describe('bank sync settings', () => {
	it('start valid and mirror the server ranges', () => {
		expect(validateBankSyncSettings(defaultBankSyncSettings())).toBeNull();
		const base = defaultBankSyncSettings();
		expect(validateBankSyncSettings({ ...base, frequency: 'weekly' })).toBe('bank_sync.err_weekday');
		expect(validateBankSyncSettings({ ...base, frequency: 'monthly', dayOfMonth: 29 })).toBe('bank_sync.err_day_of_month');
		expect(validateBankSyncSettings({ ...base, time: '24:00' })).toBe('bank_sync.err_time');
		expect(validateBankSyncSettings({ ...base, timezone: ' ' })).toBe('bank_sync.err_timezone');
		expect(validateBankSyncSettings({ ...base, lookbackDays: 0 })).toBe('bank_sync.err_lookback');
		expect(validateBankSyncSettings({ ...base, lookbackDays: 32 })).toBe('bank_sync.err_lookback');
		expect(validateBankSyncSettings({ ...base, maxRetries: 6 })).toBe('bank_sync.err_retries');
		expect(validateBankSyncSettings({ ...base, retryDelayMinutes: 1441 })).toBe('bank_sync.err_retry_delay');
		expect(validateBankSyncSettings({ ...base, suspendAfterFailures: 21 })).toBe('bank_sync.err_suspend');
	});

	it('accept 0 as never suspend and no retries', () => {
		expect(validateBankSyncSettings({ ...defaultBankSyncSettings(), suspendAfterFailures: 0, maxRetries: 0 })).toBeNull();
	});
});

describe('bank sync cycles', () => {
	it('are active while queued or running, with progress and polling only then', () => {
		expect(isCycleActive(cycle())).toBe(true);
		expect(isCycleActive(cycle({ status: 'queued' }))).toBe(true);
		expect(isCycleActive(cycle({ status: 'completed' }))).toBe(false);
		expect(isCycleActive(null)).toBe(false);
		expect(cycleRunsDone(cycle())).toBe(2);
		expect(nextCycleReloadIn(cycle(), 1_000)).toBe(4_000);
		expect(nextCycleReloadIn(cycle(), 9_000)).toBe(0);
		expect(nextCycleReloadIn(null, 0)).toBeNull();
		expect(nextCycleReloadIn(cycle({ status: 'completed' }), 0)).toBeNull();
	});

	it('map unknown run statuses to failed', () => {
		expect(parseBankSyncRunStatus('Retry_Scheduled')).toBe('retry_scheduled');
		expect(parseBankSyncRunStatus('mystery')).toBe('failed');
	});
});

describe('bank sync indicator', () => {
	it('tells configured, paused, rejected, suspended and missing apart', () => {
		expect(bankSyncIndicator(null)).toBe('not_configured');
		expect(bankSyncIndicator({ enabled: true, disabledReason: null })).toBe('active');
		expect(bankSyncIndicator({ enabled: false, disabledReason: null })).toBe('paused');
		expect(bankSyncIndicator({ enabled: false, disabledReason: 'login_rejected' })).toBe('login_rejected');
		expect(bankSyncIndicator({ enabled: false, disabledReason: 'suspended_after_failures' })).toBe('suspended');
	});
});

describe('bank sync form', () => {
	it('prefills the suffix of a new draft and never the secrets of a saved one', () => {
		expect(emptyBankSyncDraft('4508')).toMatchObject({ accountSuffix: '4508', password: '', enabled: true });
		const draft = draftFromConfig(config);
		expect(draft.password).toBe('');
		expect(draft.securityAnswers).toEqual([{ question: 'Mascota', answer: '', answerSet: true }]);
	});

	it('requires the secrets only while none is stored', () => {
		const empty = emptyBankSyncDraft('4508');
		expect(validateBankSyncDraft(empty, FIELDS, { passwordSet: false })).toEqual({ field: 'username', key: 'bank_sync.err_username_required' });
		const named = { ...empty, username: 'ana' };
		expect(validateBankSyncDraft(named, FIELDS, { passwordSet: false })).toEqual({ field: 'password', key: 'bank_sync.err_password_required' });
		const withPassword = { ...named, password: 'x' };
		expect(validateBankSyncDraft(withPassword, FIELDS, { passwordSet: false })).toEqual({ field: 'securityAnswers', key: 'bank_sync.err_questions_required' });
		const noQuestion = { ...withPassword, securityAnswers: [{ question: '', answer: 'Rex', answerSet: false }] };
		expect(validateBankSyncDraft(noQuestion, FIELDS, { passwordSet: false })).toEqual({ field: 'securityAnswers[0].question', key: 'bank_sync.err_question_required' });
		const asked = { ...withPassword, securityAnswers: [{ question: 'Mascota', answer: '', answerSet: false }] };
		expect(validateBankSyncDraft(asked, FIELDS, { passwordSet: false })).toEqual({ field: 'securityAnswers[0].answer', key: 'bank_sync.err_answer_required' });
		// A stored password and a stored answer stay valid when left blank.
		const saved = draftFromConfig(config);
		expect(validateBankSyncDraft(saved, FIELDS, { passwordSet: true })).toBeNull();
	});

	it('checks the digits field against its minimum', () => {
		const ok = draftFromConfig(config);
		expect(validateBankSyncDraft({ ...ok, accountSuffix: '45' }, FIELDS, { passwordSet: true })).toEqual({ field: 'accountSuffix', key: 'bank_sync.err_suffix' });
		expect(validateBankSyncDraft({ ...ok, accountSuffix: '45a8' }, FIELDS, { passwordSet: true })?.field).toBe('accountSuffix');
		expect(validateBankSyncDraft({ ...ok, accountSuffix: '4508' }, FIELDS, { passwordSet: true })).toBeNull();
	});

	it('omits a blank password and blank answers from the payload so the stored ones are kept', () => {
		const draft = { ...draftFromConfig(config), securityAnswers: [{ question: ' Mascota ', answer: '', answerSet: true }, { question: 'Madre', answer: 'Rosa', answerSet: false }] };
		expect(buildBankSyncPayload(draft)).toEqual({
			username: 'ana',
			securityAnswers: [{ question: 'Mascota' }, { question: 'Madre', answer: 'Rosa' }],
			accountSuffix: '4508',
			enabled: false
		});
		expect(buildBankSyncPayload({ ...draft, password: 'nueva' }).password).toBe('nueva');
	});

	it('configures Mercantil from its dynamic fields and keeps saved secrets when editing', () => {
		const mercantilFields: ProviderField[] = [
			{ key: 'username', kind: 'text', required: true, min: null },
			{ key: 'password', kind: 'secret', required: true, min: null },
			{ key: 'securityAnswers', kind: 'question_answer_list', required: true, min: 1 },
			{ key: 'accountSuffix', kind: 'digits', required: true, min: 4 }
		];
		const mercantilConfig = { ...config, provider: 'mercantil' };
		const saved = draftFromConfig(mercantilConfig);
		expect(validateBankSyncDraft(saved, mercantilFields, { passwordSet: true })).toBeNull();
		expect(buildBankSyncPayload(saved)).toEqual({
			username: 'ana',
			securityAnswers: [{ question: 'Mascota' }],
			accountSuffix: '4508',
			enabled: false
		});
		expect(validateBankSyncDraft(emptyBankSyncDraft('4508'), mercantilFields, { passwordSet: false })).toEqual({
			field: 'username',
			key: 'bank_sync.err_username_required'
		});
	});

	it('validates and saves a provider without security questions with no answers', () => {
		const bdvFields = FIELDS.filter((field) => field.kind !== 'question_answer_list');
		const draft = { ...emptyBankSyncDraft('8348'), username: ' ana ', password: 'secreta' };
		expect(validateBankSyncDraft(draft, bdvFields, { passwordSet: false })).toBeNull();
		expect(validateBankSyncDraft({ ...draft, password: '' }, bdvFields, { passwordSet: false })).toEqual({ field: 'password', key: 'bank_sync.err_password_required' });
		expect(buildBankSyncPayload(draft)).toEqual({ username: 'ana', password: 'secreta', securityAnswers: [], accountSuffix: '8348', enabled: true });
		// Editing a saved configuration without questions keeps the password.
		const saved = draftFromConfig({ ...config, securityQuestions: [] });
		expect(validateBankSyncDraft(saved, bdvFields, { passwordSet: true })).toBeNull();
		expect(buildBankSyncPayload(saved)).toEqual({ username: 'ana', securityAnswers: [], accountSuffix: '4508', enabled: false });
	});

	it('detects changes, typed secrets included', () => {
		const saved = draftFromConfig(config);
		expect(sameBankSyncDraft(saved, structuredClone(saved))).toBe(true);
		expect(sameBankSyncDraft(saved, { ...saved, password: 'x' })).toBe(false);
		expect(sameBankSyncDraft(saved, { ...saved, securityAnswers: [...saved.securityAnswers, { question: 'b', answer: '', answerSet: false }] })).toBe(false);
	});

	it('parses the field path of a 422', () => {
		expect(parseFieldPath('securityAnswers[2].answer')).toEqual({ key: 'securityAnswers', index: 2, part: 'answer' });
		expect(parseFieldPath('accountSuffix')).toEqual({ key: 'accountSuffix', index: null, part: null });
	});
});

describe('Binance sync form', () => {
	const binance: ProviderField[] = [
		{ key: 'apiKey', kind: 'secret', required: true, min: null },
		{ key: 'apiSecret', kind: 'secret', required: true, min: null }
	];

	it('requires the key and the secret only while none is stored', () => {
		const empty = emptyBankSyncDraft(null);
		expect(validateBankSyncDraft(empty, binance, { passwordSet: false, apiKeySet: false })).toEqual({ field: 'apiKey', key: 'bank_sync.err_api_key_required' });
		expect(validateBankSyncDraft({ ...empty, username: 'K' }, binance, { passwordSet: false, apiKeySet: false })).toEqual({ field: 'apiSecret', key: 'bank_sync.err_api_secret_required' });
		expect(validateBankSyncDraft(empty, binance, { passwordSet: true, apiKeySet: true })).toBeNull();
	});
});
