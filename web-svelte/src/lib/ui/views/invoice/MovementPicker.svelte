<script lang="ts">
	import { untrack } from 'svelte';
	import DateField from '#lib/ui/components/DateField.svelte';
	import { amount, canMarkPaid, displayDate, emptyMovementFilter, movementDirectionFor, type BankAccount, type BankLinks, type BankMovement, type Invoice } from '#lib/domain';
	import { bankErrorMessage, isConfirmableLinkError } from '#lib/application/banks';
	import { latestSearch } from '#lib/application/services-latest';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import { icons } from '../../icons';
	import Icon from '../../components/Icon.svelte';
	import DataList, { type Column } from '../../components/DataList.svelte';
	import Modal from '../../components/Modal.svelte';

	interface Props {
		invoice: Invoice;
		remainingCents: number | null;
		currencyCode: string;
		onlinked: (links: BankLinks) => void;
		onclose: () => void;
	}

	let { invoice, remainingCents, currencyCode, onlinked, onclose }: Props = $props();

	const store = app();
	const invoiceId = $derived(invoice.id as number);
	const direction = $derived(movementDirectionFor(invoice.direction));
	let filter = $state(emptyMovementFilter());
	let candidates = $state<BankMovement[]>([]);
	let loading = $state(false);
	let markPaid = $state(false);
	let error = $state<string | null>(null);
	/** A movement whose amount did not match, waiting for the user's confirmation. */
	let mismatch = $state<{ movement: BankMovement; message: string } | null>(null);
	let busy = $state(false);
	/** Typing waits this long for a pause before asking the server. */
	const DEBOUNCE_MS = 300;
	let accounts = $state<BankAccount[]>([]);
	const bankLabel = $derived(new Map(accounts.map((item) => [item.id, item.alias])));

	const columns: Column<BankMovement>[] = $derived([
		{ id: 'date', label: t('col.date'), cell: dateCell, primary: true },
		{ id: 'reference', label: t('banks.col_reference'), cell: referenceCell, hideOnMobile: true },
		{ id: 'bank', label: t('banks.col_bank'), cell: bankCell, hideOnMobile: true },
		{ id: 'description', label: t('banks.col_description'), cell: descriptionCell },
		{ id: 'amount', label: `${t('col.amount')} (${currencyCode})`, cell: amountCell, align: 'end' }
	]);

	// Only the latest answer is shown, and typing waits for a pause (the first load and Enter run at once).
	// The bank port takes no abort signal yet, so a superseded request is dropped on arrival, not cancelled.
	const picker = latestSearch<BankMovement[]>({
		delay: DEBOUNCE_MS,
		load: () => {
			const account = store.account;
			if (!account) return Promise.resolve([]);
			return store.bankService.candidates(account, invoice.direction, remainingCents, { ...$state.snapshot(filter), limit: 200 });
		},
		onStart: () => (loading = true),
		onResult: (found) => {
			candidates = found;
			error = null;
		},
		onError: (failure) => {
			if (store.fail(failure) !== null) error = bankErrorMessage(failure, t);
		},
		onSettled: () => (loading = false)
	});
	let searched = false;

	$effect(() => {
		// What the search depends on: any filter field, the invoice's direction, the remaining amount and the account.
		void $state.snapshot(filter);
		void invoice.direction;
		void remainingCents;
		void store.account;
		untrack(() => (searched ? picker.schedule() : picker.now()));
		searched = true;
	});

	$effect(() => () => picker.cancel());

	$effect(() => {
		const account = store.account;
		if (!account) return;
		let current = true;
		store.bankService
			.accounts(account)
			.then((loaded) => {
				if (current) accounts = loaded;
			})
			.catch((failure) => {
				if (current) store.report(failure);
			});
		return () => {
			current = false;
		};
	});

	function submit(event: SubmitEvent) {
		event.preventDefault();
		picker.now();
	}

	async function link(movement: BankMovement, confirmed: boolean) {
		const account = store.account;
		if (!account || busy) return;
		busy = true;
		error = null;
		try {
			const updated = await store.bankService.link(account, invoiceId, {
				movementId: movement.id,
				confirmAmountMismatch: confirmed,
				markPaid: markPaid && canMarkPaid(invoice.status)
			});
			onlinked(updated);
		} catch (failure) {
			if (store.fail(failure) === null) return;
			const message = bankErrorMessage(failure, t);
			if (!confirmed && isConfirmableLinkError(failure)) mismatch = { movement, message };
			else {
				mismatch = null;
				error = message;
				picker.now();
			}
		} finally {
			busy = false;
		}
	}
</script>

{#snippet dateCell(movement: BankMovement)}<span class="nowrap">{displayDate(movement.bookedOn)}</span>{/snippet}
{#snippet referenceCell(movement: BankMovement)}<span class="nowrap">{movement.reference}</span>{/snippet}
{#snippet bankCell(movement: BankMovement)}<span class="nowrap">{bankLabel.get(movement.bankAccountId) ?? icons.emptyCell}</span>{/snippet}
{#snippet descriptionCell(movement: BankMovement)}{movement.description}{/snippet}
{#snippet amountCell(movement: BankMovement)}<span class="nowrap">{amount(Math.abs(movement.amount))}</span>{/snippet}

<Modal title={t('picker.title')} width={880} {onclose}>
	<div class="stack">
		<p class="muted hint">{t('picker.subtitle', { direction: t(direction === 'debit' ? 'picker.direction_debit' : 'picker.direction_credit') })}</p>
		<form class="filters" onsubmit={submit}>
			<div class="field">
				<label class="field-label" for="pick-q">{t('picker.search_reference')}</label>
				<input id="pick-q" class="input" bind:value={filter.q} />
			</div>
			<div class="field">
				<label class="field-label" for="pick-amount">{t('picker.search_amount')}</label>
				<input id="pick-amount" class="input" inputmode="decimal" bind:value={filter.amount} />
			</div>
			<div class="field">
				<label class="field-label" for="pick-from">{t('banks.filter_from')}</label>
				<DateField id="pick-from" bind:value={filter.dateFrom} />
			</div>
			<div class="field">
				<label class="field-label" for="pick-to">{t('banks.filter_to')}</label>
				<DateField id="pick-to" bind:value={filter.dateTo} />
			</div>
			<button type="submit" class="btn"><Icon name="search" /> {t('picker.search')}</button>
		</form>

		{#if canMarkPaid(invoice.status)}
			<label class="checkbox"><input type="checkbox" bind:checked={markPaid} /> {t('picker.mark_paid')}</label>
		{/if}

		{#if error}
			<div class="alert" role="alert">{error}</div>
		{/if}

		{#if mismatch}
			<div class="alert warning" role="alertdialog" aria-label={t('picker.mismatch_title')}>
				<strong>{t('picker.mismatch_title')}</strong>
				<p>{mismatch.message}</p>
				<p>{t('picker.mismatch_hint')}</p>
				<div class="row">
					<button type="button" class="btn btn-primary" disabled={busy} onclick={() => mismatch && link(mismatch.movement, true)}>{t('picker.mismatch_confirm')}</button>
					<button type="button" class="btn" onclick={() => (mismatch = null)}>{t('picker.mismatch_cancel')}</button>
				</div>
			</div>
		{/if}

		{#if candidates.length === 0 && !loading}
			<p class="muted">{t('picker.empty')}</p>
		{:else}
			<DataList rows={candidates} key={(movement) => movement.id} {columns}>
				{#snippet actions(movement)}
					<button type="button" class="btn btn-primary" disabled={busy} onclick={() => link(movement, false)}>{t('picker.select')}</button>
				{/snippet}
			</DataList>
		{/if}
	</div>
</Modal>

<style>
	.hint {
		margin: 0;
		font-size: 12.5px;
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

	p {
		margin: var(--space-xs) 0;
	}
</style>
