<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { page } from '$app/state';
	import type { Snippet } from 'svelte';
	import { accountId, isShared, type AccountAccess } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app, pendingKey } from '../app.svelte';
	import { icons } from '../icons';
	import { adminLinks, bottomNavItem, createMenuOptions, parseCreateOption, type CreateMenuOption, type CreateOption, desktopNavSection, hidesBottomNav, hidesCreateAction, isLinkActive, moreGroups, sectionOf, showsDraftTab } from '../nav';
	import { editorPath, listPath, paths } from '../paths';
	import BottomNav from './BottomNav.svelte';
	import BottomSheet from './BottomSheet.svelte';
	import Menu from './Menu.svelte';
	import MoreSheet from './MoreSheet.svelte';
	import NavGroup, { type GroupItem } from './NavGroup.svelte';

	let { children }: { children: Snippet } = $props();
	const store = app();

	let moreOpen = $state(false);
	let createOpen = $state(false);
	let accountOpen = $state(false);
	let accountRoot: HTMLDivElement | undefined = $state();

	const pathname = $derived(page.url.pathname);
	const section = $derived(desktopNavSection(pathname, store.editor.isEditing));
	const createHidden = $derived(hidesCreateAction(pathname));
	const navItem = $derived(bottomNavItem(pathname, store.editor.isEditing));
	const bottomNavHidden = $derived(hidesBottomNav(pathname));
	let bottomNavHost: HTMLDivElement | undefined = $state();

	// Toasts sit above the bottom nav, whose real height (fixed child: 56px plus its padding and the safe area) the CSS cannot know.
	$effect(() => {
		const nav = bottomNavHost?.firstElementChild;
		if (!nav || bottomNavHidden) return;
		const publish = () => document.documentElement.style.setProperty('--toast-bottom-nav', `${Math.ceil(nav.getBoundingClientRect().height) + TOAST_GAP}px`);
		publish();
		const observer = new ResizeObserver(publish);
		observer.observe(nav);
		return () => {
			observer.disconnect();
			document.documentElement.style.removeProperty('--toast-bottom-nav');
		};
	});
	const groups = $derived(moreGroups(store.context));
	const adminTabs = $derived(adminLinks());
	const invoicesHref = $derived(listPath(store.listDirection));

	// Navigating (or leaving a page through any route) closes the sheets and the account menu.
	$effect(() => {
		void pathname;
		moreOpen = false;
		createOpen = false;
		accountOpen = false;
	});

	const editorLabel = $derived.by(() => {
		const editor = store.editor;
		const label = editor.isEditing ? t(editor.invoice.direction === 'received' ? 'editor.title_edit_received' : 'editor.title_edit', {
					number: editor.invoice.invoiceNumber
			  }) : t('nav.draft');
		return editor.isDirty ? `${label} ${icons.dirty}` : label;
	});

	const showEditorTab = $derived(store.canWrite && (pathname === paths.editor || store.editor.isDirty || store.editor.isEditing));
	const draft = $derived(showEditorTab ? { href: editorPath(store.editor.invoice.direction), label: editorLabel } : null);

	function menuItems(id: 'catalogs' | 'administration'): GroupItem[] {
		return (groups.find((group) => group.id === id)?.links ?? []).map((link) => ({ label: t(link.labelKey), href: link.href }));
	}

	const catalogItems = $derived(menuItems('catalogs'));
	const adminItems = $derived(menuItems('administration'));
	const groupActive = (items: GroupItem[]) => items.some((item) => item.href && isLinkActive(pathname, item.href));

	const brandTip = $derived(
		store.settings.issuerName.trim() ? `${t('app.name')} · ${store.settings.issuerName}` : t('app.name')
	);

	const theme = $derived(store.ownSettings.theme);

	function accountLabel(account: AccountAccess): string {
		if (accountId(account) === store.user?.id) return t('account.mine');
		const params = { name: account.owner.displayName, username: account.owner.username };
		return t(account.permission === 'full' ? 'account.shared_item_full' : 'account.shared_item', params);
	}

	// Name of the account being viewed when it belongs to someone else (a share, read-only or full).
	const sharedOwner = $derived(!store.inAdmin && store.account && isShared(store.account) ? store.account.owner.displayName : '');
	const sharedTip = $derived(t(store.canWrite ? 'account.full_by' : 'account.read_only_by', { name: sharedOwner }));
	const ADMIN_OPTION = 'admin';

	function onwindowclick(event: MouseEvent) {
		if (accountOpen && accountRoot && !accountRoot.contains(event.target as Node)) accountOpen = false;
	}

	function onwindowkeydown(event: KeyboardEvent) {
		if (accountOpen && event.key === 'Escape') accountOpen = false;
	}

	// Moves focus to the main region; the href alone would only scroll in a router that owns the hash.
	function skipToMain(event: MouseEvent) {
		event.preventDefault();
		document.getElementById('main')?.focus();
	}

	const TOAST_GAP = 8;
	const LAST_CREATE_KEY = 'facturas.lastCreate';
	let lastCreate = $state<CreateOption | null>(null);
	const createOptions = $derived(createMenuOptions(lastCreate));
	const desktopCreateOptions = createMenuOptions();

	const createLabel = (option: CreateMenuOption) => t(option === 'payable' ? 'nav.create_payable' : option === 'client' ? 'nav.create_client' : 'nav.create_receivable');

	function readLastCreate(): CreateOption | null {
		try {
			return parseCreateOption(localStorage.getItem(LAST_CREATE_KEY));
		} catch {
			return null;
		}
	}

	// The phone "New" button opens the two-option sheet instead of creating directly.
	function create() {
		moreOpen = false;
		lastCreate = readLastCreate();
		createOpen = true;
	}

	function pickCreate(option: CreateMenuOption) {
		if (option === 'client') return store.openClientForm(null);
		store.newInvoice(option === 'payable' ? 'received' : 'issued');
	}

	function pickSheetCreate(option: CreateMenuOption) {
		createOpen = false;
		if (option !== 'client') {
			lastCreate = option;
			try {
				localStorage.setItem(LAST_CREATE_KEY, option);
			} catch {
				// Remembering the choice is a convenience only.
			}
		}
		pickCreate(option);
	}
</script>

<svelte:window onclick={onwindowclick} onkeydown={onwindowkeydown} />

{#snippet themeToggle()}
	{#if theme === 'dark'}
		<button type="button" class="btn btn-icon" title={t('theme.use_light')} aria-label={t('theme.use_light')} onclick={() => store.setTheme('light')}><Icon name="sun" /></button>
	{:else}
		<button type="button" class="btn btn-icon" title={t('theme.use_dark')} aria-label={t('theme.use_dark')} onclick={() => store.setTheme('dark')}><Icon name="moon" /></button>
	{/if}
{/snippet}

{#snippet accountControls(withTheme: boolean)}
	{#if store.account && store.user}
		{@const active = store.account}
		<div class="account-controls">
			<label class="muted" for="account-switcher-{withTheme ? 'sheet' : 'menu'}">{t('account.label')}</label>
			{#if store.isPureAdmin}
				<span class="muted" data-testid="context-admin-only">{t('account.administration')}</span>
			{:else}
				<select
					id="account-switcher-{withTheme ? 'sheet' : 'menu'}"
					class="select account-select"
					data-testid="account-switcher"
					value={store.inAdmin ? ADMIN_OPTION : accountId(active)}
					onchange={(event) => {
						const target = event.currentTarget;
						const value = target.value;
						target.value = store.inAdmin ? ADMIN_OPTION : String(accountId(active));
						store.switchContext(value === ADMIN_OPTION ? 'admin' : Number(value));
					}}
				>
					{#each store.accounts as account (accountId(account))}
						<option value={accountId(account)}>{accountLabel(account)}</option>
					{/each}
					{#if store.isAdmin}
						<option value={ADMIN_OPTION}>{t('account.administration')}</option>
					{/if}
				</select>
			{/if}
			{#if !store.inAdmin && !store.canWrite}
				<span class="badge warning"><Icon name="readOnly" /> {t('account.read_only_by', { name: active.owner.displayName })}</span>
			{/if}
			<div class="who">
				<span class="who-name"><Icon name="user" /> {store.user.displayName}</span>
				<span class="badge accent">{t(store.inAdmin ? 'role.admin' : 'role.user')}</span>
				{#if withTheme}
					<span class="spacer"></span>
					{@render themeToggle()}
				{/if}
			</div>
			<button type="button" class="btn" disabled={store.isPending(pendingKey.signOut())} aria-busy={store.isPending(pendingKey.signOut())} onclick={() => store.logout()}><Icon name="logout" /> {t('action.logout')}</button>
		</div>
	{/if}
{/snippet}

<a href="#main" class="skip-link" onclick={skipToMain}>{t('a11y.skip_to_content')}</a>

<header class="nav nav-desktop" class:has-draft={draft !== null && showsDraftTab(pathname, true)}>
	<div class="nav-inner">
		<span class="brand" title={brandTip}>{icons.brand}</span>
		<div class="title">
			<strong class="app-name">{t('app.name')}</strong>
			{#if sharedOwner}<span class="shared-account" title={sharedTip}><Icon name={store.canWrite ? 'people' : 'readOnly'} size="0.9em" /> {sharedOwner}</span>{/if}
		</div>
		<nav aria-label={t('nav.main_label')}>
			{#if store.inAdmin}
				{#each adminTabs as link (link.href)}
					{@const current = isLinkActive(pathname, link.href)}
					<a href={link.href} class="tab" class:active={current} aria-current={current ? 'page' : undefined}>{t(link.labelKey)}</a>
				{/each}
			{:else}
				<a href={paths.home} class="tab" class:active={section === 'home'} aria-current={section === 'home' ? 'page' : undefined}>{t('nav.home')}</a>
				<a href={invoicesHref} class="tab" class:active={section === 'invoices'} aria-current={section === 'invoices' ? 'page' : undefined}>{t('nav.invoices')}</a>
				{#if draft && showsDraftTab(pathname, true)}
					<a href={draft.href} class="tab draft-tab" title={draft.label}>{draft.label}</a>
				{/if}
				<a href={paths.banks} class="tab" class:active={section === 'banks'} aria-current={section === 'banks' ? 'page' : undefined}>{t('nav.banks')}</a>
				<a href={paths.pockets} class="tab" class:active={isLinkActive(pathname, paths.pockets)} aria-current={isLinkActive(pathname, paths.pockets) ? 'page' : undefined}>{t('nav.pockets')}</a>
				<a href={paths.exports} class="tab" class:active={isLinkActive(pathname, paths.exports)} aria-current={isLinkActive(pathname, paths.exports) ? 'page' : undefined}>{t('nav.exports')}</a>
				<NavGroup label={t('nav.catalogs')} items={catalogItems} active={groupActive(catalogItems)} />
				{#if adminItems.length === 1 && adminItems[0].href}
					{@const only = adminItems[0]}
					{@const current = isLinkActive(pathname, only.href!)}
					<a href={only.href} class="tab" class:active={current} aria-current={current ? 'page' : undefined}>{only.label}</a>
				{:else}
					<NavGroup label={t('nav.administration')} items={adminItems} active={groupActive(adminItems)} />
				{/if}
			{/if}
			<a href={paths.settings} class="tab" class:active={isLinkActive(pathname, paths.settings)} aria-current={isLinkActive(pathname, paths.settings) ? 'page' : undefined}>{t('nav.settings')}{#if store.settingsDirty}<span class="unsaved-dot" data-testid="settings-unsaved-mark" role="img" title={t('settings.unsaved')} aria-label={t('settings.unsaved')}></span>{/if}</a>
		</nav>
		<div class="spacer"></div>
		{#if store.canWrite}
			{#if !createHidden}
				<Menu label={t('nav.new')} buttonClass="btn btn-primary create">
					{#snippet trigger()}<Icon name="add" /> <span class="create-label">{t('nav.new')}</span>{/snippet}
					{#each desktopCreateOptions as option (option)}
						<button type="button" role="menuitem" onclick={() => pickCreate(option)}>{createLabel(option)}</button>
					{/each}
				</Menu>
			{/if}
		{:else if store.account && !store.inAdmin}
			<span class="badge warning" title={t('account.read_only_by', { name: store.account.owner.displayName })}><Icon name="readOnly" /></span>
		{/if}
		{@render themeToggle()}
		{#if store.account && store.user}
			<div class="account-menu" bind:this={accountRoot}>
				<button type="button" class="btn account-trigger" aria-haspopup="true" aria-expanded={accountOpen} title={t('nav.account_menu')} onclick={() => (accountOpen = !accountOpen)}>
					<Icon name="user" /> <span class="trigger-name">{store.user.displayName}</span> <Icon name="chevronDown" size="0.9em" />
				</button>
				{#if accountOpen}
					<div class="menu-list account-panel">
						{@render accountControls(false)}
					</div>
				{/if}
			</div>
		{/if}
	</div>
</header>

<header class="nav nav-mobile">
	<div class="nav-inner">
		<span class="brand" title={brandTip}>{icons.brand}</span>
		<div class="title">
			<strong class="app-name">{t('app.name')}</strong>
			{#if sharedOwner}<span class="shared-account" title={sharedTip}><Icon name={store.canWrite ? 'people' : 'readOnly'} size="0.9em" /> {sharedOwner}</span>{/if}
		</div>
	</div>
</header>

<main id="main" tabindex="-1" class:no-bottom-nav={bottomNavHidden}>
	{@render children()}
</main>

<div class="bottom-nav-host" class:hidden={bottomNavHidden} bind:this={bottomNavHost}>
	<BottomNav item={navItem} {invoicesHref} canWrite={store.canWrite} admin={store.inAdmin} {pathname} {moreOpen} moreMarked={store.settingsDirty} onnew={create} onmore={() => (moreOpen = !moreOpen)} />
</div>

{#if createOpen}
	<BottomSheet title={t('nav.create_title')} onclose={() => (createOpen = false)}>
		<div class="create-options" role="menu">
			{#each createOptions as option (option)}
				<button type="button" role="menuitem" class="create-option" onclick={() => pickSheetCreate(option)}>
					<Icon name="add" /> {createLabel(option)}
				</button>
			{/each}
		</div>
	</BottomSheet>
{/if}

{#if moreOpen}
	<MoreSheet {groups} {pathname} {draft} settingsUnsaved={store.settingsDirty} onclose={() => (moreOpen = false)}>
		{#snippet account()}
			{@render accountControls(true)}
		{/snippet}
	</MoreSheet>
{/if}

<style>
	.skip-link {
		position: fixed;
		top: 8px;
		left: 8px;
		z-index: 100;
		padding: 10px 16px;
		border-radius: var(--radius-md);
		background: var(--accent);
		color: var(--on-accent);
		font-weight: 700;
		text-decoration: none;
		transform: translateY(-200%);
	}

	.skip-link:focus {
		transform: none;
	}

	main:focus {
		outline: none;
	}

	.create-options {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}

	.create-option {
		display: flex;
		align-items: center;
		gap: 8px;
		min-height: 48px;
		padding: 0 12px;
		border: 0;
		border-radius: 8px;
		background: transparent;
		color: var(--text);
		font: inherit;
		font-weight: 600;
		text-align: left;
		cursor: pointer;
	}

	.create-option:hover,
	.create-option:first-child {
		background: var(--surface-alt);
	}

	.nav {
		position: sticky;
		top: 0;
		z-index: 30;
		background: var(--nav);
		border-bottom: 1px solid var(--border);
	}

	.nav-inner {
		display: flex;
		align-items: center;
		gap: var(--space-sm);
		height: var(--nav-height);
		padding: 0 20px;
		flex-wrap: nowrap;
	}

	.brand {
		display: inline-flex;
		flex: none;
		align-items: center;
		justify-content: center;
		width: 30px;
		height: 30px;
		border-radius: var(--radius-md);
		background: var(--accent);
		color: var(--on-accent);
		font-weight: 800;
	}

	.title {
		display: flex;
		flex-direction: column;
		min-width: 0;
		line-height: 1.15;
		margin-right: var(--space-sm);
	}

	.app-name {
		font-size: var(--font-lg);
	}

	.shared-account {
		font-size: 12px;
		color: var(--warning);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		max-width: 180px;
	}

	nav {
		display: flex;
		gap: 2px;
		flex-wrap: nowrap;
		min-width: 0;
	}

	.tab {
		padding: 8px 12px;
		border-radius: 999px;
		color: var(--text-muted);
		text-decoration: none;
		font-weight: 600;
		white-space: nowrap;
	}

	.tab:hover {
		color: var(--text);
		background: var(--surface-alt);
	}

	.tab.active {
		color: var(--accent-hover);
		background: var(--accent-soft);
	}

	.nav-inner > :global(.btn) {
		flex: none;
	}

	.account-menu {
		position: relative;
		flex: none;
	}

	.trigger-name {
		max-width: 120px;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.account-panel {
		min-width: 280px;
		padding: 12px;
	}

	.account-controls {
		display: flex;
		flex-direction: column;
		gap: var(--space-sm);
		min-width: 0;
	}

	.account-select {
		width: 100%;
		max-width: 100%;
		min-height: 34px;
	}

	.who {
		display: flex;
		align-items: center;
		gap: var(--space-sm);
		min-width: 0;
	}

	.who-name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.account-controls :global(.badge) {
		white-space: normal;
	}

	.nav-mobile,
	.bottom-nav-host {
		display: none;
	}

	main {
		max-width: var(--content-max-width);
		margin: 0 auto;
		padding: 24px 20px 48px;
	}

	/* Tight desktop widths: the header stays on one row. */
	@media (min-width: 900px) and (max-width: 1209px) {
		.app-name,
		.trigger-name {
			display: none;
		}

		.nav-inner {
			padding: 0 10px;
			gap: 4px;
		}

		.title {
			margin-right: 0;
		}

		.tab {
			padding: 8px 8px;
		}

		/* The draft's title is long: it gives way with an ellipsis (the full text stays in the tooltip). */
		.draft-tab {
			max-width: 96px;
			overflow: hidden;
			text-overflow: ellipsis;
		}

	}

	/* Narrowest desktop widths: a little tighter still, so the draft tab and a wider font keep fitting. */
	@media (min-width: 900px) and (max-width: 999px) {
		.nav-inner {
			gap: 2px;
		}

		nav {
			font-size: 14px;
		}

		.tab {
			padding: 8px 5px;
		}

		.draft-tab {
			max-width: 72px;
		}

		.nav-inner > :global(.btn) {
			padding-inline: 10px;
		}
	}

	/* The create button keeps only its icon (accessible name stays "Nueva") where the label would crowd the tabs. */
	@media (min-width: 900px) and (max-width: 1099px) {
		.create-label {
			position: absolute;
			width: 1px;
			height: 1px;
			overflow: hidden;
			clip-path: inset(50%);
			white-space: nowrap;
		}
	}

	/* Not enough room for every tab and the user name: the menu keeps its icon, and the app title stays. */
	@media (min-width: 1210px) and (max-width: 1319px) {
		.trigger-name {
			display: none;
		}

		.has-draft .nav-inner {
			padding: 0 10px;
			gap: 4px;
		}

		.has-draft .title {
			margin-right: 0;
		}

		.has-draft .tab {
			padding: 8px 8px;
		}

		.has-draft .draft-tab {
			max-width: 96px;
			overflow: hidden;
			text-overflow: ellipsis;
		}
	}

	/* The draft tab adds a tenth item: compact the header a little longer so it stays on one row. */
	@media (min-width: 1210px) and (max-width: 1509px) {
		.has-draft .app-name,
		.has-draft .trigger-name {
			display: none;
		}
	}

	@media (max-width: 899px) {
		.nav-desktop {
			display: none;
		}

		.nav-mobile {
			display: block;
		}

		.bottom-nav-host {
			display: block;
		}

		/* The editor has its own fixed action bar at the bottom. */
		.bottom-nav-host.hidden {
			display: none;
		}

		.nav-inner {
			padding: 0 12px;
		}

		.title {
			overflow: hidden;
		}

		main {
			padding-bottom: calc(var(--bottom-nav-height) + env(safe-area-inset-bottom) + 16px);
		}
	}

	@media (max-width: 899px) {
		main.no-bottom-nav {
			padding-bottom: 16px;
		}
	}

	@media (max-width: 639px) {
		main {
			padding-left: 12px;
			padding-right: 12px;
			padding-top: 16px;
		}
	}
</style>
