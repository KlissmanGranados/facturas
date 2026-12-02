<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { bankSyncIndicator, maskedAccountNumber, newBankAccount, type BankAccount, type BankSyncAccountInfo } from '#lib/domain';
	import { bankErrorMessage } from '#lib/application/banks';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import { icons } from '../../icons';
	import { BANK_SYNC_INDICATOR_TONE, bankSyncIndicatorLabel } from '../../labels';
	import DataList, { type Column } from '../../components/DataList.svelte';
	import EmptyState from '../../components/EmptyState.svelte';
	import ActionMenu from '../invoice/ActionMenu.svelte';
	import BankAccountFormModal from './BankAccountFormModal.svelte';
	import BankSyncConfigModal from './BankSyncConfigModal.svelte';

	interface Props {
		accounts: BankAccount[];
		selectedId: number | null;
		onselect: (id: number) => void;
		/** Reloads the accounts after a save or delete; receives the saved account when there is one. */
		onchanged: (saved?: BankAccount) => void;
		/** Automation state of the accounts the server offers it for, by bank account id. */
		sync: Record<number, BankSyncAccountInfo>;
		/** The automation of an account changed: its status should reload. */
		onsyncchanged: () => void;
	}

	let { accounts, selectedId, onselect, onchanged, sync, onsyncchanged }: Props = $props();

	const store = app();
	let editing = $state<BankAccount | null>(null);
	let automating = $state<BankAccount | null>(null);
	const automationInfo = $derived(automating?.id != null ? sync[automating.id] : undefined);

	const columns: Column<BankAccount>[] = [
		{ id: 'alias', label: t('banks.field_alias'), cell: aliasCell, primary: true, cardSlot: 'title' },
		{ id: 'bank', label: t('banks.col_bank'), cell: bankCell, cardCell: bankMaskCell, cardSlot: 'subtitle' },
		{ id: 'mask', label: t('banks.field_mask'), cell: maskCell, cardSlot: 'hidden' },
		{ id: 'currency', label: t('banks.field_currency'), cell: currencyCell, cardSlot: 'badge' },
		{ id: 'automation', label: t('bank_sync.col_automation'), cell: automationCell, cardCell: automationBadge, cardSlot: 'badge' }
	];

	function saved(account: BankAccount) {
		editing = null;
		store.toastOk(t('toast.bank_account_saved', { name: account.alias }));
		onchanged(account);
	}

	function askDelete(item: BankAccount) {
		const account = store.account;
		const id = item.id;
		if (!account || id === null) return;
		store.confirm({
			title: t('confirm.delete_bank_account_title'),
			message: t('confirm.delete_bank_account_message', { name: item.alias }),
			confirmLabel: t('action.delete'),
			onConfirm: async () => {
				try {
					await store.bankService.deleteAccount(account, id);
					store.toastOk(t('toast.bank_account_deleted'));
					onchanged();
				} catch (failure) {
					const text = store.fail(failure) === null ? null : bankErrorMessage(failure, t);
					if (text) store.toastError(text);
				}
			}
		});
	}
</script>

{#snippet aliasCell(item: BankAccount)}
	<strong class="alias" class:selected-alias={item.id === selectedId} aria-current={item.id === selectedId ? 'true' : undefined}>
		{#if item.id === selectedId}<span class="check" data-testid="selected-check"><Icon name="ok" /></span>{/if}{item.alias}
	</strong>
{/snippet}
{#snippet bankCell(item: BankAccount)}{item.bankName ?? item.bankCode} <span class="muted">({item.bankCode})</span>{/snippet}
{#snippet bankMaskCell(item: BankAccount)}{item.bankName ?? item.bankCode}{#if maskedAccountNumber(item.accountMask)} · {maskedAccountNumber(item.accountMask)}{/if}{/snippet}
{#snippet maskCell(item: BankAccount)}<span class="muted">{maskedAccountNumber(item.accountMask) || icons.emptyCell}</span>{/snippet}
{#snippet currencyCell(item: BankAccount)}{item.currencyCode}{/snippet}
{#snippet automationBadge(item: BankAccount)}
	{@const info = item.id === null ? undefined : sync[item.id]}
	{#if info}
		{@const indicator = bankSyncIndicator(info.config)}
		<span class="badge {BANK_SYNC_INDICATOR_TONE[indicator]}" data-testid="bank-sync-indicator">{bankSyncIndicatorLabel(indicator)}</span>
	{/if}
{/snippet}
{#snippet automationCell(item: BankAccount)}
	{@const info = item.id === null ? undefined : sync[item.id]}
	{#if info}
		{@const indicator = bankSyncIndicator(info.config)}
		<span class="badge {BANK_SYNC_INDICATOR_TONE[indicator]}" data-testid="bank-sync-indicator">{bankSyncIndicatorLabel(indicator)}</span>
	{:else}<span class="muted">{icons.emptyCell}</span>{/if}
{/snippet}

<section class="card accounts-card">
	<div class="row card-head">
		<h2 class="section-title">{t('banks.accounts')}</h2>
		<span class="badge accent">{accounts.length}</span>
		{#if store.canWrite}
			<button type="button" class="btn btn-primary push" onclick={() => (editing = newBankAccount())}><Icon name="add" /> {t('banks.account_new')}</button>
		{/if}
	</div>
	{#if accounts.length === 0}
		<EmptyState icon="money" title={t('banks.accounts_empty_title')} message={store.canWrite ? t('banks.accounts_empty_message') : ''} />
	{:else}
		<DataList rows={accounts} key={(item) => item.id ?? 0} {columns} onRowClick={(item) => item.id !== null && onselect(item.id)}>
			{#snippet actions(item)}
				{@const offered = item.id !== null && sync[item.id] !== undefined}
				{#if store.canWrite || offered}
					{@const locked = item.movementCount > 0}
					<div class="row actions labelled">
						{#if offered}
							<button type="button" class="btn" title={t('bank_sync.automation_tip')} onclick={() => (automating = item)}><Icon name="reset" /> {t('bank_sync.automation')}</button>
						{/if}
						{#if store.canWrite}
							<div class="row pair">
								<button type="button" class="btn" onclick={() => (editing = { ...item })}><Icon name="edit" /> {t('action.edit')}</button>
								<ActionMenu label={t('action.more')} title={item.alias}>
									<button
										type="button"
										role="menuitem"
										class="danger"
										disabled={locked}
										title={locked ? t('banks.account_delete_blocked', { count: item.movementCount }) : undefined}
										onclick={() => askDelete(item)}
									>
										<span class="menu-label"><Icon name="delete" /> {t('action.delete')}</span>
										{#if locked}<span class="menu-reason">{t('banks.account_delete_blocked', { count: item.movementCount })}</span>{/if}
									</button>
								</ActionMenu>
							</div>
						{/if}
					</div>
				{/if}
			{/snippet}
		</DataList>
	{/if}
</section>

{#if editing}
	<BankAccountFormModal initial={editing} onsaved={saved} onclose={() => (editing = null)} />
{/if}

{#if automating && automationInfo}
	<BankSyncConfigModal
		bankAccount={automating}
		provider={automationInfo.provider}
		defaultSuffix={automationInfo.defaultAccountSuffix}
		onchange={onsyncchanged}
		onclose={() => (automating = null)} />
{/if}

<style>
	.push {
		margin-left: auto;
	}

	.selected-alias {
		color: var(--accent-hover);
	}

	.alias {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}

	.check {
		display: inline-flex;
		color: var(--accent);
	}

	/* The selected phone card carries the mark itself: accent border and tint. */
	.accounts-card :global(li:has([aria-current='true'])) {
		border-color: var(--accent);
		box-shadow: inset 0 0 0 1px var(--accent);
	}

	.actions {
		flex-wrap: nowrap;
	}

	/* On a phone card the actions fill its width: «Automatización» on its own row, «Editar» stretched beside «⋯». */
	@media (max-width: 899px) {
		/* The button wraps under the title; it keeps clear of the first account below it. */
		.card-head {
			margin-bottom: var(--space-md);
		}

		.actions {
			flex-wrap: wrap;
			min-width: 0;
			width: 100%;
		}

		.actions > .btn,
		.pair {
			flex: 1 0 100%;
			justify-content: center;
		}

		.pair > .btn {
			flex: 1 1 auto;
			justify-content: center;
		}
	}

	/* «Editar» and «⋯» wrap together, so the menu never drops to a row of its own. */
	.pair {
		flex-wrap: nowrap;
		gap: var(--space-sm);
	}

	/* The selected account: tinted row with an accent bar on its left edge (aria-current sits on its alias). */
	.accounts-card :global(tr:has([aria-current='true'])),
	.accounts-card :global(li:has([aria-current='true'])) {
		background: var(--accent-soft);
	}

	.accounts-card :global(tr:has([aria-current='true']) > td:first-child) {
		box-shadow: inset 3px 0 0 var(--accent);
	}

	.accounts-card :global([role='menuitem'].danger:disabled) {
		opacity: 0.45;
		cursor: not-allowed;
	}
</style>
