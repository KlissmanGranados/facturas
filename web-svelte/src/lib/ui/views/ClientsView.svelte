<script lang="ts">
	import { goto } from '$app/navigation';
	import { DOCUMENT_TYPES, emptyFilter, type Client } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app, PAGE_SIZE } from '../app.svelte';
	import { icons } from '../icons';
	import { documentType } from '../labels';
	import { paths } from '../paths';
	import EmptyState from '../components/EmptyState.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import Pagination from '../components/Pagination.svelte';
	import { dash, filterClients, pageRange } from './parts/clients';

	const store = app();

	const visible = $derived(filterClients(store.clients, store.clientQuery, store.clientDocFilter));
	const range = $derived(pageRange(visible.length, store.clientPage, PAGE_SIZE));
	const filtered = $derived(store.clientQuery !== '' || store.clientDocFilter !== '');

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
			<div class="table-wrap">
				<table class="table">
					<thead>
						<tr>
							<th>{t('col.client')}</th>
							<th>{t('col.document')}</th>
							<th>{t('field.phone')}</th>
							<th>{t('field.city')}</th>
							<th>{t('nav.invoices')}</th>
							<th>{t('col.actions')}</th>
						</tr>
					</thead>
					<tbody>
						{#each visible.slice(range.start, range.end) as client (client.id)}
							{@const invoices = store.invoiceCounts.get(client.id ?? 0) ?? 0}
							<tr>
								<td class="name">
									<div class="strong ellipsis" title={client.name}>{client.name}</div>
									{#if client.email}<div class="email muted ellipsis" title={client.email}>{client.email}</div>{/if}
								</td>
								<td class="nowrap">{documentType(client.documentType)} {client.documentNumber}</td>
								<td class="muted">{dash(client.phone)}</td>
								<td class="muted">{dash(client.city)}</td>
								<td>{invoices}</td>
								<td>
									<div class="row actions">
										{#if store.canWrite}
											<button
												type="button"
												class="btn btn-icon"
												title={t('clients.edit')}
												aria-label={t('clients.edit')}
												onclick={() => store.openClientForm(client)}>{icons.edit}</button
											>
										{/if}
										<button
											type="button"
											class="btn btn-icon"
											title={t('clients.see_invoices')}
											aria-label={t('clients.see_invoices')}
											onclick={() => seeInvoices(client)}>{icons.document}</button
										>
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
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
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
		width: 340px;
		max-width: 100%;
	}

	.doc-type {
		width: 180px;
	}

	.strong {
		font-weight: 600;
	}

	.name {
		max-width: 240px;
	}

	.ellipsis {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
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
