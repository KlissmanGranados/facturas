<script lang="ts">
	import { untrack } from 'svelte';
	import {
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
	import { app } from '../../app.svelte';
	import { icons } from '../../icons';
	import { MOVEMENT_STATUS_TONE, movementDirectionLabel, movementStatusLabel } from '../../labels';
	import EmptyState from '../../components/EmptyState.svelte';

	interface Props {
		accounts: BankAccount[];
		/** Changes when imports or accounts changed, so the list reloads. */
		refreshKey: number;
	}

	let { accounts, refreshKey }: Props = $props();

	const store = app();
	let filter = $state(emptyMovementFilter());
	let list = $state<BankMovement[]>([]);
	let more = $state(false);
	let loading = $state(false);
	/** Drops answers of a search that a newer one replaced. */
	let generation = 0;

	const bankLabel = $derived(new Map(accounts.map((item) => [item.id, item.alias])));

	$effect(() => {
		void refreshKey;
		void store.account;
		untrack(() => void search(false));
	});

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

	async function toggleIgnored(item: BankMovement) {
		const account = store.account;
		if (!account) return;
		const ignoring = item.reconciliationStatus !== 'IGNORED';
		try {
			const updated = await store.bankService.setIgnored(account, item.id, ignoring);
			list = list.map((row) => (row.id === updated.id ? updated : row));
			store.toastOk(t(ignoring ? 'toast.movement_ignored' : 'toast.movement_restored'));
		} catch (error) {
			const text = store.fail(error) === null ? null : bankErrorMessage(error, t);
			if (text) store.toastError(text);
		}
	}
</script>

<section class="card">
	<h2 class="section-title">{t('banks.movements')}</h2>
	<form class="filters" onsubmit={submit}>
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
			<input id="mv-from" class="input" type="date" bind:value={filter.dateFrom} />
		</div>
		<div class="field">
			<label class="field-label" for="mv-to">{t('banks.filter_to')}</label>
			<input id="mv-to" class="input" type="date" bind:value={filter.dateTo} />
		</div>
		<div class="row buttons">
			<button type="submit" class="btn btn-primary">{icons.search} {t('banks.filter_apply')}</button>
			<button type="button" class="btn" onclick={clear}>{t('banks.filter_clear')}</button>
		</div>
	</form>

	{#if list.length === 0 && !loading}
		<EmptyState icon={icons.noResults} title={t('banks.movements_empty_title')} message={t('banks.movements_empty_message')} />
	{:else}
		<div class="table-wrap">
			<table class="table">
				<thead>
					<tr>
						<th>{t('col.date')}</th>
						<th>{t('banks.col_reference')}</th>
						<th>{t('banks.col_description')}</th>
						<th>{t('banks.col_bank')}</th>
						<th>{t('col.amount')}</th>
						<th>{t('col.status')}</th>
						<th>{t('banks.col_invoice')}</th>
						{#if store.canWrite}<th>{t('col.actions')}</th>{/if}
					</tr>
				</thead>
				<tbody>
					{#each list as item (item.id)}
						<tr>
							<td class="nowrap">{displayDate(item.bookedOn)}</td>
							<td class="nowrap">{item.reference}</td>
							<td>{item.description}</td>
							<td class="muted">{bankLabel.get(item.bankAccountId) ?? icons.emptyCell}</td>
							<td class="nowrap num" class:debit={item.direction === 'debit'} title={movementDirectionLabel(item.direction)}>{amount(item.amount)}</td>
							<td><span class="badge {MOVEMENT_STATUS_TONE[item.reconciliationStatus]}">{movementStatusLabel(item.reconciliationStatus)}</span></td>
							<td>
								{#if item.linkedInvoiceId !== null}
									<button type="button" class="link" onclick={() => item.linkedInvoiceId !== null && store.openDetail(item.linkedInvoiceId)}>{t('banks.open_invoice')}</button>
								{:else}
									<span class="muted">{icons.emptyCell}</span>
								{/if}
							</td>
							{#if store.canWrite}
								<td>
									{#if item.reconciliationStatus !== 'MATCHED'}
										<button type="button" class="btn" onclick={() => toggleIgnored(item)}>
											{item.reconciliationStatus === 'IGNORED' ? t('banks.restore') : t('banks.ignore')}
										</button>
									{/if}
								</td>
							{/if}
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
		{#if more}
			<button type="button" class="btn more" disabled={loading} onclick={() => search(true)}>{t('banks.load_more')}</button>
		{/if}
	{/if}
</section>

<style>
	.filters {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(170px, 1fr));
		gap: var(--space-sm) var(--space-md);
		align-items: end;
		margin-bottom: var(--space-md);
	}

	.nowrap {
		white-space: nowrap;
	}

	.num {
		text-align: right;
	}

	.debit {
		color: var(--danger);
	}

	.more {
		margin-top: var(--space-sm);
	}

	.link {
		border: 0;
		background: none;
		padding: 0;
		font: inherit;
		color: var(--accent-hover);
		cursor: pointer;
		text-decoration: underline;
		text-underline-offset: 2px;
	}
</style>
