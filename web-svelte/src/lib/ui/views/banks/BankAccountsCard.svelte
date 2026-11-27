<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { maskedAccountNumber, newBankAccount, type BankAccount } from '#lib/domain';
	import { bankErrorMessage } from '#lib/application/banks';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import { icons } from '../../icons';
	import DataList, { type Column } from '../../components/DataList.svelte';
	import EmptyState from '../../components/EmptyState.svelte';
	import BankAccountFormModal from './BankAccountFormModal.svelte';

	interface Props {
		accounts: BankAccount[];
		selectedId: number | null;
		onselect: (id: number) => void;
		/** Reloads the accounts after a save or delete; receives the saved account when there is one. */
		onchanged: (saved?: BankAccount) => void;
	}

	let { accounts, selectedId, onselect, onchanged }: Props = $props();

	const store = app();
	let editing = $state<BankAccount | null>(null);

	const columns: Column<BankAccount>[] = [
		{ id: 'alias', label: t('banks.field_alias'), cell: aliasCell, primary: true },
		{ id: 'bank', label: t('banks.col_bank'), cell: bankCell },
		{ id: 'mask', label: t('banks.field_mask'), cell: maskCell, hideOnMobile: true },
		{ id: 'currency', label: t('banks.field_currency'), cell: currencyCell }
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

{#snippet aliasCell(item: BankAccount)}<strong class:selected-alias={item.id === selectedId} aria-current={item.id === selectedId ? 'true' : undefined}>{item.alias}</strong>{/snippet}
{#snippet bankCell(item: BankAccount)}{item.bankName ?? item.bankCode} <span class="muted">({item.bankCode})</span>{/snippet}
{#snippet maskCell(item: BankAccount)}<span class="muted">{maskedAccountNumber(item.accountMask) || icons.emptyCell}</span>{/snippet}
{#snippet currencyCell(item: BankAccount)}{item.currencyCode}{/snippet}

<section class="card accounts-card">
	<div class="row">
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
				{#if store.canWrite}
					{@const locked = item.movementCount > 0}
					<div class="row actions">
						<button type="button" class="btn" onclick={() => (editing = { ...item })}><Icon name="edit" /> {t('action.edit')}</button>
						<button
							type="button"
							class="btn btn-icon danger"
							aria-label={t('action.delete')}
							disabled={locked}
							title={locked ? t('banks.account_delete_blocked', { count: item.movementCount }) : undefined}
							onclick={() => askDelete(item)}><Icon name="delete" /></button>
					</div>
				{/if}
			{/snippet}
		</DataList>
	{/if}
</section>

{#if editing}
	<BankAccountFormModal initial={editing} onsaved={saved} onclose={() => (editing = null)} />
{/if}

<style>
	.push {
		margin-left: auto;
	}

	.selected-alias {
		color: var(--accent-hover);
	}

	.actions {
		flex-wrap: nowrap;
	}

	/* The selected account: tinted row with an accent bar on its left edge (aria-current sits on its alias). */
	.accounts-card :global(tr:has([aria-current='true'])),
	.accounts-card :global(li:has([aria-current='true'])) {
		background: var(--accent-soft);
	}

	.accounts-card :global(tr:has([aria-current='true']) > td:first-child) {
		box-shadow: inset 3px 0 0 var(--accent);
	}

	.accounts-card :global(.btn-icon.danger:focus-visible:not(:disabled)) {
		color: var(--danger);
		background: var(--danger-soft);
	}

	.accounts-card :global(.btn-icon.danger:disabled) {
		opacity: 0.45;
		cursor: not-allowed;
	}
</style>
