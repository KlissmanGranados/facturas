<script lang="ts">
	import { newBankAccount, type BankAccount } from '#lib/domain';
	import { bankErrorMessage } from '#lib/application/banks';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../../app.svelte';
	import { icons } from '../../icons';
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

<section class="card">
	<div class="row">
		<h2 class="section-title">{t('banks.accounts')}</h2>
		<span class="badge accent">{accounts.length}</span>
		{#if store.canWrite}
			<button type="button" class="btn btn-primary push" onclick={() => (editing = newBankAccount())}>{icons.add} {t('banks.account_new')}</button>
		{/if}
	</div>
	{#if accounts.length === 0}
		<EmptyState icon={icons.money} title={t('banks.accounts_empty_title')} message={store.canWrite ? t('banks.accounts_empty_message') : ''} />
	{:else}
		<div class="table-wrap">
			<table class="table">
				<thead>
					<tr>
						<th>{t('banks.field_alias')}</th>
						<th>{t('banks.col_bank')}</th>
						<th>{t('banks.field_mask')}</th>
						<th>{t('banks.field_currency')}</th>
						{#if store.canWrite}<th>{t('col.actions')}</th>{/if}
					</tr>
				</thead>
				<tbody>
					{#each accounts as item (item.id)}
						<tr class="clickable" class:selected={item.id === selectedId} onclick={() => item.id !== null && onselect(item.id)}>
							<td><strong>{item.alias}</strong></td>
							<td>{item.bankName ?? item.bankCode} <span class="muted">({item.bankCode})</span></td>
							<td class="muted">{item.accountMask || icons.emptyCell}</td>
							<td>{item.currencyCode}</td>
							{#if store.canWrite}
								<td>
									<div class="row actions">
										<button type="button" class="btn" onclick={(event) => { event.stopPropagation(); editing = { ...item }; }}>{icons.edit} {t('action.edit')}</button>
										<button type="button" class="btn btn-danger" onclick={(event) => { event.stopPropagation(); askDelete(item); }}>{icons.delete}</button>
									</div>
								</td>
							{/if}
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{/if}
</section>

{#if editing}
	<BankAccountFormModal initial={editing} onsaved={saved} onclose={() => (editing = null)} />
{/if}

<style>
	.push {
		margin-left: auto;
	}

	.selected {
		background: var(--accent-soft);
	}

	.actions {
		flex-wrap: nowrap;
	}
</style>
