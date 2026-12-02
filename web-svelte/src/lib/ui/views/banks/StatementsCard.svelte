<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { bankErrorKey, displayDate, displayLocalTimestamp, type BankAccount, type StatementImport } from '#lib/domain';
		import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import { icons } from '../../icons';
	import DataList, { type Column } from '../../components/DataList.svelte';
	import EmptyState from '../../components/EmptyState.svelte';

	interface Props {
		bankAccount: BankAccount | null;
		statements: StatementImport[];
		onimport: () => void;
	}

	let { bankAccount, statements, onimport }: Props = $props();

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
			<button type="button" class="btn btn-primary push" onclick={onimport}><Icon name="add" /> {t('banks.import')}</button>
		{/if}
	</div>
	{#if !bankAccount}
		<p class="muted">{t('banks.imports_select')}</p>
	{:else if statements.length === 0}
		<EmptyState icon="document" title={t('banks.imports_empty')} />
	{:else}
		<DataList rows={statements} key={(item) => item.id} {columns} />
	{/if}
</section>

<style>
	.push {
		margin-left: auto;
	}

	/* On a phone the primary action takes the full card width under the title instead of hanging to the right. */
	@media (max-width: 899px) {
		.btn-primary.push {
			flex: 1 0 100%;
		}
	}

	.nowrap {
		white-space: nowrap;
	}

	.error-text {
		font-size: 12.5px;
		max-width: min(320px, 100%);
	}
</style>
