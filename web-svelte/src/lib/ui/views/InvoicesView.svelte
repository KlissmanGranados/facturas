<script lang="ts">
	import { onDestroy, untrack } from 'svelte';
	import type { InvoiceDirection } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import { paths } from '#lib/ui/paths';
	import InvoiceDirectionSwitch from '#lib/ui/components/InvoiceDirectionSwitch.svelte';
	import PageHeader from '#lib/ui/components/PageHeader.svelte';
	import InvoiceFilters from './invoice/InvoiceFilters.svelte';
	import InvoiceTable from './invoice/InvoiceTable.svelte';

	/** The history of one direction: Cobrar (issued) or Pagar (received). */
	let { direction }: { direction: InvoiceDirection } = $props();

	const store = app();
	const received = $derived(direction === 'received');

	// Entering the list (or moving between Cobrar and Pagar) starts its filters over.
	$effect(() => {
		const wanted = direction;
		untrack(() => void store.enterList(wanted));
	});
	// A write made while the list is away only marks its page stale; the next visit reads it.
	onDestroy(() => store.leaveList());
</script>

<div class="page">
	<PageHeader
		title={t('nav.invoices')}
		subtitle={received ? t('received.subtitle') : t('invoices.subtitle')}
	>
		{#snippet actions()}
			{#if store.canWrite}
				<button type="button" class="btn btn-primary" class:create={!received} onclick={() => store.newInvoice(direction)}>
					{received ? t('nav.record_invoice') : t('action.create_invoice')}
				</button>
			{/if}
			<a class="btn" href={paths.exports}>{t('invoices.view_exports')}</a>
		{/snippet}
	</PageHeader>

	<InvoiceDirectionSwitch {direction} counts={store.summary ? { issued: store.summary.issued.count, received: store.summary.received.count } : undefined} />

	<InvoiceFilters {direction} />
	<InvoiceTable {direction} />
</div>

<style>
	/* The bottom nav "Nueva" creates an issued invoice, so only the issued list drops its header button below 900px. */
	@media (max-width: 899px) {
		.create {
			display: none;
		}
	}
</style>
