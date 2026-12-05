import { describe, expect, it } from 'vitest';
import { buildBankSyncPayload, defaultBankSyncSettings, emptyBankSyncDraft } from '#lib/domain';
import { HttpApi } from './api';

interface Call {
	url: string;
	method: string;
	body: unknown;
}

function fakeServer(status: number, body: unknown) {
	const calls: Call[] = [];
	const fetcher = (async (input: RequestInfo | URL, init?: RequestInit) => {
		calls.push({ url: String(input), method: init?.method ?? 'GET', body: typeof init?.body === 'string' ? JSON.parse(init.body) : init?.body });
		return new Response(JSON.stringify(body), { status });
	}) as typeof fetch;
	return { calls, api: new HttpApi('http://h', fetcher) };
}

const ROOT = 'http://h/api/v1';
const cycleDto = { id: 'c1', trigger: 'manual', triggered_by: 1, status: 'running', created_at: '2026-11-27T10:00:00Z', started_at: '2026-11-27T10:00:01Z', finished_at: null, runs_total: 3, runs_succeeded: 1, runs_failed: 0 };
const cycle = { id: 'c1', trigger: 'manual', triggeredBy: 1, status: 'running', createdAt: '2026-11-27T10:00:00Z', startedAt: '2026-11-27T10:00:01Z', finishedAt: null, runsTotal: 3, runsSucceeded: 1, runsFailed: 0 };

describe('HttpApi bank sync (admin)', () => {
	it('reads and saves the settings without next_run_at or available', async () => {
		const dto = { enabled: true, frequency: 'weekly', weekday: 'friday', day_of_month: null, time: '03:30', timezone: 'America/Caracas', lookback_days: 5, max_retries: 1, retry_delay_minutes: 10, suspend_after_failures: 0, next_run_at: '2026-11-28T07:30:00Z', available: false };
		const { api, calls } = fakeServer(200, dto);
		const settings = await api.getBankSyncSettings();
		expect(settings).toMatchObject({ enabled: true, frequency: 'weekly', weekday: 'friday', lookbackDays: 5, maxRetries: 1, retryDelayMinutes: 10, suspendAfterFailures: 0, nextRunAt: '2026-11-28T07:30:00Z', available: false });
		await api.putBankSyncSettings({ ...defaultBankSyncSettings(), frequency: 'daily', weekday: 'friday', dayOfMonth: 4 });
		expect(calls[1]).toMatchObject({ url: `${ROOT}/admin/bank-sync/settings`, method: 'PUT' });
		expect(calls[1].body).toEqual({ enabled: false, frequency: 'daily', weekday: null, day_of_month: null, time: '02:00', timezone: 'America/Caracas', lookback_days: 3, max_retries: 2, retry_delay_minutes: 15, suspend_after_failures: 3 });
	});

	it('triggers, lists and reads cycles', async () => {
		const trigger = fakeServer(202, cycleDto);
		expect(await trigger.api.triggerBankSyncCycle()).toEqual(cycle);
		expect(trigger.calls[0]).toMatchObject({ url: `${ROOT}/admin/bank-sync/cycles`, method: 'POST' });

		const list = fakeServer(200, { items: [cycleDto], total: 11, limit: 10, offset: 10 });
		expect(await list.api.listBankSyncCycles(10, 10)).toEqual({ items: [cycle], total: 11, limit: 10, offset: 10 });
		expect(list.calls[0].url).toBe(`${ROOT}/admin/bank-sync/cycles?limit=10&offset=10`);

		expect(await fakeServer(200, null).api.activeBankSyncCycle()).toBeNull();
		expect(await fakeServer(200, cycleDto).api.activeBankSyncCycle()).toEqual(cycle);
	});

	it('reads a cycle with its runs and failures', async () => {
		const run = { id: 'r1', bank_account_id: 4, owner_id: 2, bank_account_alias: 'Banesco', bank_code: '0134', status: 'failed', attempt: 2, period_from: '2026-11-24', period_to: '2026-11-27', rows_total: 0, rows_inserted: 0, rows_duplicated: 0, statement_import_id: null, failure: { code: 'bank_sync.run.timeout', params: { detail: 'lento' }, message: 'tardó' }, created_at: '2026-11-27T10:00:00Z', finished_at: null };
		const { api, calls } = fakeServer(200, { cycle: cycleDto, runs: [run] });
		const detail = await api.getBankSyncCycle('c1');
		expect(calls[0].url).toBe(`${ROOT}/admin/bank-sync/cycles/c1`);
		expect(detail.runs[0]).toMatchObject({ bankAccountId: 4, bankAccountAlias: 'Banesco', status: 'failed', failure: { code: 'bank_sync.run.timeout', params: { detail: 'lento' }, message: 'tardó' } });
	});

	it('keeps the error params so a 422 can name its field', async () => {
		const { api } = fakeServer(422, { error: { code: 'bank_sync.settings_invalid', message: 'x', params: { field: 'time' } } });
		const error = await api.putBankSyncSettings(defaultBankSyncSettings()).catch((e) => e);
		expect(error.field()).toBe('time');
	});
});

describe('HttpApi bank sync (client)', () => {
	const BASE = `${ROOT}/accounts/2`;

	it('lists the configs and the offer of a bank account', async () => {
		const configs = fakeServer(200, [{ bank_account_id: 4, provider: 'banesco', account_suffix: '4508', enabled: false, disabled_reason: 'login_rejected', disabled_at: '2026-11-26T10:00:00Z', last_run: { id: 'r', status: 'failed', created_at: '2026-11-26T09:00:00Z', finished_at: null, failure: null } }]);
		expect(await configs.api.listBankSyncConfigs(2)).toMatchObject([{ bankAccountId: 4, enabled: false, disabledReason: 'login_rejected', lastRun: { status: 'failed' } }]);
		expect(configs.calls[0].url).toBe(`${BASE}/bank-sync/configs`);

		const offer = fakeServer(200, { providers: [{ id: 'mercantil', bank_code: '0105', name: 'Mercantil', fields: [{ key: 'username', kind: 'text', required: true, min: null }, { key: 'password', kind: 'secret', required: true, min: null }, { key: 'securityAnswers', kind: 'question_answer_list', required: true, min: 1 }, { key: 'accountSuffix', kind: 'digits', required: true, min: 4 }] }], default_account_suffix: '4508' });
		expect(await offer.api.getBankSyncOffer(2, 4)).toEqual({
			providers: [{ id: 'mercantil', bankCode: '0105', name: 'Mercantil', fields: [{ key: 'username', kind: 'text', required: true, min: null }, { key: 'password', kind: 'secret', required: true, min: null }, { key: 'securityAnswers', kind: 'question_answer_list', required: true, min: 1 }, { key: 'accountSuffix', kind: 'digits', required: true, min: 4 }] }],
			defaultAccountSuffix: '4508'
		});
		expect(offer.calls[0].url).toBe(`${BASE}/bank-accounts/4/sync/providers`);
	});

	it('maps api_key_set and sends the Binance key and secret as the canonical username/password, leaving blanks out', async () => {
		const view = { bank_account_id: 5, provider: 'binance', account_suffix: 'USDT', enabled: true, username: '', password_set: true, api_key_set: true, security_questions: [] };
		const { api, calls } = fakeServer(200, view);
		expect(await api.getBankSyncConfig(2, 5)).toMatchObject({ provider: 'binance', username: '', apiKeySet: true, passwordSet: true });
		await api.putBankSyncConfig(2, 5, buildBankSyncPayload({ ...emptyBankSyncDraft(null), username: ' KEY ', password: 'SECRET' }));
		expect(calls[1].body).toMatchObject({ username: 'KEY', password: 'SECRET' });
		await api.putBankSyncConfig(2, 5, buildBankSyncPayload({ ...emptyBankSyncDraft(null), username: '', password: '' }));
		expect(calls[2].body).toEqual({ username: '', security_answers: [], account_suffix: '', enabled: true });
	});

	it('reads, saves and toggles the config with snake_case bodies and no blank secrets', async () => {
		const view = { bank_account_id: 4, provider: 'banesco', account_suffix: '4508', enabled: true, disabled_reason: null, disabled_at: null, consecutive_failures: 1, username: 'ana', password_set: true, security_questions: [{ question: 'Mascota', answer_set: true }], updated_at: '2026-11-27T10:00:00Z' };
		const { api, calls } = fakeServer(200, view);
		expect(await api.getBankSyncConfig(2, 4)).toMatchObject({ username: 'ana', passwordSet: true, consecutiveFailures: 1, securityQuestions: [{ question: 'Mascota', answerSet: true }] });
		expect(await fakeServer(200, null).api.getBankSyncConfig(2, 4)).toBeNull();

		const draft = { ...emptyBankSyncDraft('4508'), username: 'ana', securityAnswers: [{ question: 'Mascota', answer: '', answerSet: true }] };
		await api.putBankSyncConfig(2, 4, buildBankSyncPayload(draft));
		expect(calls[1]).toMatchObject({ url: `${BASE}/bank-accounts/4/sync`, method: 'PUT' });
		expect(calls[1].body).toEqual({ username: 'ana', security_answers: [{ question: 'Mascota' }], account_suffix: '4508', enabled: true });

		await api.enableBankSync(2, 4);
		await api.disableBankSync(2, 4);
		expect(calls.slice(2).map((call) => [call.method, call.url])).toEqual([
			['POST', `${BASE}/bank-accounts/4/sync/enable`],
			['POST', `${BASE}/bank-accounts/4/sync/disable`]
		]);
	});

	it('lists the runs with their attempts and notes', async () => {
		const body = {
			items: [{ id: 'r1', cycle_id: 'c1', status: 'retry_scheduled', attempt: 2, max_attempts: 3, period_from: '2026-11-24', period_to: '2026-11-27', rows_total: 0, rows_inserted: 0, rows_duplicated: 0, statement_import_id: null, created_at: '2026-11-27T10:00:00Z', finished_at: null, next_attempt_at: '2026-11-27T14:15:00Z', failure: null, note: { code: 'bank_sync.retry_scheduled', params: { attempt: 2, attempts: 3, retry_at: '14:15' }, message: 'x' }, attempts: [{ attempt: 1, status: 'failed', started_at: '2026-11-27T10:00:01Z', finished_at: '2026-11-27T10:01:00Z', failure: { code: 'bank_sync.run.timeout', params: {}, message: 'm' }, note: null }] }],
			total: 1,
			limit: 10,
			offset: 0
		};
		const { api, calls } = fakeServer(200, body);
		const page = await api.listBankSyncRuns(2, 4, 10, 0);
		expect(calls[0].url).toBe(`${BASE}/bank-accounts/4/sync/runs?limit=10&offset=0`);
		expect(page.total).toBe(1);
		expect(page.items[0]).toMatchObject({ status: 'retry_scheduled', attempt: 2, maxAttempts: 3, nextAttemptAt: '2026-11-27T14:15:00Z', note: { code: 'bank_sync.retry_scheduled' }, attempts: [{ attempt: 1, status: 'failed', failure: { code: 'bank_sync.run.timeout' } }] });
	});
});
