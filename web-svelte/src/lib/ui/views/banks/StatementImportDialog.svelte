<script lang="ts">
	import { amount, displayDate, type BankAccount, type PreviewRow, type StatementPreview } from '#lib/domain';
	import { bankErrorMessage } from '#lib/application/banks';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import { movementDirectionLabel } from '../../labels';
	import DataList, { type Column } from '../../components/DataList.svelte';
	import Modal from '../../components/Modal.svelte';

	interface Props {
		bankAccount: BankAccount;
		onimported: () => void;
		onclose: () => void;
	}

	let { bankAccount, onimported, onclose }: Props = $props();

	const store = app();
	let file = $state<File | null>(null);
	let preview = $state<StatementPreview | null>(null);
	let error = $state<string | null>(null);
	let busy = $state<'checking' | 'importing' | null>(null);
	const accountId = $derived(bankAccount.id as number);

	// Derived: the labels come from `t()`, so they follow a change of language.
	const columns: Column<PreviewRow>[] = $derived([
		{ id: 'date', label: t('col.date'), cell: dateCell, primary: true },
		{ id: 'line', label: t('banks.col_line'), cell: lineCell, hideOnMobile: true },
		{ id: 'reference', label: t('banks.col_reference'), cell: referenceCell },
		{ id: 'description', label: t('banks.col_description'), cell: descriptionCell },
		{ id: 'amount', label: t('col.amount'), cell: amountCell, align: 'end' },
		{ id: 'duplicate', label: '', cell: duplicateCell }
	]);

	function picked(event: Event) {
		file = (event.currentTarget as HTMLInputElement).files?.[0] ?? null;
		preview = null;
		error = null;
	}

	/** Runs `work`; a failure becomes the dialog's error (a 401 ends the session instead). */
	async function guarded<T>(state: 'checking' | 'importing', work: () => Promise<T>): Promise<T | undefined> {
		busy = state;
		error = null;
		try {
			return await work();
		} catch (failure) {
			if (store.fail(failure) !== null) error = bankErrorMessage(failure, t);
			return undefined;
		} finally {
			busy = null;
		}
	}

	async function check() {
		const account = store.account;
		if (!account || !file || busy) return;
		const chosen = file;
		const result = await guarded('checking', () => store.bankService.previewStatement(account, accountId, chosen));
		if (result && file === chosen) preview = result;
	}

	async function confirm() {
		const account = store.account;
		if (!account || !file || !preview || busy) return;
		const chosen = file;
		const done = await guarded('importing', () => store.bankService.importStatement(account, accountId, chosen));
		if (!done) return;
		store.toastOk(t('toast.statement_imported', { inserted: done.rowsInserted, duplicated: done.rowsDuplicated }));
		onimported();
	}

	function period(value: StatementPreview): string {
		return value.periodFrom && value.periodTo ? `${displayDate(value.periodFrom)} - ${displayDate(value.periodTo)}` : '';
	}
</script>

{#snippet dateCell(row: PreviewRow)}<span class="nowrap" class:duplicate={row.isDuplicate}>{displayDate(row.bookedOn)}</span>{/snippet}
{#snippet lineCell(row: PreviewRow)}<span class="muted">{row.lineNo}</span>{/snippet}
{#snippet referenceCell(row: PreviewRow)}<span class="nowrap" class:duplicate={row.isDuplicate}>{row.reference}</span>{/snippet}
{#snippet descriptionCell(row: PreviewRow)}<span class:duplicate={row.isDuplicate}>{row.description}</span>{/snippet}
{#snippet amountCell(row: PreviewRow)}<span class="nowrap" class:duplicate={row.isDuplicate} title={movementDirectionLabel(row.direction)}>{amount(row.amount)}</span>{/snippet}
{#snippet duplicateCell(row: PreviewRow)}{#if row.isDuplicate}<span class="badge">{t('banks.dialog_duplicate')}</span>{/if}{/snippet}

<Modal title={`${t('banks.dialog_title')}: ${bankAccount.alias}`} width={900} {onclose}>
	<div class="stack">
		<div class="field">
			<label class="field-label" for="statement-file">{t('banks.dialog_file')}</label>
			<input id="statement-file" class="input" type="file" accept=".txt,.pdf,text/plain,application/pdf" onchange={picked} />
			<span class="muted hint">{t('banks.dialog_file_hint')}</span>
		</div>

		{#if error}
			<div class="alert" role="alert">{error}</div>
		{/if}

		{#if preview}
			{@const summary = preview}
			<div class="summary">
				<span><span class="muted">{t('banks.dialog_format')}:</span> <strong>{summary.format}</strong></span>
				<span><span class="muted">{t('banks.dialog_period')}:</span> <strong>{period(summary)}</strong></span>
				<span><span class="muted">{t('banks.dialog_new_rows')}:</span> <strong>{summary.rowsNew}</strong></span>
				<span><span class="muted">{t('banks.dialog_duplicate_rows')}:</span> <strong>{summary.rowsDuplicated}</strong></span>
				<span><span class="muted">{t('banks.dialog_total_credits')}:</span> <strong>{amount(summary.totalCredits)}</strong></span>
				<span><span class="muted">{t('banks.dialog_total_debits')}:</span> <strong>{amount(summary.totalDebits)}</strong></span>
			</div>
			{#if summary.rowsNew === 0}
				<div class="alert warning" role="status">{t('banks.dialog_nothing_new')}</div>
			{/if}
			<DataList rows={summary.rows} key={(row) => row.lineNo} {columns} />
		{/if}
	</div>

	{#snippet footer()}
		<button type="button" class="btn" disabled={!file || busy !== null} onclick={check}>
			{busy === 'checking' ? t('banks.dialog_checking') : t('banks.dialog_check')}
		</button>
		<button type="button" class="btn btn-primary" disabled={!preview || preview.rowsNew === 0 || busy !== null} onclick={confirm}>
			{busy === 'importing' ? t('banks.dialog_importing') : t('banks.dialog_confirm')}
		</button>
		<button type="button" class="btn" onclick={onclose}>{t('action.cancel')}</button>
	{/snippet}
</Modal>

<style>
	.hint {
		font-size: 12.5px;
	}

	.summary {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-xs) var(--space-lg);
	}

	.duplicate {
		opacity: 0.55;
	}

	.nowrap {
		white-space: nowrap;
	}
</style>
