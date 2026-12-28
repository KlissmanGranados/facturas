<script lang="ts">
	import DateField from '#lib/ui/components/DateField.svelte';
	import { untrack } from 'svelte';
	import { MediaQuery } from 'svelte/reactivity';
	import {
		accountId,
		activeMovementFilterCount,
		amount,
		displayDate,
		emptyMovementFilter,
		MOVEMENT_PAGE_SIZE,
		MOVEMENT_STATUSES,
		type BankAccount,
		type BankMovement
	} from '#lib/domain';
	import { bankErrorMessage } from '#lib/application/banks';
	import { t } from '#lib/i18n/index.svelte';
	import { app, pendingKey } from '../../app.svelte';
	import { icons } from '../../icons';
	import { pocketPath } from '../../paths';
	import Icon from '../../components/Icon.svelte';
	import { MOVEMENT_STATUS_TONE, movementDirectionLabel, movementStatusLabel } from '../../labels';
	import DataList, { type Column } from '../../components/DataList.svelte';
	import EmptyState from '../../components/EmptyState.svelte';

	interface Props {
		accounts: BankAccount[];
		/** Changes when the accounts or their imports really changed, so the list reloads. */
		refreshKey: number;
	}

	let { accounts, refreshKey }: Props = $props();

	const store = app();
	let filter = $state(emptyMovementFilter());
	let list = $state<BankMovement[]>([]);
	let more = $state(false);
	let loading = $state(false);
	let exporting = $state(false);
	/** Drops answers of a search that a newer one replaced. */
	let generation = 0;
	/** Phones get collapsible filters and compact rows. */
	const phone = new MediaQuery('max-width: 767px');
	let filtersOpen = $state(false);
	const filterCount = $derived(activeMovementFilterCount(filter));


	const columns: Column<BankMovement>[] = [
		{ id: 'date', label: t('col.date'), cell: dateCell, primary: true },
		{ id: 'reference', label: t('banks.col_reference'), cell: referenceCell, hideOnMobile: true },
		{ id: 'description', label: t('banks.col_description'), cell: descriptionCell },
		{ id: 'bank', label: t('banks.col_bank'), cell: bankCell, hideOnMobile: true },
		{ id: 'amount', label: t('col.amount'), cell: amountCell, align: 'end' },
		{ id: 'status', label: t('col.status'), cell: statusCell },
		{ id: 'invoice', label: t('banks.col_invoice'), cell: invoiceCell }
	];

	const bankLabel = $derived(new Map(accounts.map((item) => [item.id, item.alias])));

	$effect(() => {
		void refreshKey;
		// The search depends on which account is active, not on the object: a refreshed account list must not search again.
		void (store.account && accountId(store.account));
		untrack(() => void search(false));
	});

	async function exportAll() {
		if (exporting) return;
		exporting = true;
		try {
			await store.exportAllMovements($state.snapshot(filter));
		} finally {
			exporting = false;
		}
	}

	async function search(append: boolean) {
		const account = store.account;
		if (!account) return;
		const mine = ++generation;
		loading = true;
		try {
			const offset = append ? list.length : 0;
			const page = await store.bankService.movements(account, { ...$state.snapshot(filter), limit: MOVEMENT_PAGE_SIZE, offset });
			if (mine !== generation) return;
			list = append ? [...list, ...page] : page;
			if (append) store.movementSelection.sync(list.map((row) => row.id));
			else store.movementSelection.reset(list.map((row) => row.id));
			more = page.length === MOVEMENT_PAGE_SIZE;
		} catch (error) {
			if (mine === generation) store.report(error);
		} finally {
			if (mine === generation) loading = false;
		}
	}

	function submit(event: SubmitEvent) {
		event.preventDefault();
		void search(false);
	}

	function clear() {
		filter = emptyMovementFilter();
		void search(false);
	}

</script>

{#snippet exportButton()}
	<button type="button" class="btn push" disabled={list.length === 0 || exporting} onclick={exportAll}>
		<Icon name="download" /> {exporting ? t('banks.exporting') : t('banks.export_all')}
	</button>
{/snippet}
{#snippet dateCell(item: BankMovement)}<span class="nowrap">{displayDate(item.bookedOn)}</span>{/snippet}
{#snippet referenceCell(item: BankMovement)}<span class="nowrap">{item.reference}</span>{/snippet}
{#snippet descriptionCell(item: BankMovement)}{item.description}{/snippet}
{#snippet bankCell(item: BankMovement)}<span class="muted">{bankLabel.get(item.bankAccountId) ?? icons.emptyCell}</span>{/snippet}
{#snippet amountCell(item: BankMovement)}<span class="nowrap" class:debit={item.direction === 'debit'} title={movementDirectionLabel(item.direction)}>{amount(item.amount)}</span>{/snippet}
{#snippet statusCell(item: BankMovement)}<span class="badge {MOVEMENT_STATUS_TONE[item.reconciliationStatus]}">{movementStatusLabel(item.reconciliationStatus)}</span>{/snippet}
{#snippet invoiceCell(item: BankMovement)}
	{#if item.linkedInvoiceId !== null}
		<button type="button" class="btn-link" onclick={() => item.linkedInvoiceId !== null && store.openDetail(item.linkedInvoiceId)}>{t('banks.open_invoice')}</button>
	{:else if item.linkedPocketId !== null}
		<a class="btn-link" href={pocketPath(item.linkedPocketId)}>{t('banks.open_pocket')}</a>
	{:else}
		<span class="muted">{icons.emptyCell}</span>
	{/if}
{/snippet}

<section class="card movements-card">
	<h2 class="section-title">{t('banks.movements')}</h2>
	{#if phone.current}
		<div class="row mobile-bar">
			<button type="button" class="toggle btn" aria-expanded={filtersOpen} aria-controls="movement-filter-fields" onclick={() => (filtersOpen = !filtersOpen)}>
				<Icon name="search" /> {t('banks.filters')}
				{#if filterCount > 0}<span class="badge accent">{filterCount}</span>{/if}
				<span aria-hidden="true">{filtersOpen ? '▴' : '▾'}</span>
			</button>
			{@render exportButton()}
		</div>
	{/if}
	{#if !phone.current || filtersOpen}
	<form id="movement-filter-fields" class="filters" onsubmit={submit}>
		<div class="field">
			<label class="field-label" for="mv-account">{t('banks.filter_account')}</label>
			<select id="mv-account" class="select" bind:value={filter.bankAccountId}>
				<option value={null}>{t('banks.filter_all')}</option>
				{#each accounts as item (item.id)}
					<option value={item.id}>{item.alias}</option>
				{/each}
			</select>
		</div>
		<div class="field">
			<label class="field-label" for="mv-status">{t('banks.filter_status')}</label>
			<select id="mv-status" class="select" bind:value={filter.status}>
				<option value="">{t('banks.filter_all')}</option>
				{#each MOVEMENT_STATUSES as status (status)}
					<option value={status}>{movementStatusLabel(status)}</option>
				{/each}
			</select>
		</div>
		<div class="field">
			<label class="field-label" for="mv-direction">{t('banks.filter_direction')}</label>
			<select id="mv-direction" class="select" bind:value={filter.direction}>
				<option value="">{t('banks.filter_all')}</option>
				<option value="credit">{t('banks.credit')}</option>
				<option value="debit">{t('banks.debit')}</option>
			</select>
		</div>
		<div class="field">
			<label class="field-label" for="mv-q">{t('banks.filter_search')}</label>
			<input id="mv-q" class="input" bind:value={filter.q} />
		</div>
		<div class="field">
			<label class="field-label" for="mv-amount">{t('banks.filter_amount')}</label>
			<input id="mv-amount" class="input" inputmode="decimal" bind:value={filter.amount} />
		</div>
		<div class="field">
			<label class="field-label" for="mv-from">{t('banks.filter_from')}</label>
			<DateField id="mv-from" bind:value={filter.dateFrom} />
		</div>
		<div class="field">
			<label class="field-label" for="mv-to">{t('banks.filter_to')}</label>
			<DateField id="mv-to" bind:value={filter.dateTo} />
		</div>
		<div class="buttons">
			<div class="row">
				<button type="submit" class="btn btn-primary"><Icon name="search" /> {t('banks.filter_apply')}</button>
				<button type="button" class="btn" onclick={clear}>{t('banks.filter_clear')}</button>
			</div>
			{#if !phone.current}{@render exportButton()}{/if}
		</div>
	</form>
	{/if}

	{#if list.length === 0 && !loading}
		<EmptyState icon="noResults" title={t('banks.movements_empty_title')} message={t('banks.movements_empty_message')} />
	{:else if phone.current}
		<ul class="compact">
			{#each list as item (item.id)}
				<li class="mv">
					<label class="mv-check">
						<input type="checkbox" aria-label={t('list.select_row')} checked={store.movementSelection.isSelected(item.id)} onchange={() => store.movementSelection.toggle(item.id)} />
					</label>
					<div class="mv-body">
						<div class="mv-top">
							<span class="nowrap muted">{displayDate(item.bookedOn)}</span>
							<span class="nowrap amount" class:debit={item.direction === 'debit'} title={movementDirectionLabel(item.direction)}>{amount(item.amount)}</span>
						</div>
						<div class="mv-desc">{item.description}</div>
						<div class="mv-meta">
							<span class="badge {MOVEMENT_STATUS_TONE[item.reconciliationStatus]}">{movementStatusLabel(item.reconciliationStatus)}</span>
							{#if item.linkedInvoiceId !== null}
								<button type="button" class="btn-link" onclick={() => item.linkedInvoiceId !== null && store.openDetail(item.linkedInvoiceId)}>{t('banks.open_invoice')}</button>
							{:else if item.linkedPocketId !== null}
								<a class="btn-link" href={pocketPath(item.linkedPocketId)}>{t('banks.open_pocket')}</a>
							{/if}
						</div>
					</div>
				</li>
			{/each}
		</ul>
		{#if store.movementSelection.count > 0}
			<div class="bulk-bar" role="region" aria-label={t('list.selected', { count: store.movementSelection.count })}>
				<strong>{t('list.selected', { count: store.movementSelection.count })}</strong>
				<button
					type="button"
					class="btn btn-primary"
					disabled={store.isPending(pendingKey.exportMovements())}
					aria-busy={store.isPending(pendingKey.exportMovements())}
					onclick={() => store.exportSelectedMovements(list)}
				>
					<Icon name="download" /> {t('banks.export_selected')} ({store.movementSelection.count})
				</button>
			</div>
		{/if}
		{#if more}
			<button type="button" class="btn more" disabled={loading} onclick={() => search(true)}>{t('banks.load_more_loaded', { count: list.length })}</button>
		{/if}
	{:else}
		<DataList rows={list} key={(item) => item.id} {columns} selection={store.movementSelection}>
			{#snippet bulkActions()}
				<button
					type="button"
					class="btn btn-primary"
					disabled={store.isPending(pendingKey.exportMovements())}
					aria-busy={store.isPending(pendingKey.exportMovements())}
					onclick={() => store.exportSelectedMovements(list)}
				>
					<Icon name="download" /> {t('banks.export_selected')} ({store.movementSelection.count})
				</button>
			{/snippet}
		</DataList>
		{#if more}
			<button type="button" class="btn more" disabled={loading} onclick={() => search(true)}>{t('banks.load_more_loaded', { count: list.length })}</button>
		{/if}
	{/if}
</section>

<style>
	.filters {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(170px, 100%), 1fr));
		gap: var(--space-sm) var(--space-md);
		align-items: end;
		margin-bottom: var(--space-md);
	}

	.buttons {
		grid-column: 1 / -1;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-sm) var(--space-md);
	}

	.buttons .push {
		margin-left: auto;
	}

	/* Where the table fits its card, clip (unlike auto) does not turn the wrapper into the scroll
	   container, so the column headers stay under the sticky top bar while the long table scrolls.
	   Narrower widths keep the default horizontal scroll so no column is ever cut off. */
	@media (min-width: 1280px) {
		.movements-card :global(.table-wrap) {
			overflow-x: clip;
		}
	}

	.movements-card :global(.table thead th) {
		position: sticky;
		top: var(--nav-height);
		z-index: 2;
		background: var(--surface);
	}

	.nowrap {
		white-space: nowrap;
	}

	.debit {
		color: var(--danger);
	}

	.more {
		margin-top: var(--space-sm);
	}

	.push {
		margin-left: auto;
	}

	.mobile-bar {
		margin-bottom: var(--space-sm);
	}

	.toggle {
		min-height: 44px;
	}

	.compact {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-sm);
	}

	.mv {
		display: flex;
		align-items: flex-start;
		gap: 4px;
		padding: 6px 12px 6px 0;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
	}

	.mv-check {
		flex: none;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		min-width: 44px;
		min-height: 44px;
		margin-top: -4px;
		cursor: pointer;
	}

	.mv-body {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}

	.mv-top {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
		gap: var(--space-sm);
		font-size: 13px;
	}

	.amount {
		font-weight: 600;
		font-variant-numeric: tabular-nums;
		text-align: right;
	}

	.mv-desc {
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
		overflow-wrap: anywhere;
		font-size: 13.5px;
		line-height: 1.3;
	}

	.mv-meta {
		display: flex;
		align-items: center;
		gap: var(--space-sm);
		font-size: 13px;
	}

	.bulk-bar {
		position: sticky;
		bottom: calc(var(--bottom-nav-height) + env(safe-area-inset-bottom));
		z-index: 10;
		display: flex;
		align-items: center;
		justify-content: space-between;
		flex-wrap: wrap;
		gap: var(--space-sm);
		margin-top: var(--space-sm);
		padding: 10px 14px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		box-shadow: var(--shadow-lg);
	}
</style>
