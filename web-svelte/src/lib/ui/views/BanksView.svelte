<script lang="ts">
	import { untrack } from 'svelte';
	import type { BankAccount, StatementImport } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import PageHeader from '../components/PageHeader.svelte';
	import BankAccountsCard from './banks/BankAccountsCard.svelte';
	import MovementsCard from './banks/MovementsCard.svelte';
	import StatementImportDialog from './banks/StatementImportDialog.svelte';
	import StatementsCard from './banks/StatementsCard.svelte';

	const store = app();

	let accounts = $state<BankAccount[]>([]);
	let selectedId = $state<number | null>(null);
	let statements = $state<StatementImport[]>([]);
	let importing = $state(false);
	/** Bumped whenever accounts or imports change so the movements reload. */
	let refreshKey = $state(0);

	const selected = $derived(accounts.find((item) => item.id === selectedId) ?? null);

	$effect(() => {
		void store.account;
		untrack(() => void loadAccounts());
	});

	async function loadAccounts(saved?: BankAccount) {
		const account = store.account;
		if (!account) return;
		const loaded = await store.take(store.bankService.accounts(account));
		if (!loaded) return;
		accounts = loaded;
		if (saved?.id != null) selectedId = saved.id;
		else if (!loaded.some((item) => item.id === selectedId)) selectedId = loaded[0]?.id ?? null;
		await loadStatements();
		refreshKey++;
	}

	async function loadStatements() {
		const account = store.account;
		const id = selectedId;
		if (!account || id === null) {
			statements = [];
			return;
		}
		const loaded = await store.take(store.bankService.statements(account, id));
		if (id === selectedId && loaded) statements = loaded;
	}

	function select(id: number) {
		selectedId = id;
		void loadStatements();
	}

	async function imported() {
		importing = false;
		await loadStatements();
		refreshKey++;
	}

	async function statementsChanged() {
		await loadStatements();
		refreshKey++;
	}
</script>

<div class="page">
	<PageHeader title={t('nav.banks')} subtitle={t('banks.subtitle')} />
	{#if !store.canWrite}
		<div class="alert warning" role="status">{t('banks.read_only_hint')}</div>
	{/if}
	<BankAccountsCard {accounts} {selectedId} onselect={select} onchanged={loadAccounts} />
	<StatementsCard bankAccount={selected} {statements} onimport={() => (importing = true)} onchanged={statementsChanged} />
	<MovementsCard {accounts} {refreshKey} />
</div>

{#if importing && selected}
	<StatementImportDialog bankAccount={selected} onimported={imported} onclose={() => (importing = false)} />
{/if}
