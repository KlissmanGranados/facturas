<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { MediaQuery } from 'svelte/reactivity';
	import { displayDate, emptyFilter, isEmailUnconfirmed, isFilterActive, isUnsent, type Invoice, type InvoiceDirection } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app, PAGE_SIZE, pendingKey } from '#lib/ui/app.svelte';
	import EditorStatusBadge from '#lib/ui/components/EditorStatusBadge.svelte';
	import EmptyState from '#lib/ui/components/EmptyState.svelte';
	import InvoiceStatusBadge from '#lib/ui/components/InvoiceStatusBadge.svelte';
	import InvoiceStatusMenu from '#lib/ui/components/InvoiceStatusMenu.svelte';
	import DataList, { type Column } from '#lib/ui/components/DataList.svelte';
	import ErrorState from '#lib/ui/components/ErrorState.svelte';
	import Skeleton from '#lib/ui/components/Skeleton.svelte';
	import Pagination from '#lib/ui/components/Pagination.svelte';
	import ActionMenu from './ActionMenu.svelte';
	import InvoiceTotalCell from './InvoiceTotalCell.svelte';
	import { rowStatus } from './rules';

	let { direction }: { direction: InvoiceDirection } = $props();

	const store = app();
	const received = $derived(direction === 'received');
	// Same phone breakpoint as DataList's cards: there the whole card opens the note, so "Ver" is not repeated.
	const phone = new MediaQuery('max-width: 639px');

	const filtered = $derived(isFilterActive(store.invoiceFilter));
	const results = $derived(store.invoiceResults);
	const displayCode = $derived(store.settings.currencyCode);
	// The count and the totals are the server's, for the whole filtered set.
	const sum = $derived.by(() => {
		const totals = store.invoiceTotals;
		if (!totals) return '';
		const others = store.othersText(totals);
		return others ? `${store.money(totals.converted)}  ${others}` : store.money(totals.converted);
	});

	function clearFilters() {
		store.invoiceFilter = emptyFilter();
		void store.searchInvoicesAnew();
	}

	// The server sorts the whole set: `sortValue` only marks a column as sortable (rows are `presorted`).
	const columns: Column<Invoice>[] = $derived([
		{ id: 'date', label: t('col.date'), sortValue: () => null, cell: dateCell, cardSlot: 'meta' },
		{ id: 'number', label: t('col.number'), sortValue: () => null, cell: numberCell, cardSlot: 'title' },
		{
			id: 'client',
			label: received ? t('counterparty.supplier') : t('col.client'),
			sortValue: () => null,
			cell: clientCell,
			cardCell: clientCardCell,
			cardSlot: 'subtitle',
			primary: true
		},
		{ id: 'status', label: t('col.status'), cell: statusCell, cardSlot: 'badge' },
		{ id: 'total', label: t('col.total'), align: 'end', sortValue: () => null, cell: totalCell, cardSlot: 'amount' }
	]);

</script>

{#snippet dateCell(invoice: Invoice)}<span class="muted nowrap">{displayDate(invoice.date)}</span>{/snippet}

{#snippet numberCell(invoice: Invoice)}
	<button type="button" class="btn-link is-underlined is-bold" title={t('action.view_detail')} onclick={() => store.openDetail(invoice.id ?? 0)}>
		{invoice.invoiceNumber}
	</button>
	{#if invoice.direction === 'received' && invoice.supplierReference}
		<div class="muted small supplier-ref" data-testid="invoice-supplier-ref">{t('invoice.supplier_ref', { reference: invoice.supplierReference })}</div>
	{/if}
	{#if invoice.recurringInvoiceId !== null}
		<span class="badge" title={t('recurring.badge_title')} data-testid="invoice-recurring-badge">{t('recurring.badge')}</span>
	{/if}
{/snippet}

{#snippet clientCell(invoice: Invoice)}
	{@const client = store.client(invoice.clientId)}
	<div class="client">
		{#if client}
			<strong class="truncate">{client.name}</strong>
			<div class="muted small">{client.documentType} {client.documentNumber}</div>
		{:else}
			<span class="muted">{store.clientLabel(invoice.clientId, direction)}</span>
		{/if}
	</div>
{/snippet}

{#snippet clientCardCell(invoice: Invoice)}
	<span title={store.clientLabel(invoice.clientId, direction)}>{store.clientLabel(invoice.clientId, direction)}</span>
{/snippet}

{#snippet statusCell(invoice: Invoice)}
	<div class="row status">
		<InvoiceStatusBadge status={invoice.status} {direction} />
		{#if invoice.direction === 'issued' && !invoice.fiscal}
			<span class="badge" title={t('invoice.non_fiscal_title')} data-testid="invoice-non-fiscal-badge">{t('invoice.non_fiscal')}</span>
		{/if}
		{#if isUnsent(invoice)}
			<span class="badge" data-testid="invoice-unsent-badge">{t('invoice_email.unsent')}</span>
		{:else if isEmailUnconfirmed(invoice)}
			<span class="badge" title={t('invoice_email.unconfirmed_title')} data-testid="invoice-unconfirmed-badge">{t('invoice_email.unconfirmed')}</span>
		{/if}
		{#if rowStatus(invoice, store.editor) === 'unsaved'}
			<EditorStatusBadge status="unsaved" {direction} />
		{/if}
	</div>
{/snippet}

{#snippet totalCell(invoice: Invoice)}<InvoiceTotalCell {invoice} />{/snippet}

{#snippet actions(invoice: Invoice)}
	{@const id = invoice.id ?? 0}
	<div class="row nowrap-row actions">
		{#if !phone.current}
			<button type="button" class="btn" title={t('action.view_invoice')} onclick={() => store.openDetail(id)}>{t('action.view')}</button>
		{/if}
		<ActionMenu label={t('action.more')} busy={store.isPending(pendingKey.invoicePdf(id)) || store.isPending(pendingKey.invoiceStatus(id))} title={`${invoice.invoiceNumber} · ${store.clientLabel(invoice.clientId, direction)}`}>
			{#snippet trigger()}<strong><Icon name="more" /></strong>{/snippet}
			<button type="button" role="menuitem" onclick={() => store.downloadInvoicePdf(invoice)}><Icon name="download" /> {t('action.download')}</button>
			{#if store.canWrite}
				<InvoiceStatusMenu current={invoice.status} {direction} onpick={(status) => store.setInvoiceStatus(id, status)} />
				<hr />
				<button type="button" role="menuitem" onclick={() => store.editInvoice(id)}><Icon name="edit" /> {t('action.edit')}</button>
				<hr />
				<button type="button" role="menuitem" class="danger" onclick={() => store.askDeleteInvoice(id, invoice.invoiceNumber)}>
					<Icon name="delete" /> {t('action.delete')}
				</button>
			{/if}
		</ActionMenu>
	</div>
{/snippet}

{#snippet bulkActions()}
	<button
		type="button"
		class="btn"
		title={t('invoices.export_tip')}
		disabled={store.isPending(pendingKey.exportInvoices())}
		aria-busy={store.isPending(pendingKey.exportInvoices())}
		onclick={() => store.exportSelectedInvoices()}
	>
		<Icon name="download" /> {t('invoices.export')}
	</button>
{/snippet}

<section class="card">
	<div class="head">
		<div class="row">
			<h2 class="section-title">{t(filtered ? (received ? 'payables.results' : 'invoices.results') : (received ? 'payables.all' : 'invoices.all'))}</h2>
			{#if store.invoicesLoaded && !store.invoicePageFailed}<span class="badge accent" data-testid="invoice-count">{store.invoiceCount}</span>{/if}
		</div>
		{#if store.invoicesLoaded && !store.invoicePageFailed}
			<div class="row">
				<span class="muted">{t('invoices.sum', { code: displayCode })}</span>
				<strong class="num">{sum}</strong>
			</div>
		{/if}
	</div>

	{#if !store.invoicesLoaded}
		<Skeleton rows={4} height="3em" />
	{:else if store.invoicePageFailed}
		<ErrorState onretry={() => void store.loadInvoicePage()} />
	{:else if store.invoiceCount === 0}
		{#if filtered}
			<EmptyState icon="noResults" title={t('empty.no_results')} message={t('invoices.empty_filtered')}>
				{#snippet action()}
					<button type="button" class="btn" onclick={clearFilters}>{t('invoices.clear_filters')}</button>
				{/snippet}
			</EmptyState>
		{:else}
			<EmptyState
				icon="document"
				title={received ? t('received.empty_title') : t('invoices.empty_title')}
				message={received ? t('received.empty_message') : t('invoices.empty_message')}
			/>
		{/if}
	{:else}
		{#if store.invoiceIdsTruncated}
			<p class="muted small" role="status" data-testid="ids-truncated">{t('invoices.ids_truncated', { max: store.invoiceIdsLimit, count: store.invoiceCount })}</p>
		{/if}
		<DataList rows={results} presorted bind:sort={() => store.invoiceSort, (state) => void store.sortInvoices(state)} key={(invoice) => invoice.id ?? 0} {columns} {actions} onCardClick={(invoice) => store.openDetail(invoice.id ?? 0)} selection={store.invoiceSelection} {bulkActions} caption={t(received ? 'payables.table_caption' : 'invoices.table_caption')} />
		{#if store.invoiceCount > PAGE_SIZE}
			<Pagination edges page={store.invoicePage} pageSize={PAGE_SIZE} total={store.invoiceCount} onpage={(page) => void store.goToInvoicePage(page)} />
		{/if}
	{/if}
</section>

<style>
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-sm);
		flex-wrap: wrap;
		margin-bottom: var(--space-sm);
	}

	.head .section-title {
		margin: 0;
	}

	.nowrap {
		white-space: nowrap;
	}

	.nowrap-row {
		flex-wrap: nowrap;
	}

	.status {
		flex-wrap: wrap;
	}

	.actions {
		justify-content: flex-end;
		gap: 4px;
	}

	.client {
		min-width: 0;
		max-width: 460px;
	}

	.truncate {
		display: block;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.small {
		font-size: 12px;
	}

	@media (max-width: 639px) {
		.status {
			flex-wrap: nowrap;
			justify-content: flex-end;
		}

		.client {
			max-width: none;
		}

		.truncate {
			white-space: normal;
		}
	}
</style>
