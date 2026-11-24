<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import { icons } from '#lib/ui/icons';
	import { paths } from '#lib/ui/paths';
	import PageHeader from '#lib/ui/components/PageHeader.svelte';
	import InvoiceFilters from './invoice/InvoiceFilters.svelte';
	import InvoiceTable from './invoice/InvoiceTable.svelte';

	const store = app();
</script>

<div class="page">
	<PageHeader title={t('nav.invoices')} subtitle={t('invoices.subtitle')}>
		{#snippet actions()}
			{#if store.canWrite}
				<button type="button" class="btn btn-primary" onclick={() => store.newInvoice()}>{t('action.create_invoice')}</button>
			{/if}
			<button type="button" class="btn" title={t('invoices.export_tip')} onclick={() => store.exportSelectedInvoices()}>
				{icons.download} {t('invoices.export')}
			</button>
			<a class="btn" href={paths.exports}>{t('invoices.view_exports')}</a>
			<span class="muted selected">{t('invoices.selected', { count: store.invoiceSelection.count })}</span>
		{/snippet}
	</PageHeader>

	<InvoiceFilters />
	<InvoiceTable />
</div>

<style>
	.selected {
		align-self: center;
	}
</style>
