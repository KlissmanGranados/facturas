<script lang="ts">
	import { displayDate, displayLocalTimestamp, type BankSyncCycle, type BankSyncCycleRun } from '#lib/domain';
	import { bankSyncReasonText } from '#lib/application/bank-sync';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import { BANK_SYNC_CYCLE_TONE, BANK_SYNC_STATUS_TONE, bankSyncCycleLabel, bankSyncStatusLabel } from '../labels';
	import DataList, { type Column } from '../components/DataList.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import Modal from '../components/Modal.svelte';

	interface Props {
		cycle: BankSyncCycle;
		onclose: () => void;
	}

	let { cycle, onclose }: Props = $props();

	const store = app();
	let runs = $state<BankSyncCycleRun[]>([]);
	let current = $state<BankSyncCycle | null>(null);
	let loading = $state(true);

	$effect(() => {
		let alive = true;
		void store.take(store.bankSyncAdminService.cycle(cycle.id)).then((detail) => {
			if (!alive) return;
			if (detail) {
				runs = detail.runs;
				current = detail.cycle;
			}
			loading = false;
		});
		return () => {
			alive = false;
		};
	});

	const shown = $derived(current ?? cycle);

	function period(run: BankSyncCycleRun): string {
		return run.periodFrom && run.periodTo ? `${displayDate(run.periodFrom)} - ${displayDate(run.periodTo)}` : icons.emptyCell;
	}

	const columns: Column<BankSyncCycleRun>[] = $derived([
		{ id: 'account', label: t('bank_sync.col_account'), cell: account, primary: true },
		{ id: 'status', label: t('col.status'), cell: status },
		{ id: 'attempt', label: t('bank_sync.col_attempt'), cell: attempt, align: 'end', hideOnMobile: true },
		{ id: 'period', label: t('bank_sync.col_period'), cell: periodCell, hideOnMobile: true },
		{ id: 'movements', label: t('bank_sync.col_movements'), cell: movements },
		{ id: 'reason', label: t('bank_sync.col_reason'), cell: reason }
	]);
</script>

{#snippet account(run: BankSyncCycleRun)}{run.bankAccountAlias} <span class="muted">({run.bankCode})</span>{/snippet}
{#snippet status(run: BankSyncCycleRun)}<span class="badge {BANK_SYNC_STATUS_TONE[run.status]}">{bankSyncStatusLabel(run.status)}</span>{/snippet}
{#snippet attempt(run: BankSyncCycleRun)}{run.attempt}{/snippet}
{#snippet periodCell(run: BankSyncCycleRun)}<span class="nowrap">{period(run)}</span>{/snippet}
{#snippet movements(run: BankSyncCycleRun)}
	<span class="muted">{t('bank_sync.movements_text', { inserted: run.rowsInserted, duplicated: run.rowsDuplicated })}</span>
{/snippet}
{#snippet reason(run: BankSyncCycleRun)}
	{#if run.failure}<span class="error-text">{bankSyncReasonText(run.failure, t)}</span>{:else}<span class="muted">{icons.emptyCell}</span>{/if}
{/snippet}

<Modal title={t('bank_sync.detail_title', { date: displayLocalTimestamp(shown.createdAt) })} width={900} {onclose}>
	<div class="stack">
		<div class="row">
			<span class="badge {BANK_SYNC_CYCLE_TONE[shown.status]}">{bankSyncCycleLabel(shown.status)}</span>
			<span class="muted">{t('bank_sync.runs_summary', { succeeded: shown.runsSucceeded, failed: shown.runsFailed, total: shown.runsTotal })}</span>
		</div>
		{#if loading}
			<p class="muted">{t('bank_sync.detail_loading')}</p>
		{:else if runs.length === 0}
			<EmptyState icon="bank" title={t('bank_sync.detail_empty')} />
		{:else}
			<DataList rows={runs} key={(run) => run.id} {columns} />
		{/if}
	</div>

	{#snippet footer()}
		<button type="button" class="btn" onclick={onclose}>{t('action.close')}</button>
	{/snippet}
</Modal>

<style>
	.nowrap {
		white-space: nowrap;
	}

	.error-text {
		color: var(--danger);
		font-size: 12.5px;
	}
</style>
