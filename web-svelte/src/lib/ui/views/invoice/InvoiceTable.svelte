<script lang="ts">
	import { displayDate, isFilterActive, total, totalIn, type Invoice, type InvoiceDirection } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app, PAGE_SIZE } from '#lib/ui/app.svelte';
	import { icons } from '#lib/ui/icons';
	import EditorStatusBadge from '#lib/ui/components/EditorStatusBadge.svelte';
	import EmptyState from '#lib/ui/components/EmptyState.svelte';
	import InvoiceStatusBadge from '#lib/ui/components/InvoiceStatusBadge.svelte';
	import InvoiceStatusMenu from '#lib/ui/components/InvoiceStatusMenu.svelte';
	import Pagination from '#lib/ui/components/Pagination.svelte';
	import ActionMenu from './ActionMenu.svelte';
	import { rowStatus, sameCurrency } from './rules';

	let { direction }: { direction: InvoiceDirection } = $props();

	const store = app();
	const received = $derived(direction === 'received');

	const filtered = $derived(isFilterActive(store.invoiceFilter));
	const results = $derived(store.invoiceResults);
	const master = $derived(store.invoiceSelection.state);
	const displayCode = $derived(store.settings.currencyCode);
	const rows = $derived(results.slice(store.invoicePage * PAGE_SIZE, (store.invoicePage + 1) * PAGE_SIZE));
	const sum = $derived.by(() => {
		const totals = store.displayTotals(results);
		const others = store.othersText(totals);
		return others ? `${store.money(totals.converted)}  ${others}` : store.money(totals.converted);
	});

	/** Total in the account currency when the invoice is in another one and it converts. */
	function converted(invoice: Invoice): number | null {
		return sameCurrency(invoice.currencyCode, displayCode) ? null : totalIn(invoice, displayCode);
	}

	function indeterminate(node: HTMLInputElement) {
		node.indeterminate = master === 'partial';
	}
</script>

<section class="card">
	<div class="head">
		<div class="row">
			<h2 class="section-title">{t(filtered ? 'invoices.results' : 'invoices.all')}</h2>
			<span class="badge accent">{results.length}</span>
		</div>
		<div class="row">
			<strong class="num">{sum}</strong>
			<span class="muted">{t('invoices.sum')}</span>
		</div>
	</div>

	{#if results.length === 0}
		{#if filtered}
			<EmptyState icon={icons.noResults} title={t('empty.no_results')} message={t('invoices.empty_filtered')} />
		{:else}
			<EmptyState
				icon={icons.document}
				title={received ? t('received.empty_title') : t('invoices.empty_title')}
				message={received ? t('received.empty_message') : t('invoices.empty_message')}
			/>
		{/if}
	{:else}
		<div class="table-wrap">
			<table class="table">
				<thead>
					<tr>
						<th class="check">
							<input
								type="checkbox"
								title={t('invoices.select_all')}
								aria-label={t('invoices.select_all')}
								checked={master === 'all'}
								{@attach indeterminate}
								onchange={() => store.invoiceSelection.toggleAll()}
							/>
						</th>
						<th>{t('col.date')}</th>
						<th>{t('col.number')}</th>
						<th>{received ? t('counterparty.supplier') : t('col.client')}</th>
						<th>{t('col.status')}</th>
						<th class="num">{t('col.total')}</th>
						<th><span class="sr-only">{t('col.actions')}</span></th>
					</tr>
				</thead>
				<tbody>
					{#each rows as invoice (invoice.id)}
						{@const id = invoice.id ?? 0}
						{@const client = store.client(invoice.clientId)}
						{@const other = converted(invoice)}
						<tr>
							<td class="check">
								<input
									type="checkbox"
									title={t('invoices.select_row')}
									aria-label={t('invoices.select_row')}
									checked={store.invoiceSelection.isSelected(id)}
									onchange={() => store.invoiceSelection.toggle(id)}
								/>
							</td>
							<td class="muted nowrap">{displayDate(invoice.date)}</td>
							<td>
								<button type="button" class="link" title={t('action.view_detail')} onclick={() => store.openDetail(id)}>
									{invoice.invoiceNumber}
								</button>
							</td>
							<td class="client">
								{#if client}
									<strong class="truncate">{client.name}</strong>
									<div class="muted small">{client.documentType} {client.documentNumber}</div>
								{:else}
									<span class="muted">{store.clientLabel(invoice.clientId, direction)}</span>
								{/if}
							</td>
							<td>
								<div class="row nowrap-row">
									<InvoiceStatusBadge status={invoice.status} {direction} />
									{#if rowStatus(invoice, store.editor) === 'unsaved'}
										<EditorStatusBadge status="unsaved" {direction} />
									{/if}
								</div>
							</td>
							<td class="num">
								<strong>{store.invoiceMoney(invoice, total(invoice))}</strong>
								{#if other !== null}
									<div class="muted small">≈ {store.money(other)}</div>
								{/if}
							</td>
							<td>
								<div class="row nowrap-row actions">
									<button type="button" class="btn" title={t('action.view_invoice')} onclick={() => store.openDetail(id)}>{t('action.view')}</button>
									<ActionMenu label={t('action.more')}>
										{#snippet trigger()}<strong>{icons.more}</strong>{/snippet}
										<button type="button" role="menuitem" onclick={() => store.downloadInvoicePdf(invoice)}>{icons.download} {t('action.download')}</button>
										{#if store.canWrite}
											<InvoiceStatusMenu current={invoice.status} {direction} onpick={(status) => store.setInvoiceStatus(id, status)} />
											<hr />
											<button type="button" role="menuitem" onclick={() => store.editInvoice(id)}>{icons.edit} {t('action.edit')}</button>
											<hr />
											<button type="button" role="menuitem" class="danger" onclick={() => store.askDeleteInvoice(id, invoice.invoiceNumber)}>
												{icons.delete} {t('action.delete')}
											</button>
										{/if}
									</ActionMenu>
								</div>
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
		{#if results.length > PAGE_SIZE}
			<Pagination bind:page={store.invoicePage} pageSize={PAGE_SIZE} total={results.length} />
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

	.check {
		width: 32px;
	}

	.nowrap {
		white-space: nowrap;
	}

	.nowrap-row {
		flex-wrap: nowrap;
	}

	.actions {
		justify-content: flex-end;
		gap: 4px;
	}

	.client {
		min-width: 200px;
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

	.link {
		border: 0;
		background: none;
		padding: 0;
		font: inherit;
		font-weight: 700;
		color: var(--accent-hover);
		cursor: pointer;
		text-decoration: underline;
		text-underline-offset: 2px;
	}

	.sr-only {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip: rect(0 0 0 0);
		white-space: nowrap;
	}
</style>
