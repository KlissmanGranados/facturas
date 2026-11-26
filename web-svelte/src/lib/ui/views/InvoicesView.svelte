<script lang="ts">
	import { untrack } from 'svelte';
	import type { InvoiceDirection } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import { icons } from '#lib/ui/icons';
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
</script>

<div class="page">
	<InvoiceDirectionSwitch {direction} />
	<PageHeader
		title={received ? t('nav.received_invoices') : t('nav.invoices')}
		subtitle={received ? t('received.subtitle') : t('invoices.subtitle')}
	>
		{#snippet actions()}
			{#if store.canWrite}
				<button type="button" class="btn btn-primary" onclick={() => store.newInvoice(direction)}>
					{received ? t('nav.record_invoice') : t('action.create_invoice')}
				</button>
			{/if}
			<button type="button" class="btn" title={t('invoices.export_tip')} onclick={() => store.exportSelectedInvoices()}>
				{icons.download} {t('invoices.export')}
			</button>
			<a class="btn" href={paths.exports}>{t('invoices.view_exports')}</a>
			<span class="muted selected">{t('invoices.selected', { count: store.invoiceSelection.count })}</span>
		{/snippet}
	</PageHeader>

	<InvoiceFilters {direction} />
	<InvoiceTable {direction} />
</div>

<style>
	.selected {
		align-self: center;
	}
</style>
