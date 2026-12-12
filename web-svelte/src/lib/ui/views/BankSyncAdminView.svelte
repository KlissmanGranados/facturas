<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { onDestroy, untrack } from 'svelte';
	import {
		BACKUP_FREQUENCIES,
		BANK_SYNC_PAGE_SIZE,
		COMMON_TIMEZONES,
		cycleRunsDone,
		defaultBankSyncSettings,
		displayLocalTimestamp,
		isCycleActive,
		MAX_DAY_OF_MONTH,
		MAX_LOOKBACK_DAYS,
		MAX_MAX_RETRIES,
		MAX_RETRY_DELAY_MINUTES,
		MAX_SUSPEND_AFTER_FAILURES,
		nextCycleReloadIn,
		validateBankSyncSettings,
		WEEKDAYS,
		type BankSyncCycle,
		type BankSyncSettings,
		type Weekday
	} from '#lib/domain';
	import { activeCycleChanged, bankSyncErrorMessage } from '#lib/application/bank-sync';
	import { toAppError } from '#lib/application/errors';
	import { createPoller } from '#lib/application/polling';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import { BANK_SYNC_CYCLE_TONE, bankSyncCycleLabel } from '../labels';
	import DataList, { type Column } from '../components/DataList.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import ForbiddenNotice from '../components/ForbiddenNotice.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import Pagination from '../components/Pagination.svelte';
	import BankSyncCycleModal from './BankSyncCycleModal.svelte';

	const store = app();

	let settings = $state<BankSyncSettings>(defaultBankSyncSettings());
	let nextRunAt = $state<string | null>(null);
	let available = $state(true);
	let cycles = $state<BankSyncCycle[]>([]);
	let total = $state(0);
	let page = $state(0);
	let active = $state<BankSyncCycle | null>(null);
	let activeLoadedAt = $state<number | null>(null);
	let formError = $state<string | null>(null);
	let saving = $state(false);
	let starting = $state(false);
	let detail = $state<BankSyncCycle | null>(null);
	/** Flips when the view is left so late answers are dropped. */
	let alive = true;
	let reported = false;

	const running = $derived(isCycleActive(active));

	// Only administrators manage the sync; anyone else sees a notice.
	$effect(() => {
		if (store.isAdmin) untrack(() => void loadAll());
	});

	$effect(() => {
		alive = true;
		return () => {
			alive = false;
		};
	});

	// The list follows the page; the first load happens in loadAll.
	let shownPage = 0;
	$effect(() => {
		const wanted = page;
		untrack(() => {
			if (wanted !== shownPage) {
				shownPage = wanted;
				void loadCycles(true);
			}
		});
	});

	async function loadAll() {
		const [loaded] = await Promise.all([store.take(store.bankSyncAdminService.settings()), refresh(true)]);
		if (!alive || !loaded) return;
		settings = loaded;
		nextRunAt = loaded.nextRunAt;
		available = loaded.available;
	}

	async function loadCycles(userInitiated: boolean): Promise<void> {
		try {
			const fresh = await store.bankSyncAdminService.cycles(BANK_SYNC_PAGE_SIZE, page * BANK_SYNC_PAGE_SIZE);
			if (!alive) return;
			cycles = fresh.items;
			total = fresh.total;
			reported = false;
		} catch (error) {
			if (!alive) return;
			if (userInitiated || !reported) store.report(error);
			else void store.fail(error);
			reported = true;
		}
	}

	/** Reloads the active cycle; true when the request worked. An outage while polling is reported once. */
	async function loadActive(userInitiated: boolean): Promise<boolean> {
		try {
			const fresh = await store.bankSyncAdminService.active();
			if (alive) active = fresh;
			return true;
		} catch (error) {
			if (!alive) return true;
			if (userInitiated || !reported) store.report(error);
			else void store.fail(error);
			reported = true;
			return false;
		}
	}

	/** Reloads the active cycle and the history, the two requests together. */
	async function refresh(userInitiated: boolean): Promise<void> {
		await Promise.all([loadActive(userInitiated), loadCycles(userInitiated)]);
		if (alive) activeLoadedAt = Date.now();
	}

	/** One poll: the active cycle alone, and the history only when the cycle changed in a way it shows. */
	async function pollActive(): Promise<boolean> {
		const before = active;
		const ok = await loadActive(false);
		if (ok && alive && activeCycleChanged(before, active)) await loadCycles(false);
		if (alive) activeLoadedAt = Date.now();
		return ok;
	}

	// While a cycle is queued or running, poll every few seconds: nothing is asked while the tab is hidden, the wait grows
	// after failures, it idles once no cycle is active, and it stops when the view is left.
	const poller = createPoller({
		run: pollActive,
		interval: () => (activeLoadedAt === null ? null : nextCycleReloadIn(active, Date.now() - activeLoadedAt))
	});
	onDestroy(poller.stop);

	$effect(() => {
		void activeLoadedAt;
		void active;
		untrack(() => poller.schedule());
	});

	const weekdayNames = $derived.by(() => {
		const format = new Intl.DateTimeFormat(store.locale, { weekday: 'long' });
		// 2026-01-05 is a Monday.
		return Object.fromEntries(WEEKDAYS.map((day, i) => [day, format.format(new Date(2026, 0, 5 + i))])) as Record<Weekday, string>;
	});

	function nextRunText(): string {
		return nextRunAt ? new Date(nextRunAt).toLocaleString(store.locale) : icons.emptyCell;
	}

	const progressText = $derived(
		active && active.runsTotal > 0
			? t('bank_sync.active_progress', { done: cycleRunsDone(active), total: active.runsTotal })
			: t('bank_sync.active_queued')
	);

	const columns: Column<BankSyncCycle>[] = $derived([
		{ id: 'created', label: t('bank_sync.col_created'), cell: created, primary: true },
		{ id: 'trigger', label: t('bank_sync.col_trigger'), cell: trigger },
		{ id: 'status', label: t('col.status'), cell: status },
		{ id: 'runs', label: t('bank_sync.col_runs'), cell: runs },
		{ id: 'finished', label: t('bank_sync.col_finished'), cell: finished, hideOnMobile: true }
	]);

	async function save() {
		if (saving) return;
		const problem = validateBankSyncSettings(settings);
		if (problem) {
			formError = t(problem);
			return;
		}
		saving = true;
		try {
			const saved = await store.bankSyncAdminService.saveSettings($state.snapshot(settings));
			if (!alive) return;
			settings = saved;
			nextRunAt = saved.nextRunAt;
			available = saved.available;
			formError = null;
			store.toastOk(t('toast.bank_sync_settings_saved'));
		} catch (error) {
			if (toAppError(error).hasCode('bank_sync.settings_invalid')) formError = bankSyncErrorMessage(error, t);
			else store.report(error);
		} finally {
			saving = false;
		}
	}

	async function runNow() {
		if (starting || running) return;
		starting = true;
		try {
			active = await store.bankSyncAdminService.runNow();
			activeLoadedAt = Date.now();
			store.toastOk(t('toast.bank_sync_requested'));
			await loadCycles(true);
		} catch (error) {
			if (store.fail(error) !== null) {
				store.toastError(bankSyncErrorMessage(error, t));
				// A 409 (already running) also benefits from seeing the real state.
				await refresh(true);
			}
		} finally {
			starting = false;
		}
	}
</script>

{#snippet created(item: BankSyncCycle)}<span class="muted nowrap">{displayLocalTimestamp(item.createdAt)}</span>{/snippet}
{#snippet trigger(item: BankSyncCycle)}{t(item.trigger === 'scheduled' ? 'bank_sync.trigger_scheduled' : 'bank_sync.trigger_manual')}{/snippet}
{#snippet status(item: BankSyncCycle)}<span class="badge {BANK_SYNC_CYCLE_TONE[item.status]}">{bankSyncCycleLabel(item.status)}</span>{/snippet}
{#snippet runs(item: BankSyncCycle)}
	<span class="muted">{t('bank_sync.runs_summary', { succeeded: item.runsSucceeded, failed: item.runsFailed, total: item.runsTotal })}</span>
{/snippet}
{#snippet finished(item: BankSyncCycle)}<span class="muted nowrap">{item.finishedAt ? displayLocalTimestamp(item.finishedAt) : icons.emptyCell}</span>{/snippet}
{#snippet rowActions(item: BankSyncCycle)}
	<div class="row actions">
		<button type="button" class="btn" onclick={() => (detail = item)}><Icon name="document" /> {t('bank_sync.view_detail')}</button>
	</div>
{/snippet}

{#if store.isAdmin}
	<div class="page">
		<PageHeader title={t('nav.bank_sync')} subtitle={t('bank_sync.subtitle')}>
			{#snippet actions()}
				<button type="button" class="btn" onclick={() => refresh(true)}><Icon name="reset" /> {t('bank_sync.refresh')}</button>
				<button type="button" class="btn btn-primary" data-testid="bank-sync-run-now" disabled={running || starting} onclick={runNow}>
					<Icon name="play" /> {t('bank_sync.run_now')}
				</button>
			{/snippet}
		</PageHeader>

		{#if !available}
			<div class="alert warning" role="status" data-testid="bank-sync-unavailable">{t('bank_sync.unavailable')}</div>
		{/if}

		<section class="card">
			<h2 class="section-title">{t('bank_sync.schedule')}</h2>
			<label class="checkbox"><input type="checkbox" bind:checked={settings.enabled} /> {t('bank_sync.enabled')}</label>
			{#if !settings.enabled}
				<p class="muted">{t('bank_sync.disabled_hint')}</p>
			{/if}
			<fieldset class="fields" disabled={!settings.enabled}>
				<div class="field">
					<label class="field-label" for="bank-sync-frequency">{t('bank_sync.frequency')}</label>
					<select id="bank-sync-frequency" class="select" bind:value={settings.frequency}>
						{#each BACKUP_FREQUENCIES as frequency (frequency)}
							<option value={frequency}>{t(`bank_sync.freq_${frequency}`)}</option>
						{/each}
					</select>
				</div>
				{#if settings.frequency === 'weekly'}
					<div class="field">
						<label class="field-label" for="bank-sync-weekday">{t('bank_sync.weekday')}</label>
						<select id="bank-sync-weekday" class="select" bind:value={settings.weekday}>
							<option value={null}>{icons.emptyCell}</option>
							{#each WEEKDAYS as day (day)}
								<option value={day}>{weekdayNames[day]}</option>
							{/each}
						</select>
					</div>
				{/if}
				{#if settings.frequency === 'monthly'}
					<div class="field">
						<label class="field-label" for="bank-sync-day">{t('bank_sync.day_of_month')}</label>
						<input id="bank-sync-day" class="input" type="number" inputmode="numeric" autocomplete="off" min="1" max={MAX_DAY_OF_MONTH} step="1" bind:value={settings.dayOfMonth} />
					</div>
				{/if}
				<div class="field">
					<label class="field-label" for="bank-sync-time">{t('bank_sync.time')}</label>
					<input id="bank-sync-time" class="input" type="time" bind:value={settings.time} />
				</div>
				<div class="field">
					<label class="field-label" for="bank-sync-timezone">{t('bank_sync.timezone')}</label>
					<input id="bank-sync-timezone" class="input" list="bank-sync-timezones" bind:value={settings.timezone} />
					<datalist id="bank-sync-timezones">
						{#each COMMON_TIMEZONES as zone (zone)}
							<option value={zone}></option>
						{/each}
					</datalist>
				</div>
			</fieldset>
			<fieldset class="fields">
				<div class="field">
					<label class="field-label" for="bank-sync-lookback">{t('bank_sync.lookback_days')}</label>
					<input id="bank-sync-lookback" class="input" type="number" inputmode="numeric" autocomplete="off" min="1" max={MAX_LOOKBACK_DAYS} step="1" bind:value={settings.lookbackDays} />
				</div>
				<div class="field">
					<label class="field-label" for="bank-sync-retries">{t('bank_sync.max_retries')}</label>
					<input id="bank-sync-retries" class="input" type="number" inputmode="numeric" autocomplete="off" min="0" max={MAX_MAX_RETRIES} step="1" bind:value={settings.maxRetries} />
				</div>
				<div class="field">
					<label class="field-label" for="bank-sync-retry-delay">{t('bank_sync.retry_delay')}</label>
					<input id="bank-sync-retry-delay" class="input" type="number" inputmode="numeric" autocomplete="off" min="1" max={MAX_RETRY_DELAY_MINUTES} step="1" bind:value={settings.retryDelayMinutes} />
				</div>
				<div class="field">
					<label class="field-label" for="bank-sync-suspend">{t('bank_sync.suspend_after')}</label>
					<input id="bank-sync-suspend" class="input" type="number" inputmode="numeric" autocomplete="off" min="0" max={MAX_SUSPEND_AFTER_FAILURES} step="1" bind:value={settings.suspendAfterFailures} />
				</div>
			</fieldset>
			<p class="muted hint">{t('bank_sync.lookback_hint')}</p>
			<p class="muted hint">{t('bank_sync.suspend_hint')}</p>
			<p><span class="muted">{t('bank_sync.next_run')}:</span> <strong>{nextRunText()}</strong></p>
			{#if formError}
				<div class="alert" role="alert">{formError}</div>
			{/if}
			<button type="button" class="btn btn-primary" disabled={saving} onclick={save}><Icon name="save" /> {t('bank_sync.save')}</button>
		</section>

		<section class="card">
			<div class="row">
				<h2 class="section-title">{t('bank_sync.history')}</h2>
				<span class="badge accent">{total}</span>
			</div>
			{#if running}
				<p class="muted" data-testid="bank-sync-progress" role="status">{progressText}</p>
			{/if}
			{#if cycles.length === 0}
				<EmptyState icon="reset" title={t('bank_sync.empty_title')} message={t('bank_sync.empty_message')} />
			{:else}
				<DataList rows={cycles} key={(item) => item.id} {columns} actions={rowActions} />
				<Pagination bind:page pageSize={BANK_SYNC_PAGE_SIZE} {total} />
			{/if}
		</section>
	</div>
{:else}
	<ForbiddenNotice />
{/if}

{#if detail}
	<BankSyncCycleModal cycle={detail} onclose={() => (detail = null)} />
{/if}

<style>
	p {
		margin: 0 0 var(--space-sm);
	}

	.fields {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(200px, 100%), 240px));
		gap: var(--space-sm) var(--space-md);
		margin: var(--space-sm) 0;
		border: 0;
		padding: 0;
	}

	.fields:disabled {
		opacity: 0.6;
	}

	.hint {
		font-size: 12.5px;
	}

	.nowrap {
		white-space: nowrap;
	}
</style>
