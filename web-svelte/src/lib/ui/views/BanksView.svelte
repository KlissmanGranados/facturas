<script lang="ts">
	import { untrack } from 'svelte';
	import { accountId, providerFor, type BankAccount, type BankSyncAccountInfo, type StatementImport } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import PageHeader from '../components/PageHeader.svelte';
	import BankAccountsCard from './banks/BankAccountsCard.svelte';
	import BankSyncHistoryCard from './banks/BankSyncHistoryCard.svelte';
	import MovementsCard from './banks/MovementsCard.svelte';
	import Tabs from '../components/Tabs.svelte';
	import StatementImportDialog from './banks/StatementImportDialog.svelte';
	import StatementsCard from './banks/StatementsCard.svelte';

	const store = app();

	let accounts = $state<BankAccount[]>([]);
	let selectedId = $state<number | null>(null);
	let statements = $state<StatementImport[]>([]);
	let importing = $state(false);
	/** Automation state of the accounts the server offers it for; the rest do not show the feature. */
	let sync = $state<Record<number, BankSyncAccountInfo>>({});
	const syncOffered = $derived(Object.keys(sync).length > 0);
	/** Bumped whenever accounts or imports change so the movements reload. */
	let refreshKey = $state(0);
	const TAB_IDS = ['accounts', 'imports', 'sync', 'movements'];
	/** The selected tab lives in the address (`?tab=movements`) so a reload keeps it. */
	let tab = $state(untrack(() => tabFromUrl()));
	const tabs = $derived([
		{ id: 'accounts', label: t('banks.tab_accounts') },
		{ id: 'imports', label: t('banks.tab_imports') },
		...(syncOffered ? [{ id: 'sync', label: t('banks.tab_sync') }] : []),
		{ id: 'movements', label: t('banks.tab_movements') }
	]);

	function tabFromUrl(): string {
		const wanted = page.url.searchParams.get('tab') ?? '';
		return TAB_IDS.includes(wanted) ? wanted : 'accounts';
	}

	/** A "sync" tab the server does not offer falls back to the accounts. */
	const activeTab = $derived(tabs.some((item) => item.id === tab) ? tab : 'accounts');

	$effect(() => {
		const current = tab;
		untrack(() => {
			const url = new URL(page.url.href);
			if (current === 'accounts') url.searchParams.delete('tab');
			else url.searchParams.set('tab', current);
			if (url.search !== page.url.search) replaceState(url, page.state);
		});
	});

	const selected = $derived(accounts.find((item) => item.id === selectedId) ?? null);

	$effect(() => {
		// Depends on which account is active, not on the object: a refreshed account list must not reload the page.
		void (store.account && accountId(store.account));
		untrack(() => void loadAccounts());
	});

	async function loadAccounts(saved?: BankAccount) {
		const account = store.account;
		if (!account) return;
		const loaded = await store.take(store.bankService.accounts(account));
		if (!loaded || !store.sameAccount(account)) return;
		accounts = loaded;
		if (saved?.id != null) selectedId = saved.id;
		else if (!loaded.some((item) => item.id === selectedId)) selectedId = loaded[0]?.id ?? null;
		await loadStatements();
		await loadSync();
		refreshKey++;
	}

	/** Which accounts the server offers the automation for, and how each one is set up. */
	async function loadSync() {
		const account = store.account;
		if (!account) return;
		const [configs, offers] = await Promise.all([
			store.attempt(store.bankSyncService.configs(account)),
			Promise.all(accounts.map((item) => (item.id === null ? null : store.attempt(store.bankSyncService.offer(account, item.id)))))
		]);
		if (!store.sameAccount(account)) return;
		const summaries = 'value' in configs ? configs.value : [];
		const next: Record<number, BankSyncAccountInfo> = {};
		accounts.forEach((item, index) => {
			const offer = offers[index];
			if (item.id === null || !offer || !('value' in offer)) return;
			const provider = providerFor(offer.value, item.bankCode);
			if (!provider) return;
			next[item.id] = {
				provider,
				defaultAccountSuffix: offer.value.defaultAccountSuffix,
				config: summaries.find((summary) => summary.bankAccountId === item.id) ?? null
			};
		});
		sync = next;
	}

	async function syncChanged() {
		await loadSync();
		refreshKey++;
	}

	/** Takes the person to the imports of the account of a sync run. */
	function viewImport(id: number) {
		select(id);
		tab = 'imports';
		document.getElementById('banks-panel-imports')?.firstElementChild?.scrollIntoView({ block: 'start' });
	}

	async function loadStatements() {
		const account = store.account;
		const id = selectedId;
		if (!account || id === null) {
			statements = [];
			return;
		}
		const loaded = await store.take(store.bankService.statements(account, id));
		if (id === selectedId && loaded && store.sameAccount(account)) statements = loaded;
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
	<Tabs {tabs} bind:value={() => activeTab, (next) => (tab = next)} prefix="banks" label={t('banks.tabs_label')} />
	{#if selected && (activeTab === 'accounts' || activeTab === 'imports')}<p class="muted selected-account" class:sr-only={activeTab === 'accounts'} role="status">{t('banks.selected_account', { name: selected.alias })}</p>{/if}
	<!-- The selected account only matters on the accounts and imports tabs; the movements filter has its own account choice. -->
	<!-- Panels stay mounted so the filters and the loaded movements survive a tab switch. -->
	<div class="panel" role="tabpanel" id="banks-panel-accounts" aria-labelledby="banks-tab-accounts" hidden={activeTab !== 'accounts'}>
		<BankAccountsCard {accounts} {selectedId} onselect={select} onchanged={loadAccounts} {sync} onsyncchanged={syncChanged} />
	</div>
	<div class="panel" role="tabpanel" id="banks-panel-imports" aria-labelledby="banks-tab-imports" hidden={activeTab !== 'imports'}>
		<StatementsCard bankAccount={selected} {statements} onimport={() => (importing = true)} />
	</div>
	{#if syncOffered}
		<div class="panel" role="tabpanel" id="banks-panel-sync" aria-labelledby="banks-tab-sync" hidden={activeTab !== 'sync'}>
			<BankSyncHistoryCard {accounts} {sync} {refreshKey} onviewimport={viewImport} />
		</div>
	{/if}
	<div class="panel" role="tabpanel" id="banks-panel-movements" aria-labelledby="banks-tab-movements" hidden={activeTab !== 'movements'}>
		<MovementsCard {accounts} {refreshKey} />
	</div>
</div>

{#if importing && selected}
	<StatementImportDialog bankAccount={selected} onimported={imported} onclose={() => (importing = false)} />
{/if}

<style>
	.selected-account {
		margin: 0;
		font-size: 13px;
	}

	/* On the accounts tab the selected account is marked on its card; the text stays for assistive technology only. */
	.sr-only {
		position: absolute;
		width: 1px;
		height: 1px;
		margin: -1px;
		padding: 0;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
	}
</style>
