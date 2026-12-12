<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { onDestroy, untrack } from 'svelte';
	import {
		BACKUP_FREQUENCIES,
		BACKUP_VALIDATION_CODES,
		COMMON_TIMEZONES,
		defaultBackupSettings,
		displayLocalTimestamp,
		fileSize,
		hasActiveBackup,
		isBackupDownloadable,
		MAX_DAY_OF_MONTH,
		MAX_RETENTION,
		nextBackupReloadIn,
		validateBackupSettings,
		WEEKDAYS,
		type Backup,
		type BackupSettings,
		type Weekday
	} from '#lib/domain';
	import { toAppError } from '#lib/application/errors';
	import { createPoller } from '#lib/application/polling';
	import { t } from '#lib/i18n/index.svelte';
	import { app, pendingKey } from '../app.svelte';
	import { icons } from '../icons';
	import { BACKUP_STATUS_TONE, backupKindLabel, backupStatusLabel } from '../labels';
	import DataList, { type Column } from '../components/DataList.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import ForbiddenNotice from '../components/ForbiddenNotice.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import TextField from '../components/TextField.svelte';

	const store = app();

	let settings = $state<BackupSettings>(defaultBackupSettings());
	let nextRunAt = $state<string | null>(null);
	let list = $state<Backup[]>([]);
	let loadedAt = $state<number | null>(null);
	let formError = $state<string | null>(null);
	let saving = $state(false);
	let starting = $state(false);
	/** Flips when the view is left so late answers are dropped. */
	let alive = true;
	let reported = false;
	/** Whether the last history request worked: the poller backs off after failures. */
	let lastReloadOk = true;

	const active = $derived(hasActiveBackup(list));

	// Only administrators manage backups; anyone else sees a notice.
	$effect(() => {
		if (store.isAdmin) untrack(() => void loadAll());
	});

	$effect(() => {
		alive = true;
		return () => {
			alive = false;
		};
	});

	async function loadAll() {
		const [loaded] = await Promise.all([store.take(store.backupService.settings()), reload(true)]);
		if (!alive || !loaded) return;
		settings = loaded;
		nextRunAt = loaded.nextRunAt;
	}

	/** Reloads the history; an outage while polling is reported once. */
	async function reload(userInitiated: boolean): Promise<void> {
		try {
			const fresh = await store.backupService.all();
			if (!alive) return;
			list = fresh;
			reported = false;
			lastReloadOk = true;
		} catch (error) {
			if (!alive) return;
			lastReloadOk = false;
			if (userInitiated || !reported) store.report(error);
			else void store.fail(error);
			reported = true;
		}
		if (alive) loadedAt = Date.now();
	}

	// While a backup is pending or running, reload every few seconds; the poller idles once none is active, asks nothing
	// while the tab is hidden, waits longer after failures and stops when the view is left.
	const poller = createPoller({
		run: async () => {
			await reload(false);
			return lastReloadOk;
		},
		interval: () => (loadedAt === null ? null : nextBackupReloadIn(list, Date.now() - loadedAt))
	});
	onDestroy(poller.stop);

	$effect(() => {
		void loadedAt;
		void list;
		untrack(() => poller.schedule());
	});

	const weekdayNames = $derived.by(() => {
		const format = new Intl.DateTimeFormat(store.locale, { weekday: 'long' });
		// 2026-01-05 is a Monday.
		return Object.fromEntries(WEEKDAYS.map((day, i) => [day, format.format(new Date(2026, 0, 5 + i))])) as Record<Weekday, string>;
	});

	function frequencyLabel(frequency: string): string {
		return t(`backups.freq_${frequency}`);
	}

	function nextRunText(): string {
		return nextRunAt ? new Date(nextRunAt).toLocaleString(store.locale) : icons.emptyCell;
	}

	function finishedText(item: Backup): string {
		return item.finishedAt ? displayLocalTimestamp(item.finishedAt) : icons.emptyCell;
	}

	function sizeText(item: Backup): string {
		return item.sizeBytes === null ? icons.emptyCell : fileSize(item.sizeBytes, store.locale);
	}

	const columns: Column<Backup>[] = $derived([
		{ id: 'kind', label: t('backups.col_kind'), cell: kind, primary: true },
		{ id: 'status', label: t('col.status'), cell: status },
		{ id: 'created', label: t('backups.col_created'), cell: created },
		{ id: 'finished', label: t('backups.col_finished'), cell: finished, hideOnMobile: true },
		{ id: 'size', label: t('backups.col_size'), cell: size, align: 'end', hideOnMobile: true }
	]);

	async function save() {
		if (saving) return;
		const problem = validateBackupSettings(settings);
		if (problem) {
			formError = t(problem);
			return;
		}
		saving = true;
		try {
			const saved = await store.backupService.saveSettings($state.snapshot(settings));
			if (!alive) return;
			settings = saved;
			nextRunAt = saved.nextRunAt;
			formError = null;
			store.toastOk(t('toast.backup_settings_saved'));
		} catch (error) {
			const appError = toAppError(error);
			if (BACKUP_VALIDATION_CODES.some((code) => appError.hasCode(code))) {
				formError = appError.serverMessage() ?? store.fail(error);
			} else store.report(error);
		} finally {
			saving = false;
		}
	}

	async function backUpNow() {
		if (starting || active) return;
		starting = true;
		try {
			const started = await store.take(store.backupService.request());
			if (started) store.toastOk(t('toast.backup_requested'));
			// A 409 (already running) also benefits from seeing the real state.
			await reload(true);
		} finally {
			starting = false;
		}
	}

	async function download(item: Backup) {
		await store.runOnce(pendingKey.action('backup-download', item.id), async () => {
			const done = await store.take(store.backupService.save(item).then(() => true));
			if (done) store.toastOk(t('toast.backup_saved', { path: item.fileName ?? `backup-${item.id}.tar.gz` }));
			else await reload(true);
		});
	}

	function askDelete(item: Backup) {
		store.confirm({
			title: t('confirm.delete_backup_title'),
			message: t('confirm.delete_backup_message', { name: item.fileName ?? `#${item.id}` }),
			confirmLabel: t('backups.delete'),
			onConfirm: async () => {
				const done = await store.take(store.backupService.delete(item.id).then(() => true));
				if (done) store.toastOk(t('toast.backup_deleted'));
				await reload(true);
			}
		});
	}
</script>

{#snippet kind(item: Backup)}{backupKindLabel(item.kind)}{/snippet}
{#snippet status(item: Backup)}
	<span class="badge {BACKUP_STATUS_TONE[item.status]}">{backupStatusLabel(item.status)}</span>
	{#if item.status === 'failed' && item.error}
		<div class="muted error-text">{item.error}</div>
	{/if}
{/snippet}
{#snippet created(item: Backup)}<span class="muted nowrap">{displayLocalTimestamp(item.createdAt)}</span>{/snippet}
{#snippet finished(item: Backup)}<span class="muted nowrap">{finishedText(item)}</span>{/snippet}
{#snippet size(item: Backup)}<span class="muted">{sizeText(item)}</span>{/snippet}
{#snippet rowActions(item: Backup)}
	<div class="row actions">
		{#if isBackupDownloadable(item)}
			<button
				type="button"
				class="btn"
				disabled={store.isPending(pendingKey.action('backup-download', item.id))}
				aria-busy={store.isPending(pendingKey.action('backup-download', item.id))}
				onclick={() => download(item)}
			><Icon name="download" /> {t('backups.download')}</button>
		{/if}
		<button type="button" class="btn btn-danger" disabled={item.status === 'pending' || item.status === 'running'} onclick={() => askDelete(item)}>{t('backups.delete')}</button>
	</div>
{/snippet}

{#if store.isAdmin}
	<div class="page">
		<PageHeader title={t('nav.backups')} subtitle={t('backups.subtitle')}>
			{#snippet actions()}
				<button type="button" class="btn" onclick={() => reload(true)}><Icon name="reset" /> {t('backups.refresh')}</button>
				<button type="button" class="btn btn-primary" disabled={active || starting} onclick={backUpNow}>
					<Icon name="save" /> {t('backups.backup_now')}
				</button>
			{/snippet}
		</PageHeader>

		<section class="card">
			<h2 class="section-title">{t('backups.schedule')}</h2>
			<label class="checkbox"><input type="checkbox" bind:checked={settings.enabled} /> {t('backups.enabled')}</label>
			{#if !settings.enabled}
				<p class="muted">{t('backups.disabled_hint')}</p>
			{/if}
			<fieldset class="fields" disabled={!settings.enabled}>
				<div class="field">
					<label class="field-label" for="backup-frequency">{t('backups.frequency')}</label>
					<select id="backup-frequency" class="select" bind:value={settings.frequency}>
						{#each BACKUP_FREQUENCIES as frequency (frequency)}
							<option value={frequency}>{frequencyLabel(frequency)}</option>
						{/each}
					</select>
				</div>
				{#if settings.frequency === 'weekly'}
					<div class="field">
						<label class="field-label" for="backup-weekday">{t('backups.weekday')}</label>
						<select id="backup-weekday" class="select" bind:value={settings.weekday}>
							<option value={null}>{icons.emptyCell}</option>
							{#each WEEKDAYS as day (day)}
								<option value={day}>{weekdayNames[day]}</option>
							{/each}
						</select>
					</div>
				{/if}
				{#if settings.frequency === 'monthly'}
					<div class="field">
						<label class="field-label" for="backup-day">{t('backups.day_of_month')}</label>
						<input id="backup-day" class="input" type="number" inputmode="numeric" autocomplete="off" min="1" max={MAX_DAY_OF_MONTH} step="1" bind:value={settings.dayOfMonth} />
					</div>
				{/if}
				<div class="field">
					<label class="field-label" for="backup-time">{t('backups.time')}</label>
					<input id="backup-time" class="input" type="time" bind:value={settings.time} />
				</div>
				<div class="field">
					<label class="field-label" for="backup-timezone">{t('backups.timezone')}</label>
					<input id="backup-timezone" class="input" list="backup-timezones" bind:value={settings.timezone} />
					<datalist id="backup-timezones">
						{#each COMMON_TIMEZONES as zone (zone)}
							<option value={zone}></option>
						{/each}
					</datalist>
				</div>
				<div class="field">
					<label class="field-label" for="backup-retention">{t('backups.retention')}</label>
					<input id="backup-retention" class="input" type="number" inputmode="numeric" autocomplete="off" min="1" max={MAX_RETENTION} step="1" bind:value={settings.retention} />
				</div>
			</fieldset>
			<p class="muted hint">{t('backups.retention_hint')}</p>
			<p><span class="muted">{t('backups.next_run')}:</span> <strong>{nextRunText()}</strong></p>
			{#if formError}
				<div class="alert" role="alert">{formError}</div>
			{/if}
			<button type="button" class="btn btn-primary" disabled={saving} onclick={save}><Icon name="save" /> {t('backups.save')}</button>
		</section>

		<section class="card">
			<div class="row">
				<h2 class="section-title">{t('backups.history')}</h2>
				<span class="badge accent">{list.length}</span>
			</div>
			{#if active}
				<p class="muted">{t('backups.running_hint')}</p>
			{/if}
			{#if list.length === 0}
				<EmptyState icon="download" title={t('backups.empty_title')} message={t('backups.empty_message')} />
			{:else}
				<DataList rows={list} key={(item) => item.id} {columns} actions={rowActions} />
			{/if}
		</section>
	</div>
{:else}
	<ForbiddenNotice />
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

	.error-text {
		font-size: 12.5px;
		max-width: min(320px, 100%);
	}


</style>
