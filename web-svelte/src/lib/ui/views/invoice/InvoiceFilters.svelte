<script lang="ts">
	import { untrack } from 'svelte';
	import { MediaQuery } from 'svelte/reactivity';
	import DateField from '#lib/ui/components/DateField.svelte';
	import { displayDate, emptyFilter, isFilterActive, type InvoiceDirection } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '#lib/ui/app.svelte';
	import BottomSheet from '#lib/ui/components/BottomSheet.svelte';
	import Icon from '#lib/ui/components/Icon.svelte';
	import { PHONE_QUERY } from '#lib/ui/components/popover';
	import { activeChips, clearChip, PERIODS, periodOf, periodRange, quickFilter, type ChipKey, type Period } from './filters';

	const NUMBER_EXAMPLE = '000123';
	const DOCUMENT_EXAMPLE = 'J-12345678-9';
	const DEBOUNCE_MS = 300;

	let { direction }: { direction: InvoiceDirection } = $props();

	const store = app();
	const filter = $derived(store.invoiceFilter);
	const phone = new MediaQuery(PHONE_QUERY);
	const chips = $derived(activeChips(filter));
	const count = $derived(chips.length);
	let sheetOpen = $state(false);
	let trigger: HTMLButtonElement | undefined = $state();

	// "Personalizado" is a choice, not something the dates alone tell (a custom range may equal a preset), so it is remembered.
	let forcedCustom = $state(false);
	const derivedPeriod = $derived(periodOf(filter, new Date()));
	const period = $derived<Period>(forcedCustom ? 'custom' : derivedPeriod);
	// A preset owns its dates; with no period or a custom one the person types them.
	const showDates = $derived(period === 'any' || period === 'custom');

	function periodLabel(value: Period): string {
		return t(`filters.period_${value}`);
	}

	function chipLabel(chip: { key: ChipKey; value: string }): string {
		if (chip.key === 'invoiceNumber') return t('filters.chip_number', { value: chip.value });
		if (chip.key === 'clientDocument') return t('filters.chip_document', { value: chip.value });
		if (period !== 'custom' && period !== 'any') return periodLabel(period);
		const from = filter.dateFrom.trim() === '' ? '…' : displayDate(filter.dateFrom);
		const to = filter.dateTo.trim() === '' ? '…' : displayDate(filter.dateTo);
		return `${from} – ${to}`;
	}

	// Searches run from the debounce below (or at once on Enter / apply), once per distinct filter.
	const keyOf = () => JSON.stringify($state.snapshot(store.invoiceFilter));
	let lastSearched = untrack(keyOf);
	let timer: ReturnType<typeof setTimeout> | undefined;

	function search(event?: SubmitEvent) {
		event?.preventDefault();
		clearTimeout(timer);
		lastSearched = keyOf();
		void store.searchInvoicesAnew();
	}

	$effect(() => {
		const key = keyOf();
		if (key === lastSearched) return;
		clearTimeout(timer);
		timer = setTimeout(search, DEBOUNCE_MS);
		return () => clearTimeout(timer);
	});

	function choosePeriod(value: Period) {
		forcedCustom = value === 'custom';
		const range = periodRange(value, new Date());
		if (range) Object.assign(store.invoiceFilter, range);
		else if (value === 'any') Object.assign(store.invoiceFilter, { dateFrom: '', dateTo: '' });
	}

	function removeChip(key: ChipKey) {
		if (key === 'period') forcedCustom = false;
		store.invoiceFilter = clearChip(store.invoiceFilter, key);
		search();
	}

	function clear() {
		forcedCustom = false;
		store.invoiceFilter = emptyFilter();
		search();
	}

	// Phone quick search: one box for the number or the RIF.
	let quick = $state(untrack(() => store.invoiceFilter.invoiceNumber || store.invoiceFilter.clientDocument));
	$effect(() => {
		const stored = filter.invoiceNumber || filter.clientDocument;
		if (stored !== quick.trim()) untrack(() => (quick = stored));
	});

	// One handler (not bind:value + oninput): effects flush between two listeners and would reset the text before the filter holds it.
	function quickInput(event: Event & { currentTarget: HTMLInputElement }) {
		quick = event.currentTarget.value;
		store.invoiceFilter = quickFilter(store.invoiceFilter, quick);
	}

	function applySheet() {
		search();
		sheetOpen = false;
	}
</script>

{#snippet periodFields(idPrefix: string)}
	<div class="field">
		<label class="field-label" for="{idPrefix}-period">{t('filters.period')}</label>
		<select id="{idPrefix}-period" class="select" value={period} onchange={(event) => choosePeriod(event.currentTarget.value as Period)}>
			{#each PERIODS as value (value)}
				<option {value}>{periodLabel(value)}</option>
			{/each}
		</select>
	</div>
	{#if showDates}
		<div class="field">
			<label class="field-label" for="filter-from">{t('invoices.filter_from')}</label>
			<DateField id="filter-from" bind:value={store.invoiceFilter.dateFrom} />
		</div>
		<div class="field">
			<label class="field-label" for="filter-to">{t('invoices.filter_to')}</label>
			<DateField id="filter-to" bind:value={store.invoiceFilter.dateTo} />
		</div>
	{/if}
{/snippet}

{#snippet chipList()}
	{#if chips.length > 0}
		<ul class="chips" aria-label={t('filters.active')}>
			{#each chips as chip (chip.key)}
				<li>
					<button type="button" class="chip" aria-label={t('filters.remove', { label: chipLabel(chip) })} onclick={() => removeChip(chip.key)}>
						{chipLabel(chip)} <Icon name="close" />
					</button>
				</li>
			{/each}
		</ul>
	{/if}
{/snippet}

{#if phone.current}
	<div class="filter-bar">
		<input
			id="filter-quick"
			class="input"
			type="search"
			enterkeyhint="search"
			placeholder={t('filters.quick')}
			aria-label={t('filters.quick')}
			value={quick}
			oninput={quickInput}
			onkeydown={(event) => event.key === 'Enter' && search()}
		/>
		<button type="button" class="btn" bind:this={trigger} aria-haspopup="dialog" onclick={() => (sheetOpen = true)}>
			<Icon name="search" /> {t('filters.title')}{#if count > 0}&nbsp;({count}){/if}
		</button>
	</div>
	{@render chipList()}
	{#if store.invoiceFilterError}
		<div class="alert" role="alert">{store.invoiceFilterError}</div>
	{/if}
	{#if sheetOpen}
		<BottomSheet title={t('invoices.filters')} onclose={() => (sheetOpen = false)} closeButton>
			<div class="sheet-fields">
				{@render periodFields('filter')}
			</div>
			{#snippet footer()}
				<button type="button" class="btn" disabled={!isFilterActive(filter)} onclick={clear}>{t('invoices.clear_filters')}</button>
				<button type="button" class="btn btn-primary" onclick={applySheet}>{t('filters.apply')}</button>
			{/snippet}
		</BottomSheet>
	{/if}
{:else}
	<form class="card" onsubmit={search}>
		<div class="row-fields">
			<div class="field">
				<label class="field-label" for="filter-number">{t('field.invoice_number')}</label>
				<input id="filter-number" class="input" bind:value={store.invoiceFilter.invoiceNumber} placeholder={t('hint.example', { value: NUMBER_EXAMPLE })} />
			</div>
			<div class="field">
				<label class="field-label" for="filter-document">{direction === 'received' ? t('received.filter_document') : t('invoices.filter_document')}</label>
				<input id="filter-document" class="input" bind:value={store.invoiceFilter.clientDocument} placeholder={t('hint.example', { value: DOCUMENT_EXAMPLE })} />
			</div>
			{@render periodFields('filter')}
			<button type="button" class="btn clear" disabled={!isFilterActive(filter)} onclick={clear}>{t('invoices.clear_filters')}</button>
		</div>
		<!-- Enter inside a text field submits the form; there is no visible search button, filters apply as they change. -->
		<button type="submit" class="visually-hidden" tabindex="-1" aria-hidden="true">{t('action.search')}</button>
		{#if store.invoiceFilterError}
			<div class="alert" role="alert">{store.invoiceFilterError}</div>
		{/if}
	</form>
	{@render chipList()}
{/if}

<style>
	.row-fields {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: var(--space-md);
	}

	.row-fields .field {
		flex: 1 1 170px;
		min-width: 0;
	}

	.clear {
		flex: none;
	}

	.visually-hidden {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
	}

	.filter-bar {
		position: sticky;
		top: var(--nav-height);
		z-index: 5;
		display: flex;
		gap: var(--space-sm);
		padding: var(--space-sm) 0;
		background: var(--bg);
	}

	.filter-bar .input {
		flex: 1;
		min-width: 0;
	}

	.filter-bar .btn {
		flex: none;
		white-space: nowrap;
	}

	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-sm);
		margin: 0;
		padding: 0;
		list-style: none;
	}

	.chips .chip {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		min-height: 36px;
	}

	.sheet-fields {
		display: flex;
		flex-direction: column;
		gap: var(--space-md);
		padding: var(--space-sm) 4px;
	}

	.alert {
		margin: var(--space-sm) 0;
	}
</style>
