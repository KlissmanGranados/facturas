<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import {
		displayDate,
		isoDate,
		newPocketMovementDraft,
		POCKET_PAGE_SIZE,
		pocketDraft,
		pocketMovementDraft,
		type Pocket,
		type PocketMovement,
		type PocketMovementDraft,
		type PocketMovementKind
	} from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import DataList, { type Column } from '../../components/DataList.svelte';
	import EmptyState from '../../components/EmptyState.svelte';
	import ErrorState from '../../components/ErrorState.svelte';
	import Icon from '../../components/Icon.svelte';
	import PageHeader from '../../components/PageHeader.svelte';
	import StatCard from '../../components/StatCard.svelte';
	import { icons } from '../../icons';
	import { paths } from '../../paths';
	import ActionMenu from '../invoice/ActionMenu.svelte';
	import { pocketMoney, signedPocketMoney } from './money';
	import PocketFilesModal from './PocketFilesModal.svelte';
	import PocketFormModal from './PocketFormModal.svelte';
	import PocketMovementModal from './PocketMovementModal.svelte';

	let { pocketId }: { pocketId: number } = $props();

	const store = app();
	let pocket = $state<Pocket | null>(null);
	let movements = $state<PocketMovement[]>([]);
	let more = $state(false);
	let loading = $state(false);
	let error = $state<string | null>(null);
	let editingPocket = $state(false);
	let form = $state<{ draft: PocketMovementDraft; edited: PocketMovement | null } | null>(null);
	let files = $state<PocketMovement | null>(null);
	/** Drops the answers that a newer load replaced. */
	let generation = 0;

	const code = $derived(pocket?.currencyCode ?? '');

	const columns: Column<PocketMovement>[] = $derived([
		{ id: 'date', label: t('col.date'), cell: dateCell, primary: true },
		{ id: 'description', label: t('col.description'), cell: descriptionCell },
		{ id: 'bank', label: t('pockets.bank_title'), cell: bankCell },
		{ id: 'files', label: t('pockets.files_title'), cell: filesCell },
		{ id: 'amount', label: t('col.amount'), cell: amountCell, align: 'end' }
	]);

	onMount(() => void load());

	/** The balance and the first page of the history, read together so they agree. */
	async function load() {
		const account = store.account;
		if (!account) return;
		const mine = ++generation;
		loading = true;
		error = null;
		try {
			const [found, page] = await Promise.all([store.pocketService.get(account, pocketId), store.pocketService.movements(account, pocketId)]);
			if (mine !== generation) return;
			pocket = found;
			movements = page;
			more = page.length === POCKET_PAGE_SIZE;
		} catch (failure) {
			if (mine === generation) error = store.fail(failure);
		} finally {
			if (mine === generation) loading = false;
		}
	}

	async function loadMore() {
		const account = store.account;
		if (!account || loading) return;
		const mine = ++generation;
		loading = true;
		const page = await store.take(store.pocketService.movements(account, pocketId, movements.length));
		if (mine !== generation) return;
		loading = false;
		if (!page) return;
		// A movement added elsewhere shifts the pages: a row already shown is not repeated.
		const shown = new Set(movements.map((item) => item.id));
		movements = [...movements, ...page.filter((item) => !shown.has(item.id))];
		more = page.length === POCKET_PAGE_SIZE;
	}

	function start(kind: PocketMovementKind) {
		form = { draft: newPocketMovementDraft(kind, isoDate(new Date())), edited: null };
	}

	function saved() {
		form = null;
		void load();
	}

	function askDeleteMovement(movement: PocketMovement) {
		store.confirm({
			title: t('pockets.delete_movement_title'),
			message: t(movement.bankMovement ? 'pockets.delete_movement_linked' : 'pockets.delete_movement_message', {
				amount: signedPocketMoney(movement.balanceChangeCents, code),
				date: displayDate(movement.bookedOn)
			}),
			confirmLabel: t('action.delete'),
			onConfirm: async () => {
				if (!store.account) return;
				await store.pocketService.deleteMovement(store.account, pocketId, movement.id);
				store.toastOk(t('pockets.movement_deleted'));
				await load();
			}
		});
	}

	function askDeletePocket(target: Pocket) {
		store.confirm({
			title: t('pockets.delete_title'),
			message: t('pockets.delete_message', { name: target.name }),
			confirmLabel: t('action.delete'),
			onConfirm: async () => {
				if (!store.account) return;
				await store.pocketService.delete(store.account, target.id);
				store.toastOk(t('pockets.deleted'));
				await goto(paths.pockets, { replaceState: true });
			}
		});
	}
</script>

{#snippet dateCell(item: PocketMovement)}<span class="nowrap">{displayDate(item.bookedOn)}</span>{/snippet}
{#snippet descriptionCell(item: PocketMovement)}
	<span class="wrap">{item.description || t(item.kind === 'deposit' ? 'pockets.kind_deposit' : 'pockets.kind_withdrawal')}</span>
{/snippet}
{#snippet bankCell(item: PocketMovement)}
	{#if item.bankMovement}
		<span class="badge success">{t('banks.movement_matched')}</span>
		<span class="muted small">{item.bankMovement.accountAlias} {item.bankMovement.reference}</span>
	{:else}
		<span class="muted">{icons.emptyCell}</span>
	{/if}
{/snippet}
{#snippet filesCell(item: PocketMovement)}
	{#if item.attachmentCount > 0}
		<button type="button" class="btn-link" onclick={() => (files = item)}><Icon name="attach" /> {t('pockets.file_count', { count: item.attachmentCount })}</button>
	{:else}
		<span class="muted">{icons.emptyCell}</span>
	{/if}
{/snippet}
{#snippet amountCell(item: PocketMovement)}
	<span class="nowrap amount" class:out={item.balanceChangeCents < 0}>{signedPocketMoney(item.balanceChangeCents, code)}</span>
	{#if item.feeCents > 0}<span class="muted small fee">{t('pockets.fee_of', { amount: pocketMoney(item.feeCents, code) })}</span>{/if}
{/snippet}

<div class="page">
	<a class="back" href={paths.pockets}><Icon name="previous" /> {t('pockets.back')}</a>
	{#if error}
		<ErrorState message={error} onretry={load} />
	{:else}
		<PageHeader title={pocket?.name ?? t('nav.pockets')} subtitle={pocket?.description ?? ''}>
			{#snippet actions()}
				{#if store.canWrite && pocket}
					{@const current = pocket}
					<ActionMenu label={t('action.more')}>
						{#snippet trigger()}<Icon name="more" />{/snippet}
						<button type="button" role="menuitem" onclick={() => (editingPocket = true)}><Icon name="edit" /> {t('pockets.edit')}</button>
						<button
							type="button"
							role="menuitem"
							class="danger"
							disabled={current.movementCount > 0}
							title={current.movementCount > 0 ? t('pockets.delete_blocked') : ''}
							onclick={() => askDeletePocket(current)}
						>
							<span class="menu-label"><Icon name="delete" /> {t('pockets.delete_title')}</span>
							{#if current.movementCount > 0}<span class="menu-reason">{t('pockets.delete_blocked')}</span>{/if}
						</button>
					</ActionMenu>
				{/if}
			{/snippet}
		</PageHeader>

		<section class="summary" aria-label={t('pockets.balance')}>
			<div class="card balance">
				<span class="muted">{t('pockets.balance')}{code ? ` · ${code}` : ''}</span>
				<strong data-testid="pocket-balance">{pocket ? pocketMoney(pocket.balanceCents, code) : icons.emptyCell}</strong>
				{#if pocket && pocket.feesCents > 0}<span class="muted small" data-testid="pocket-fees">{t('pockets.fees_total', { amount: pocketMoney(pocket.feesCents, code) })}</span>{/if}
				{#if store.canWrite}
					<div class="row">
						<button type="button" class="btn btn-primary" disabled={!pocket} onclick={() => start('deposit')}><Icon name="add" /> {t('pockets.deposit')}</button>
						<button type="button" class="btn" disabled={!pocket || pocket.balanceCents <= 0} onclick={() => start('withdrawal')}><Icon name="money" /> {t('pockets.withdraw')}</button>
					</div>
				{/if}
			</div>
			<StatCard icon="add" tone="success" label={t('pockets.deposited')} value={pocketMoney(pocket?.depositedCents ?? 0, code)} loading={!pocket} />
			<StatCard icon="money" tone="warning" label={t('pockets.withdrawn')} value={pocketMoney(pocket?.withdrawnCents ?? 0, code)} loading={!pocket} />
		</section>

		<section class="card">
			<h2 class="section-title">{t('pockets.history')}</h2>
			{#if pocket && movements.length === 0}
				<EmptyState icon="money" title={t('pockets.history_empty_title')} message={t('pockets.history_empty_message')} />
			{:else}
				<DataList rows={movements} key={(item) => item.id} {columns} caption={t('pockets.history')} actions={store.canWrite ? rowActions : undefined} />
				{#if more}
					<button type="button" class="btn more" disabled={loading} onclick={loadMore}>{t('banks.load_more_loaded', { count: movements.length })}</button>
				{/if}
			{/if}
		</section>
	{/if}
</div>

{#snippet rowActions(item: PocketMovement)}
	<div class="row">
		<button type="button" class="btn btn-icon" title={t('action.edit')} aria-label={t('action.edit')} onclick={() => (form = { draft: pocketMovementDraft(item), edited: item })}><Icon name="edit" /></button>
		<button type="button" class="btn btn-icon danger" title={t('action.delete')} aria-label={t('action.delete')} onclick={() => askDeleteMovement(item)}><Icon name="delete" /></button>
	</div>
{/snippet}

{#if pocket && editingPocket}
	<PocketFormModal
		initial={pocketDraft(pocket)}
		currencyLocked={pocket.movementCount > 0}
		onsaved={(updated) => {
			pocket = updated;
			editingPocket = false;
			store.toastOk(t('pockets.saved'));
		}}
		onclose={() => (editingPocket = false)}
	/>
{/if}
{#if pocket && form}
	<PocketMovementModal {pocket} initial={form.draft} edited={form.edited} onsaved={saved} onclose={() => (form = null)} />
{/if}
{#if files}
	<PocketFilesModal movement={files} onclose={() => (files = null)} />
{/if}

<style>
	.back {
		display: inline-flex;
		align-items: center;
		align-self: flex-start;
		gap: var(--space-xs);
		min-height: 32px;
	}

	.summary {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: var(--space-md);
	}

	.balance {
		display: flex;
		flex-direction: column;
		grid-column: 1 / -1;
		gap: var(--space-xs);
		border-color: var(--accent);
	}

	.balance strong {
		font-size: clamp(26px, 8vw, 36px);
		font-variant-numeric: tabular-nums;
		line-height: 1.2;
		overflow-wrap: anywhere;
	}

	.balance .row {
		margin-top: var(--space-sm);
	}

	@media (min-width: 900px) {
		.summary {
			grid-template-columns: 2fr 1fr 1fr;
		}

		.balance {
			grid-column: auto;
		}
	}

	.nowrap {
		white-space: nowrap;
	}

	.wrap {
		overflow-wrap: anywhere;
	}

	.small {
		font-size: var(--font-xs);
	}

	.fee {
		display: block;
		white-space: nowrap;
	}

	.amount {
		color: var(--success);
		font-variant-numeric: tabular-nums;
		font-weight: 600;
	}

	.amount.out {
		color: var(--danger);
	}

	.more {
		margin-top: var(--space-md);
	}
</style>
