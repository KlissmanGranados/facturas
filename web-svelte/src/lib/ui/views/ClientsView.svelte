<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { goto } from '$app/navigation';
	import { MediaQuery } from 'svelte/reactivity';
	import { DOCUMENT_TYPES, emptyFilter, type Client } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app, PAGE_SIZE } from '../app.svelte';
	import { documentType } from '../labels';
	import { paths } from '../paths';
	import DataList, { type Column } from '../components/DataList.svelte';
	import { sortByColumn, type SortState } from '../components/data-list';
	import EmptyState from '../components/EmptyState.svelte';
	import ErrorState from '../components/ErrorState.svelte';
	import Skeleton from '../components/Skeleton.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import Pagination from '../components/Pagination.svelte';
	import ActionMenu from './invoice/ActionMenu.svelte';
	import { dash, filterClients, pageRange } from './parts/clients';

	const store = app();
	// Same phone breakpoint as DataList's cards: there is no tooltip on touch, so actions get text.
	const phoneCards = new MediaQuery('max-width: 639px');

	const visible = $derived(filterClients(store.clients, store.clientQuery, store.clientDocFilter));
	const range = $derived(pageRange(visible.length, store.clientPage, PAGE_SIZE));
	const filtered = $derived(store.clientQuery !== '' || store.clientDocFilter !== '');

	const columns: Column<Client>[] = $derived([
		{ id: 'name', label: t('col.client'), sortValue: (client) => client.name, cell: name, cardCell: nameOnly, primary: true, cardSlot: 'title' },
		{ id: 'document', label: t('col.document'), sortValue: (client) => `${client.documentType} ${client.documentNumber}`, cell: docNumber, cardSlot: 'subtitle' },
		{ id: 'phone', label: t('field.phone'), cell: phone, hideOnMobile: true },
		{ id: 'city', label: t('field.city'), cell: city, hideOnMobile: true },
		{ id: 'invoices', label: t('nav.invoices'), sortValue: invoicesOf, cell: invoiceCount, cardCell: invoiceCountLabel, align: 'end', cardSlot: 'meta' }
	]);

	let sort = $state<SortState>(null);
	/** Every client of the filter in the chosen order: the page is cut from it, so sorting spans all the pages. */
	const ordered = $derived(sortByColumn(visible, sort, columns));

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
{#snippet nameOnly(client: Client)}<span class="strong">{client.name}</span>{/snippet}
{#snippet docNumber(client: Client)}<span class="nowrap">{documentType(client.documentType)} {client.documentNumber}</span>{/snippet}
{#snippet phone(client: Client)}<span class="muted">{dash(client.phone)}</span>{/snippet}
{#snippet city(client: Client)}<span class="muted">{dash(client.city)}</span>{/snippet}
{#snippet invoiceCount(client: Client)}{invoicesOf(client)}{/snippet}
{#snippet invoiceCountLabel(client: Client)}{t('nav.invoices')}: {invoicesOf(client)}{/snippet}
{#snippet rowActions(client: Client)}
	{@const invoices = invoicesOf(client)}
	<div class="row labelled">
		{#if store.canWrite}
			<button type="button" class="btn" aria-label={t('clients.edit')} onclick={() => store.openClientForm(client)}><Icon name="edit" /> {phoneCards.current ? t('clients.edit') : t('action.edit')}</button>
		{/if}
		<ActionMenu label={t('action.more')}>
			{#snippet trigger()}<strong><Icon name="more" /></strong>{/snippet}
			<button type="button" role="menuitem" data-testid="client-recurring" onclick={() => store.openRecurring(client)}><Icon name="calendar" /> {t('recurring.open')}</button>
			<button type="button" role="menuitem" onclick={() => seeInvoices(client)}><Icon name="document" /> {t('clients.see_invoices')}</button>
			{#if store.canWrite}
				<hr />
				<button
					type="button"
					role="menuitem"
					class="danger"
					disabled={invoices > 0}
					title={invoices > 0 ? t('clients.delete_blocked') : ''}
					onclick={() => client.id !== null && store.askDeleteClient(client.id, client.name)}
				>
					<span class="menu-label"><Icon name="delete" /> {t('confirm.delete_client_title')}</span>
					{#if invoices > 0}<span class="menu-reason">{t('clients.delete_blocked')}</span>{/if}
				</button>
			{/if}
		</ActionMenu>
	</div>
{/snippet}

<div class="page">
	<PageHeader title={t('nav.clients')} subtitle={t('clients.subtitle')}>
		{#snippet actions()}
			{#if store.canWrite}
				<button type="button" class="btn btn-primary" onclick={() => store.openClientForm(null)}><Icon name="add" /> {t('clients.new')}</button>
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
				placeholder={t(phoneCards.current ? 'clients.search_hint_short' : 'clients.search_hint')}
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

	<p class="sr-only" role="status">{store.dataLoaded ? t('clients.results', { count: visible.length }) : ''}</p>

	<section class="card">
		<div class="row">
			<h2 class="section-title">{t('clients.list')}</h2>
			{#if store.dataLoaded}<span class="badge accent">{visible.length}</span>{/if}
		</div>
		{#if store.dataStatus === 'error'}
			<ErrorState onretry={() => store.retryLoad()} />
		{:else if !store.dataLoaded}
			<Skeleton rows={3} height="2.4em" />
		{:else if visible.length === 0}
			{#if store.clients.length === 0}
				<EmptyState icon="people" title={t('clients.empty_title')} message={t('clients.empty_message')} />
			{:else}
				<EmptyState icon="noResults" title={t('empty.no_results')} message={t('clients.empty_filtered')} />
			{/if}
		{:else}
			<DataList rows={ordered.slice(range.start, range.end)} presorted bind:sort onsort={() => (store.clientPage = 0)} key={(client) => client.id ?? 0} {columns} actions={rowActions} caption={t('clients.table_caption')} />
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
		font-size: var(--font-sm);
	}

	.nowrap {
		white-space: nowrap;
	}

	/* Announced to assistive technology only. */
	.sr-only {
		position: absolute;
		width: 1px;
		height: 1px;
		margin: -1px;
		padding: 0;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
	}

	.labelled {
		gap: 6px;
		justify-content: flex-start;
	}

</style>
