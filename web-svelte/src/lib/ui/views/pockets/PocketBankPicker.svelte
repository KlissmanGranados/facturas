<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { amount, displayDate, pocketCandidateFilter, type BankAccount, type BankMovement, type PocketAmounts, type PocketBankMovement } from '#lib/domain';
	import { latestSearch } from '#lib/application/services-latest';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import DataList, { type Column } from '../../components/DataList.svelte';
	import DateField from '../../components/DateField.svelte';
	import Icon from '../../components/Icon.svelte';
	import Modal from '../../components/Modal.svelte';
	import { icons } from '../../icons';

	interface Props {
		/** Figures typed in the movement form (0 when empty): the closest movements come first. */
		target: PocketAmounts;
		onpick: (movement: PocketBankMovement) => void;
		onclose: () => void;
	}

	let { target, onpick, onclose }: Props = $props();

	const DEBOUNCE_MS = 300;
	const CANDIDATE_LIMIT = 200;
	const store = app();
	let filter = $state(pocketCandidateFilter());
	let candidates = $state<BankMovement[]>([]);
	let accounts = $state<BankAccount[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);
	const accountOf = $derived(new Map(accounts.map((item) => [item.id, item])));

	const columns: Column<BankMovement>[] = $derived([
		{ id: 'date', label: t('col.date'), cell: dateCell, primary: true },
		{ id: 'reference', label: t('banks.col_reference'), cell: referenceCell, hideOnMobile: true },
		{ id: 'bank', label: t('banks.col_bank'), cell: bankCell },
		{ id: 'description', label: t('banks.col_description'), cell: descriptionCell },
		{ id: 'amount', label: t('col.amount'), cell: amountCell, align: 'end' }
	]);

	const search = latestSearch<BankMovement[]>({
		delay: DEBOUNCE_MS,
		load: (signal) => {
			const account = store.account;
			if (!account) return Promise.resolve([]);
			return store.pocketService.candidates(account, target, { ...$state.snapshot(filter), limit: CANDIDATE_LIMIT }, signal);
		},
		onStart: () => (loading = true),
		onResult: (found) => {
			candidates = found;
			error = null;
		},
		onError: (failure) => (error = store.fail(failure)),
		onSettled: () => (loading = false)
	});
	let searched = false;

	$effect(() => {
		void $state.snapshot(filter);
		untrack(() => (searched ? search.schedule() : search.now()));
		searched = true;
	});

	$effect(() => () => search.cancel());

	onMount(async () => {
		const account = store.account;
		if (account) accounts = (await store.take(store.bankService.accounts(account))) ?? [];
	});

	function submit(event: SubmitEvent) {
		event.preventDefault();
		search.now();
	}

	function pick(movement: BankMovement) {
		const bank = accountOf.get(movement.bankAccountId);
		onpick({
			id: movement.id,
			bookedOn: movement.bookedOn,
			reference: movement.reference,
			description: movement.description,
			amountCents: movement.amountCents,
			accountAlias: bank?.alias ?? '',
			currencyCode: bank?.currencyCode ?? ''
		});
	}
</script>

{#snippet dateCell(movement: BankMovement)}<span class="nowrap">{displayDate(movement.bookedOn)}</span>{/snippet}
{#snippet referenceCell(movement: BankMovement)}<span class="nowrap">{movement.reference}</span>{/snippet}
{#snippet bankCell(movement: BankMovement)}<span class="nowrap">{accountOf.get(movement.bankAccountId)?.alias ?? icons.emptyCell}</span>{/snippet}
{#snippet descriptionCell(movement: BankMovement)}{movement.description}{/snippet}
{#snippet amountCell(movement: BankMovement)}<span class="nowrap">{amount(movement.amount)} {accountOf.get(movement.bankAccountId)?.currencyCode ?? ''}</span>{/snippet}

<Modal title={t('picker.title')} width={880} {onclose}>
	<div class="stack">
		<p class="muted hint">{t('pockets.picker_hint')}</p>
		<form class="filters" onsubmit={submit}>
			<div class="field">
				<label class="field-label" for="pocket-pick-q">{t('picker.search_reference')}</label>
				<input id="pocket-pick-q" class="input" bind:value={filter.q} />
			</div>
			<div class="field">
				<label class="field-label" for="pocket-pick-amount">{t('picker.search_amount')}</label>
				<input id="pocket-pick-amount" class="input" inputmode="decimal" bind:value={filter.amount} />
			</div>
			<div class="field">
				<label class="field-label" for="pocket-pick-from">{t('banks.filter_from')}</label>
				<DateField id="pocket-pick-from" bind:value={filter.dateFrom} />
			</div>
			<div class="field">
				<label class="field-label" for="pocket-pick-to">{t('banks.filter_to')}</label>
				<DateField id="pocket-pick-to" bind:value={filter.dateTo} />
			</div>
			<button type="submit" class="btn"><Icon name="search" /> {t('picker.search')}</button>
		</form>
		{#if error}<div class="alert" role="alert">{error}</div>{/if}
		{#if candidates.length === 0 && !loading}
			<p class="muted hint">{t('picker.empty')}</p>
		{:else}
			<DataList rows={candidates} key={(movement) => movement.id} {columns}>
				{#snippet actions(movement)}
					<button type="button" class="btn btn-primary" onclick={() => pick(movement)}>{t('picker.select')}</button>
				{/snippet}
			</DataList>
		{/if}
	</div>
</Modal>

<style>
	.hint {
		margin: 0;
		font-size: var(--font-sm);
	}

	.filters {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(150px, 100%), 1fr));
		gap: var(--space-sm) var(--space-md);
		align-items: end;
	}

	.nowrap {
		white-space: nowrap;
	}
</style>
