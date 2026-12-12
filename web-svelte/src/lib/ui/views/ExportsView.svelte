<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { onDestroy, untrack } from 'svelte';
	import {
		accountId,
		displayLocalTimestamp,
		ERROR_EXPORT_EXPIRED,
		isDownloadable,
		nextReloadIn,
		shouldPoll,
		type Export
	} from '#lib/domain';
	import { toAppError } from '#lib/application/errors';
	import { createPoller } from '#lib/application/polling';
	import { t } from '#lib/i18n/index.svelte';
	import { goto } from '$app/navigation';
	import { app, pendingKey } from '../app.svelte';
	import { paths } from '../paths';
	import { directionLabel, exportStatusLabel } from '../labels';
	import DataList, { type Column } from '../components/DataList.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import { availableUntil, exportRecordCount, exportStatusTone, exportTypeLabel, reloadExports, sizeText } from './parts/exports';

	const store = app();
	/** Whether the last list request worked: the poller backs off after failures. */
	let lastReloadOk = true;

	/** Reloads the exports of the active account; answers for another account are dropped. */
	function reload(userInitiated: boolean): Promise<void> {
		const account = store.account;
		if (!account) return Promise.resolve();
		return reloadExports(
			{
				state: store.exports,
				outage: store.exportsOutage,
				load: async () => {
					try {
						const list = await store.exportService.all(account);
						lastReloadOk = true;
						return list;
					} catch (error) {
						lastReloadOk = false;
						throw error;
					}
				},
				isCurrent: () => store.account !== null && accountId(store.account) === accountId(account),
				report: (error) => store.report(error),
				fail: (error) => void store.fail(error),
				now: () => Date.now()
			},
			userInitiated
		);
	}

	/** User-initiated reload (refresh, after a delete or download): failures always show. */
	function load(): Promise<void> {
		return reload(true);
	}

	// Opening the view loads the list, and so does invalidating it (the account
	// changed or an export was requested); both count as asked for by the user.
	let entered = false;
	$effect(() => {
		const account = store.account;
		const stale = store.exports.loadedAt === null;
		untrack(() => {
			if (account && (stale || !entered)) void load();
			entered = true;
		});
	});

	// While an export is processing, reloads every few seconds; automatic failures are reported once per outage. The
	// poller asks nothing while the tab is hidden, waits longer after failures and stops with the view.
	const poller = createPoller({
		run: async () => {
			await reload(false);
			return lastReloadOk;
		},
		interval: () => {
			const loadedAt = store.exports.loadedAt;
			return loadedAt === null ? null : nextReloadIn(store.exports.list, Date.now() - loadedAt);
		}
	});
	onDestroy(poller.stop);

	$effect(() => {
		void store.exports.loadedAt;
		void store.exports.list;
		untrack(() => poller.schedule());
	});

	/** Checks the export is still finished, then downloads it. */
	const columns: Column<Export>[] = $derived([
		{ id: 'file', label: t('exports.col_file'), cell: file, primary: true },
		{ id: 'type', label: t('exports.col_direction'), cell: type, hideOnMobile: true },
		{ id: 'requested', label: t('exports.col_requested'), cell: requested },
		{ id: 'records', label: t('exports.col_records'), cell: records, align: 'end', hideOnMobile: true },
		{ id: 'size', label: t('exports.col_size'), cell: size, align: 'end', hideOnMobile: true },
		{ id: 'until', label: t('exports.col_available_until'), cell: until, hideOnMobile: true },
		{ id: 'status', label: t('col.status'), cell: status }
	]);

	async function download(id: number) {
		await store.runOnce(pendingKey.exportDownload(id), () => downloadOnce(id));
	}

	async function downloadOnce(id: number) {
		const account = store.account;
		if (!account) return;
		const current = await store.take(store.exportService.get(account, id));
		if (!current || !isDownloadable(current)) {
			await load();
			return;
		}
		try {
			await store.exportService.save(account, current);
			store.toastOk(t('toast.export_saved', { path: current.fileName }));
		} catch (error) {
			// The 48 h sweep can delete the file between the check and the
			// download (`410 export.expired`): show the server's message and
			// reload so the row shows it as expired.
			const expired = toAppError(error).hasCode(ERROR_EXPORT_EXPIRED);
			store.report(error);
			if (expired) await load();
		}
	}

	function askDelete(item: Export) {
		store.confirm({
			title: t('confirm.delete_export_title'),
			message: t('confirm.delete_export_message', { name: item.fileName }),
			confirmLabel: t('exports.delete'),
			onConfirm: async () => {
				const account = store.account;
				if (!account) return;
				const done = await store.take(store.exportService.delete(account, item.id).then(() => true));
				if (done) store.toastOk(t('toast.export_deleted'));
				await load();
			}
		});
	}

	function statusTip(item: Export): string | undefined {
		if (item.status === 'failed') return t('exports.failed_tip');
		if (item.status === 'expired') return t('exports.expired_tip');
		return undefined;
	}

	function typeLabel(item: Export): string {
		return exportTypeLabel(item, {
			bankMovements: t('exports.type_bank_movements'),
			direction: directionLabel
		});
	}
</script>

{#snippet file(item: Export)}<span class="strong">{item.fileName}</span>{/snippet}
{#snippet type(item: Export)}<span class="badge {item.kind === 'movement_csv' || item.direction === 'issued' ? 'accent' : 'warning'}">{typeLabel(item)}</span>{/snippet}
{#snippet requested(item: Export)}<span class="muted nowrap">{displayLocalTimestamp(item.createdAt)}</span>{/snippet}
{#snippet records(item: Export)}{exportRecordCount(item)}{/snippet}
{#snippet size(item: Export)}<span class="muted">{sizeText(item, store.locale)}</span>{/snippet}
{#snippet until(item: Export)}<span class="muted nowrap">{availableUntil(item)}</span>{/snippet}
{#snippet status(item: Export)}
	<!-- A polite live region: the state changes (preparing, ready, failed) are announced without taking focus. -->
	<div class="state" data-testid="export-state" aria-live="polite">
		<span class="badge {exportStatusTone(item.status)}">{exportStatusLabel(item.status)}</span>
		{#if item.status === 'processing'}
			<progress class="preparing" aria-label={t('exports.preparing')} data-testid="export-progress"></progress>
			<span class="sr-only">{t('exports.preparing')}</span>
		{/if}
		{#if statusTip(item)}<div class="muted tip">{statusTip(item)}</div>{/if}
	</div>
{/snippet}
{#snippet rowActions(item: Export)}
	<div class="row actions">
		{#if isDownloadable(item)}
			<button
				type="button"
				class="btn"
				disabled={store.isPending(pendingKey.exportDownload(item.id))}
				aria-busy={store.isPending(pendingKey.exportDownload(item.id))}
				onclick={() => download(item.id)}
			><Icon name="download" /> {t('exports.download')}</button>
		{/if}
		<button type="button" class="btn btn-danger" onclick={() => askDelete(item)}>{t('exports.delete')}</button>
	</div>
{/snippet}

<div class="page">
	<PageHeader title={t('nav.exports')} subtitle={t('exports.subtitle')}>
		{#snippet actions()}
			<button type="button" class="btn" onclick={() => load()}><Icon name="reset" /> {t('exports.refresh')}</button>
		{/snippet}
	</PageHeader>

	<section class="card">
		<div class="row">
			<h2 class="section-title">{t('exports.list')}</h2>
			<span class="badge accent">{store.exports.list.length}</span>
		</div>
		{#if shouldPoll(store.exports.list)}
			<p class="muted">{t('exports.processing_hint')}</p>
		{/if}
		{#if store.exports.list.length === 0}
			<EmptyState icon="download" title={t('exports.empty_title')} message={t('exports.empty_message')}>
				{#snippet action()}
					<button type="button" class="btn btn-primary" onclick={() => goto(paths.invoices)}>{t('exports.go_to_invoices')}</button>
				{/snippet}
			</EmptyState>
		{:else}
			<DataList rows={store.exports.list} key={(item) => item.id} {columns} actions={rowActions} />
		{/if}
	</section>
</div>

<style>
	p {
		margin: 0 0 var(--space-sm);
	}

	.strong {
		font-weight: 600;
	}

	.nowrap {
		white-space: nowrap;
	}

	.state {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 4px;
	}

	/* Indeterminate bar (no value): the browser animates it while an export is prepared. */
	.preparing {
		width: 96px;
		height: 6px;
		accent-color: var(--accent);
	}

	.sr-only {
		position: absolute;
		width: 1px;
		height: 1px;
		margin: -1px;
		padding: 0;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
	}

	.tip {
		font-size: 12.5px;
	}
</style>
