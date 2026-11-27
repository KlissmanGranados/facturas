<script lang="ts">
	import { untrack } from 'svelte';
	import type { BankAccount, StatementImport } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { MediaQuery } from 'svelte/reactivity';
	import PageHeader from '../components/PageHeader.svelte';
	import BankAccountsCard from './banks/BankAccountsCard.svelte';
	import MovementsCard from './banks/MovementsCard.svelte';
	import Tabs from '../components/Tabs.svelte';
	import StatementImportDialog from './banks/StatementImportDialog.svelte';
	import StatementsCard from './banks/StatementsCard.svelte';

	const store = app();

	let accounts = $state<BankAccount[]>([]);
	let selectedId = $state<number | null>(null);
	let statements = $state<StatementImport[]>([]);
	let importing = $state(false);
	/** Bumped whenever accounts or imports change so the movements reload. */
	let refreshKey = $state(0);
	/** Phones show the three sections as tabs; wider screens stack them. */
	const phone = new MediaQuery('max-width: 767px');
	let tab = $state('accounts');
	const tabs = $derived([
		{ id: 'accounts', label: t('banks.tab_accounts') },
		{ id: 'imports', label: t('banks.tab_imports') },
		{ id: 'movements', label: t('banks.tab_movements') }
	]);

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
		await loadAccounts();
	}
</script>

<div class="page">
	<PageHeader title={t('nav.banks')} subtitle={t('banks.subtitle')} />
	{#if !store.canWrite}
		<div class="alert warning" role="status">{t('banks.read_only_hint')}</div>
	{/if}
	{#if phone.current}
		<Tabs {tabs} bind:value={tab} prefix="banks" label={t('banks.tabs_label')} />
		{#if selected}<p class="muted selected-account">{t('banks.selected_account', { name: selected.alias })}</p>{/if}
	{/if}
	<!-- Panels stay mounted so the filters and the loaded movements survive a tab switch. -->
	<div class="panel" role={phone.current ? 'tabpanel' : undefined} id="banks-panel-accounts" aria-labelledby={phone.current ? 'banks-tab-accounts' : undefined} hidden={phone.current && tab !== 'accounts'}>
		<BankAccountsCard {accounts} {selectedId} onselect={select} onchanged={loadAccounts} />
	</div>
	<div class="panel" role={phone.current ? 'tabpanel' : undefined} id="banks-panel-imports" aria-labelledby={phone.current ? 'banks-tab-imports' : undefined} hidden={phone.current && tab !== 'imports'}>
		<StatementsCard bankAccount={selected} {statements} onimport={() => (importing = true)} />
	</div>
	<div class="panel" role={phone.current ? 'tabpanel' : undefined} id="banks-panel-movements" aria-labelledby={phone.current ? 'banks-tab-movements' : undefined} hidden={phone.current && tab !== 'movements'}>
		<MovementsCard {accounts} {refreshKey} />
	</div>
</div>

{#if importing && selected}
	<StatementImportDialog bankAccount={selected} onimported={imported} onclose={() => (importing = false)} />
{/if}

<style>
	.panel:not([hidden]):not([role='tabpanel']) {
		display: contents;
	}

	.selected-account {
		margin: 0;
		font-size: 13px;
	}
</style>
