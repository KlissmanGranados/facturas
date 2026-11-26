<script lang="ts">
	import { bankErrorKey, displayDate, displayLocalTimestamp, type BankAccount, type StatementImport } from '#lib/domain';
	import { bankErrorMessage } from '#lib/application/banks';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import { icons } from '../../icons';
	import DataList, { type Column } from '../../components/DataList.svelte';
	import EmptyState from '../../components/EmptyState.svelte';

	interface Props {
		bankAccount: BankAccount | null;
		statements: StatementImport[];
		onimport: () => void;
		onchanged: () => void;
	}

	let { bankAccount, statements, onimport, onchanged }: Props = $props();

	const store = app();

	function period(item: StatementImport): string {
		return item.periodFrom && item.periodTo ? `${displayDate(item.periodFrom)} - ${displayDate(item.periodTo)}` : icons.emptyCell;
	}

	function failure(item: StatementImport): string {
		const key = item.errorCode ? bankErrorKey(item.errorCode) : null;
		const base = key ? t(key) : (item.errorCode ?? '');
		return item.errorLine ? `${base} (${t('banks.col_line')} ${item.errorLine})` : base;
	}

	const columns: Column<StatementImport>[] = [
		{ id: 'file', label: t('banks.col_file'), cell: fileCell, primary: true },
		{ id: 'status', label: t('col.status'), cell: statusCell },
		{ id: 'format', label: t('banks.col_format'), cell: formatCell, hideOnMobile: true },
		{ id: 'period', label: t('banks.col_period'), cell: periodCell },
		{ id: 'rows', label: t('banks.col_rows'), cell: rowsCell, align: 'end', hideOnMobile: true },
		{ id: 'inserted', label: t('banks.col_inserted'), cell: insertedCell, align: 'end' },
		{ id: 'duplicated', label: t('banks.col_duplicated'), cell: duplicatedCell, align: 'end', hideOnMobile: true },
		{ id: 'uploaded', label: t('banks.col_uploaded'), cell: uploadedCell, hideOnMobile: true }
	];

	function askDelete(item: StatementImport) {
		const account = store.account;
		if (!account) return;
		store.confirm({
			title: t('confirm.delete_statement_title'),
			message: t('confirm.delete_statement_message', { name: item.fileName }),
			confirmLabel: t('action.delete'),
			onConfirm: async () => {
				try {
					await store.bankService.deleteStatement(account, item.id);
					store.toastOk(t('toast.statement_deleted'));
					onchanged();
				} catch (error) {
					const text = store.fail(error) === null ? null : bankErrorMessage(error, t);
					if (text) store.toastError(text);
				}
			}
		});
	}
</script>

{#snippet fileCell(item: StatementImport)}{item.fileName}{/snippet}
{#snippet statusCell(item: StatementImport)}
	<span class="badge {item.status === 'COMPLETED' ? 'success' : 'danger'}">{t(item.status === 'COMPLETED' ? 'banks.status_completed' : 'banks.status_failed')}</span>
	{#if item.status === 'FAILED'}<div class="muted error-text">{failure(item)}</div>{/if}
{/snippet}
{#snippet formatCell(item: StatementImport)}{item.format ?? icons.emptyCell}{/snippet}
{#snippet periodCell(item: StatementImport)}<span class="nowrap">{period(item)}</span>{/snippet}
{#snippet rowsCell(item: StatementImport)}{item.rowsTotal}{/snippet}
{#snippet insertedCell(item: StatementImport)}{item.rowsInserted}{/snippet}
{#snippet duplicatedCell(item: StatementImport)}{item.rowsDuplicated}{/snippet}
{#snippet uploadedCell(item: StatementImport)}<span class="muted nowrap">{displayLocalTimestamp(item.uploadedAt)}</span>{/snippet}

<section class="card">
	<div class="row">
		<h2 class="section-title">{t('banks.imports')}{bankAccount ? `: ${bankAccount.alias}` : ''}</h2>
		{#if store.canWrite && bankAccount}
			<button type="button" class="btn btn-primary push" onclick={onimport}>{icons.add} {t('banks.import')}</button>
		{/if}
	</div>
	{#if !bankAccount}
		<p class="muted">{t('banks.imports_select')}</p>
	{:else if statements.length === 0}
		<EmptyState icon={icons.document} title={t('banks.imports_empty')} />
	{:else}
		<DataList rows={statements} key={(item) => item.id} {columns}>
			{#snippet actions(item)}
				{#if store.canWrite}
					<button type="button" class="btn btn-danger" aria-label={t('action.delete')} onclick={() => askDelete(item)}>{icons.delete}</button>
				{/if}
			{/snippet}
		</DataList>
	{/if}
</section>

<style>
	.push {
		margin-left: auto;
	}

	.nowrap {
		white-space: nowrap;
	}

	.error-text {
		font-size: 12.5px;
		max-width: min(320px, 100%);
	}
</style>
