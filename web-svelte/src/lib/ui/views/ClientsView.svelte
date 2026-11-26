<script lang="ts">
	import { goto } from '$app/navigation';
	import { DOCUMENT_TYPES, emptyFilter, type Client } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app, PAGE_SIZE } from '../app.svelte';
	import { icons } from '../icons';
	import { documentType } from '../labels';
	import { paths } from '../paths';
	import DataList, { type Column } from '../components/DataList.svelte';
	import EmptyState from '../components/EmptyState.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import Pagination from '../components/Pagination.svelte';
	import { dash, filterClients, pageRange } from './parts/clients';

	const store = app();

	const visible = $derived(filterClients(store.clients, store.clientQuery, store.clientDocFilter));
	const range = $derived(pageRange(visible.length, store.clientPage, PAGE_SIZE));
	const filtered = $derived(store.clientQuery !== '' || store.clientDocFilter !== '');

	const columns: Column<Client>[] = $derived([
		{ id: 'name', label: t('col.client'), cell: name, primary: true },
		{ id: 'document', label: t('col.document'), cell: docNumber },
		{ id: 'phone', label: t('field.phone'), cell: phone, hideOnMobile: true },
		{ id: 'city', label: t('field.city'), cell: city, hideOnMobile: true },
		{ id: 'invoices', label: t('nav.invoices'), cell: invoiceCount, align: 'end' }
	]);

	function invoicesOf(client: Client): number {
		return store.invoiceCounts.get(client.id ?? 0) ?? 0;
	}

	function setQuery(value: string) {
		store.clientQuery = value;
		store.clientPage = 0;
	}

	function setDocFilter(value: string) {
		store.clientDocFilter = value;
		store.clientPage = 0;
	}

	function clear() {
		store.clientQuery = '';
		store.clientDocFilter = '';
		store.clientPage = 0;
	}

	/** Shows the invoices of the client: the filters start over with its document. */
	async function seeInvoices(client: Client) {
		store.listDirection = 'issued';
		store.invoiceFilter = { ...emptyFilter(), clientDocument: client.documentNumber };
		await store.searchInvoicesAnew();
		await goto(paths.invoices);
	}
</script>

{#snippet name(client: Client)}
	<div class="strong">{client.name}</div>
	{#if client.email}<div class="email muted">{client.email}</div>{/if}
{/snippet}
{#snippet docNumber(client: Client)}<span class="nowrap">{documentType(client.documentType)} {client.documentNumber}</span>{/snippet}
{#snippet phone(client: Client)}<span class="muted">{dash(client.phone)}</span>{/snippet}
{#snippet city(client: Client)}<span class="muted">{dash(client.city)}</span>{/snippet}
{#snippet invoiceCount(client: Client)}{invoicesOf(client)}{/snippet}
{#snippet rowActions(client: Client)}
	{@const invoices = invoicesOf(client)}
	<div class="row actions">
		{#if store.canWrite}
			<button type="button" class="btn btn-icon" title={t('clients.edit')} aria-label={t('clients.edit')} onclick={() => store.openClientForm(client)}>{icons.edit}</button>
		{/if}
		<button type="button" class="btn btn-icon" title={t('recurring.open')} aria-label={t('recurring.open')} data-testid="client-recurring" onclick={() => store.openRecurring(client)}>{icons.calendar}</button>
		<button type="button" class="btn btn-icon" title={t('clients.see_invoices')} aria-label={t('clients.see_invoices')} onclick={() => seeInvoices(client)}>{icons.document}</button>
		{#if store.canWrite}
			{@const blocked = invoices > 0}
			<span title={blocked ? t('clients.delete_blocked') : t('confirm.delete_client_title')}>
				<button
					type="button"
					class="btn btn-icon danger"
					aria-label={t('confirm.delete_client_title')}
					disabled={blocked}
					onclick={() => client.id !== null && store.askDeleteClient(client.id, client.name)}>{icons.delete}</button
				>
			</span>
		{/if}
	</div>
{/snippet}

<div class="page">
	<PageHeader title={t('nav.clients')} subtitle={t('clients.subtitle')}>
		{#snippet actions()}
			{#if store.canWrite}
				<button type="button" class="btn btn-primary" onclick={() => store.openClientForm(null)}>{icons.add} {t('clients.new')}</button>
			{/if}
		{/snippet}
	</PageHeader>

	<section class="card filters">
		<div class="field search">
			<label class="field-label" for="client-search">{t('clients.search')}</label>
			<input
				id="client-search"
				class="input"
				type="search"
				placeholder={t('clients.search_hint')}
				value={store.clientQuery}
				oninput={(event) => setQuery(event.currentTarget.value)}
			/>
		</div>
		<div class="field doc-type">
			<label class="field-label" for="client-doc-filter">{t('field.document_type')}</label>
			<select id="client-doc-filter" class="select" value={store.clientDocFilter} onchange={(event) => setDocFilter(event.currentTarget.value)}>
				<option value="">{t('clients.all_types')}</option>
				{#each DOCUMENT_TYPES as type (type)}
					<option value={type}>{documentType(type)}</option>
				{/each}
			</select>
		</div>
		{#if filtered}
			<button type="button" class="btn clear" onclick={clear}>{t('action.clear')}</button>
		{/if}
	</section>

	<section class="card">
		<div class="row">
			<h2 class="section-title">{t('clients.list')}</h2>
			<span class="badge accent">{visible.length}</span>
		</div>
		{#if visible.length === 0}
			{#if store.clients.length === 0}
				<EmptyState icon={icons.people} title={t('clients.empty_title')} message={t('clients.empty_message')} />
			{:else}
				<EmptyState icon={icons.noResults} title={t('empty.no_results')} message={t('clients.empty_filtered')} />
			{/if}
		{:else}
			<DataList rows={visible.slice(range.start, range.end)} key={(client) => client.id ?? 0} {columns} actions={rowActions} />
			{#if visible.length > PAGE_SIZE}
				<Pagination bind:page={store.clientPage} pageSize={PAGE_SIZE} total={visible.length} />
			{/if}
		{/if}
	</section>
</div>

<style>
	.filters {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: var(--space-sm) var(--space-md);
	}

	.search {
		flex: 1 1 220px;
		max-width: 340px;
	}

	.doc-type {
		flex: 1 1 160px;
		max-width: 180px;
	}

	.strong {
		font-weight: 600;
	}

	.email {
		font-size: 12px;
	}

	.nowrap {
		white-space: nowrap;
	}

	.actions {
		gap: 4px;
		flex-wrap: nowrap;
	}
</style>
