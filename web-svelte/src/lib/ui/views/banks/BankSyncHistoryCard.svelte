<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { untrack } from 'svelte';
	import {
		BANK_SYNC_PAGE_SIZE,
		displayDate,
		displayLocalTimestamp,
		type BankAccount,
		type BankSyncAccountInfo,
		type BankSyncReason,
		type BankSyncRun
	} from '#lib/domain';
	import { bankSyncReasonText } from '#lib/application/bank-sync';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import { icons } from '../../icons';
	import { BANK_SYNC_STATUS_TONE, bankSyncStatusLabel } from '../../labels';
	import DataList, { type Column } from '../../components/DataList.svelte';
	import EmptyState from '../../components/EmptyState.svelte';
	import Pagination from '../../components/Pagination.svelte';

	interface Props {
		accounts: BankAccount[];
		/** Automation state of the accounts the server offers it for, by bank account id. */
		sync: Record<number, BankSyncAccountInfo>;
		/** Bumped when the accounts reload so the history does too. */
		refreshKey: number;
		/** Shows the statement import of a run in the imports section. */
		onviewimport: (bankAccountId: number) => void;
	}

	let { accounts, sync, refreshKey, onviewimport }: Props = $props();

	const store = app();

	/** Accounts with the automation set up: the only ones that have runs. */
	const configured = $derived(accounts.filter((item) => item.id !== null && sync[item.id]?.config));
	let selectedId = $state<number | null>(null);
	let runs = $state<BankSyncRun[]>([]);
	let total = $state(0);
	let page = $state(0);
	let loaded = $state(false);
	let expanded = $state<string | null>(null);

	const selected = $derived(configured.find((item) => item.id === selectedId) ?? configured[0] ?? null);

	let reloadToken = 0;
	async function load() {
		const account = store.account;
		const id = selected?.id ?? null;
		if (!account || id === null) {
			runs = [];
			total = 0;
			loaded = true;
			return;
		}
		const token = ++reloadToken;
		const result = await store.take(store.bankSyncService.runs(account, id, BANK_SYNC_PAGE_SIZE, page * BANK_SYNC_PAGE_SIZE));
		if (token !== reloadToken || !result) return;
		runs = result.items;
		total = result.total;
		loaded = true;
	}

	// Reload whenever the account, the page or the parent's data changes.
	$effect(() => {
		void selected?.id;
		void page;
		void refreshKey;
		untrack(() => void load());
	});

	function pick(event: Event & { currentTarget: HTMLSelectElement }) {
		selectedId = Number(event.currentTarget.value);
		page = 0;
		expanded = null;
	}

	function period(run: BankSyncRun): string {
		return run.periodFrom && run.periodTo ? `${displayDate(run.periodFrom)} - ${displayDate(run.periodTo)}` : icons.emptyCell;
	}

	/** The failure of the run, else its note (for example the scheduled retry). */
	function reasonOf(run: BankSyncRun): BankSyncReason | null {
		return run.failure ?? run.note;
	}

	const columns: Column<BankSyncRun>[] = $derived([
		{ id: 'date', label: t('bank_sync.col_date'), cell: dateCell, primary: true },
		{ id: 'status', label: t('col.status'), cell: statusCell },
		{ id: 'period', label: t('bank_sync.col_period'), cell: periodCell, hideOnMobile: true },
		{ id: 'movements', label: t('bank_sync.col_movements'), cell: movementsCell },
		{ id: 'reason', label: t('bank_sync.col_reason'), cell: reasonCell }
	]);
</script>

{#snippet dateCell(run: BankSyncRun)}<span class="muted nowrap">{displayLocalTimestamp(run.createdAt)}</span>{/snippet}
{#snippet statusCell(run: BankSyncRun)}<span class="badge {BANK_SYNC_STATUS_TONE[run.status]}">{bankSyncStatusLabel(run.status)}</span>{/snippet}
{#snippet periodCell(run: BankSyncRun)}<span class="nowrap">{period(run)}</span>{/snippet}
{#snippet movementsCell(run: BankSyncRun)}
	<span class="muted">{t('bank_sync.movements_text', { inserted: run.rowsInserted, duplicated: run.rowsDuplicated })}</span>
{/snippet}
{#snippet reasonCell(run: BankSyncRun)}
	{@const reason = reasonOf(run)}
	{#if reason}
		<span class:error-text={run.failure !== null} data-testid="bank-sync-run-reason">{bankSyncReasonText(reason, t)}</span>
	{:else}<span class="muted">{icons.emptyCell}</span>{/if}
	{#if expanded === run.id}
		<ul class="attempts" data-testid="bank-sync-attempts">
			{#each run.attempts as attempt (attempt.attempt)}
				{@const why = attempt.failure ?? attempt.note}
				<li>
					<strong>{t('bank_sync.attempt_title', { attempt: attempt.attempt })}</strong>
					<span class="badge {attempt.status === 'succeeded' ? 'success' : 'danger'}">{bankSyncStatusLabel(attempt.status)}</span>
					{#if attempt.startedAt}<span class="muted nowrap">{displayLocalTimestamp(attempt.startedAt)}</span>{/if}
					<div class:error-text={attempt.failure !== null} class:muted={attempt.failure === null}>{why ? bankSyncReasonText(why, t) : t('bank_sync.attempt_ok')}</div>
				</li>
			{/each}
			{#if run.nextAttemptAt}
				<li class="muted">{t('bank_sync.attempt_next', { date: displayLocalTimestamp(run.nextAttemptAt) })}</li>
			{/if}
		</ul>
	{/if}
{/snippet}
{#snippet rowActions(run: BankSyncRun)}
	<div class="row actions">
		{#if run.statementImportId !== null && selected?.id != null}
			{@const accountId = selected.id}
			<button type="button" class="btn-link is-underlined" onclick={() => onviewimport(accountId)}>{t('bank_sync.view_import')}</button>
		{/if}
		{#if run.attempts.length > 0}
			<button type="button" class="btn" aria-expanded={expanded === run.id} onclick={() => (expanded = expanded === run.id ? null : run.id)}>
				{expanded === run.id ? t('bank_sync.attempts_hide') : t('bank_sync.attempts_show', { count: run.attempts.length })}
			</button>
		{/if}
	</div>
{/snippet}

<section class="card">
	<div class="row">
		<h2 class="section-title">{t('bank_sync.runs_title')}</h2>
		{#if configured.length > 0}
			<button type="button" class="btn push" onclick={load}><Icon name="reset" /> {t('bank_sync.refresh')}</button>
		{/if}
	</div>
	{#if configured.length === 0}
		<EmptyState icon="reset" title={t('bank_sync.runs_none_title')} message={t('bank_sync.runs_none_message')} />
	{:else}
		<div class="field picker">
			<label class="field-label" for="bank-sync-account">{t('bank_sync.runs_account')}</label>
			<select id="bank-sync-account" class="select" value={selected?.id ?? ''} onchange={pick}>
				{#each configured as item (item.id)}
					<option value={item.id}>{item.alias}</option>
				{/each}
			</select>
		</div>
		{#if loaded && runs.length === 0}
			<EmptyState icon="reset" title={t('bank_sync.runs_empty_title')} message={t('bank_sync.runs_empty_message')} />
		{:else}
			<DataList rows={runs} key={(run) => run.id} {columns} actions={rowActions} />
			<Pagination bind:page pageSize={BANK_SYNC_PAGE_SIZE} {total} />
		{/if}
	{/if}
</section>

<style>
	.push {
		margin-left: auto;
	}

	.picker {
		max-width: 360px;
	}

	.nowrap {
		white-space: nowrap;
	}

	.error-text {
		color: var(--danger);
		font-size: 12.5px;
	}

	.actions {
		flex-wrap: wrap;
		justify-content: flex-end;
	}

	.attempts {
		list-style: none;
		margin: var(--space-sm) 0 0;
		padding: var(--space-sm) 0 0;
		border-top: 1px solid var(--border);
		display: flex;
		flex-direction: column;
		gap: var(--space-sm);
		font-size: 12.5px;
	}
</style>
