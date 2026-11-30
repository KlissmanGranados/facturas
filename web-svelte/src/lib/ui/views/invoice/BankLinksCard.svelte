<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { amount, displayDate, type BankAccount, type BankLinks, type Invoice } from '#lib/domain';
	import { bankErrorMessage } from '#lib/application/banks';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import { icons } from '../../icons';
	import DataList, { type Column } from '../../components/DataList.svelte';
	import MovementPicker from './MovementPicker.svelte';

	interface Props {
		/** A saved invoice (it has an id). */
		invoice: Invoice;
	}

	let { invoice }: Props = $props();

	const store = app();
	let links = $state<BankLinks | null>(null);
	let accounts = $state<BankAccount[]>([]);
	const bankLabel = $derived(new Map(accounts.map((item) => [item.id, item.alias])));
	let picking = $state(false);
	const invoiceId = $derived(invoice.id);
	const actionable = $derived(store.canWrite && invoice.status !== 'ANULADA');

	$effect(() => {
		const id = invoiceId;
		const account = store.account;
		if (id === null || !account) return;
		let current = true;
		Promise.all([store.bankService.links(account, id), store.bankService.accounts(account)])
			.then(([loaded, banks]) => {
				if (!current) return;
				links = loaded;
				accounts = banks;
			})
			.catch((error) => {
				if (current) store.report(error);
			});
		return () => {
			current = false;
		};
	});

	function money(cents: number | null, value: number | null): string {
		return cents === null || value === null ? icons.emptyCell : `${amount(value)} ${links?.currencyCode ?? ''}`.trim();
	}

	type Link = BankLinks['links'][number];
	const columns: Column<Link>[] = [
		{ id: 'date', label: t('col.date'), cell: dateCell },
		{ id: 'reference', label: t('banks.col_reference'), cell: referenceCell, primary: true },
		{ id: 'bank', label: t('banks.col_bank'), cell: bankCell },
		{ id: 'description', label: t('banks.col_description'), cell: descriptionCell },
		{ id: 'amount', label: t('col.amount'), align: 'end', cell: amountCell }
	];

	function linked(updated: BankLinks) {
		links = updated;
		picking = false;
		store.toastOk(t('toast.movement_linked'));
		if (invoiceId !== null) void store.refreshInvoiceStatus(invoiceId);
	}

	function askUnlink(movementId: number, reference: string) {
		const account = store.account;
		const id = invoiceId;
		if (!account || id === null) return;
		store.confirm({
			title: t('confirm.unlink_title'),
			message: t('confirm.unlink_message', { reference }),
			confirmLabel: t('links.unlink'),
			onConfirm: async () => {
				try {
					await store.bankService.unlink(account, id, movementId);
					links = await store.bankService.links(account, id);
					store.toastOk(t('toast.movement_unlinked'));
				} catch (error) {
					const text = store.fail(error) === null ? null : bankErrorMessage(error, t);
					if (text) store.toastError(text);
				}
			}
		});
	}
</script>

{#snippet unlink(link: Link)}
	<button type="button" class="btn" onclick={() => askUnlink(link.movementId, link.movement.reference)}>{t('links.unlink')}</button>
{/snippet}
{#snippet dateCell(link: Link)}<span class="nowrap">{displayDate(link.movement.bookedOn)}</span>{/snippet}
{#snippet referenceCell(link: Link)}<span class="nowrap">{link.movement.reference}</span>{/snippet}
{#snippet bankCell(link: Link)}{bankLabel.get(link.movement.bankAccountId) ?? icons.emptyCell}{/snippet}
{#snippet descriptionCell(link: Link)}{link.movement.description}{/snippet}
{#snippet amountCell(link: Link)}{money(link.movement.amountCents, Math.abs(link.movement.amount))}{/snippet}

{#if links && (links.links.length > 0 || actionable)}
	<section class="links">
		<div class="row head">
			<span class="caption">{t('links.title').toUpperCase()}</span>
			{#if actionable}
				<button type="button" class="btn push" onclick={() => (picking = true)}><Icon name="add" /> {t('links.link')}</button>
			{/if}
		</div>

		<div class="totals">
			<span><span class="muted">{t('links.amount_due')}:</span> <strong>{money(links.amountDueCents, links.amountDue)}</strong></span>
			<span><span class="muted">{t('links.applied')}:</span> <strong>{money(links.appliedCents, links.applied)}</strong></span>
			<span>
				<span class="muted">{t('links.remaining')}:</span>
				{#if links.remainingCents !== null && links.remainingCents < 0 && links.remaining !== null}
					<strong class="over">{t('links.overpaid', { amount: money(links.remainingCents, Math.abs(links.remaining)) })}</strong>
				{:else}
					<strong>{money(links.remainingCents, links.remaining)}</strong>
				{/if}
			</span>
		</div>
		{#if links.amountDueCents === null}
			<p class="muted note">{t('links.no_due', { currency: links.currencyCode })}</p>
		{/if}

		{#if links.links.length === 0}
			<p class="muted note">{t('links.empty')}</p>
		{:else}
			<DataList rows={links.links} key={(link) => link.id} {columns} actions={actionable ? unlink : undefined} />
		{/if}
	</section>
{/if}

{#if picking && links}
	<MovementPicker {invoice} remainingCents={links.remainingCents} currencyCode={links.currencyCode} onlinked={linked} onclose={() => (picking = false)} />
{/if}

<style>
	.links {
		margin-top: var(--space-md);
	}

	.head {
		margin-bottom: var(--space-sm);
	}

	.push {
		margin-left: auto;
	}

	.caption {
		font-size: 11.5px;
		font-weight: 700;
		color: var(--text-muted);
	}

	.totals {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-xs) var(--space-lg);
		margin-bottom: var(--space-sm);
	}

	.over {
		color: var(--warning);
	}

	.note {
		margin: 0 0 var(--space-sm);
		font-size: 12.5px;
	}

	.nowrap {
		white-space: nowrap;
	}
</style>
