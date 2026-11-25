<script lang="ts">
	import { emptyFilter, isFilterActive, type InvoiceDirection } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import { icons } from '#lib/ui/icons';
	import { validOrEmpty } from './rules';

	const NUMBER_EXAMPLE = '000123';
	const DOCUMENT_EXAMPLE = 'J-12345678-9';

	let { direction }: { direction: InvoiceDirection } = $props();

	const store = app();
	const filter = $derived(store.invoiceFilter);

	function search(event?: SubmitEvent) {
		event?.preventDefault();
		void store.searchInvoicesAnew();
	}

	/** A picked or cleared date searches right away, like the desktop calendar. */
	function dateChanged(value: string) {
		if (validOrEmpty(value)) search();
	}

	function clear() {
		store.invoiceFilter = emptyFilter();
		search();
	}
</script>

<form class="card" onsubmit={search}>
	<h2 class="section-title">{icons.search} {t('invoices.filters')}</h2>
	<p class="hint muted">{t('invoices.filters_hint')}</p>
	<div class="fields">
		<div class="field">
			<label class="field-label" for="filter-number">{t('field.invoice_number')}</label>
			<input id="filter-number" class="input" bind:value={filter.invoiceNumber} placeholder={t('hint.example', { value: NUMBER_EXAMPLE })} />
		</div>
		<div class="field">
			<label class="field-label" for="filter-document">{direction === 'received' ? t('received.filter_document') : t('invoices.filter_document')}</label>
			<input id="filter-document" class="input" bind:value={filter.clientDocument} placeholder={t('hint.example', { value: DOCUMENT_EXAMPLE })} />
		</div>
		<div class="field">
			<label class="field-label" for="filter-from">{t('invoices.filter_from')}</label>
			<input
				id="filter-from"
				class="input"
				type="date"
				title={t('date.hint')}
				bind:value={filter.dateFrom}
				onchange={() => dateChanged(filter.dateFrom)}
			/>
		</div>
		<div class="field">
			<label class="field-label" for="filter-to">{t('invoices.filter_to')}</label>
			<input
				id="filter-to"
				class="input"
				type="date"
				title={t('date.hint')}
				bind:value={filter.dateTo}
				onchange={() => dateChanged(filter.dateTo)}
			/>
		</div>
	</div>
	<div class="row actions">
		<button type="submit" class="btn btn-primary">{icons.search} {t('action.search')}</button>
		<button type="button" class="btn" disabled={!isFilterActive(filter)} onclick={clear}>{t('invoices.clear_filters')}</button>
	</div>
	{#if store.invoiceFilterError}
		<div class="alert" role="alert">{store.invoiceFilterError}</div>
	{/if}
</form>

<style>
	.hint {
		margin: 0 0 var(--space-md);
		font-size: 13px;
	}

	.fields {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(170px, 240px));
		gap: var(--space-md);
	}

	.actions {
		margin-top: var(--space-md);
	}

	.alert {
		margin-top: var(--space-sm);
	}
</style>
