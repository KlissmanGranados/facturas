<script lang="ts">
	import { page } from '$app/state';
	import type { Snippet } from 'svelte';
	import { accountId } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import { isLinkActive, moreGroups, sectionOf } from '../nav';
	import { editorPath, listPath, paths } from '../paths';
	import BottomNav from './BottomNav.svelte';
	import MoreSheet from './MoreSheet.svelte';
	import NavGroup, { type GroupItem } from './NavGroup.svelte';

	let { children }: { children: Snippet } = $props();
	const store = app();

	let moreOpen = $state(false);
	let accountOpen = $state(false);
	let accountRoot: HTMLDivElement | undefined = $state();

	const pathname = $derived(page.url.pathname);
	const section = $derived(sectionOf(pathname));
	const groups = $derived(moreGroups(store.isAdmin));
	const invoicesHref = $derived(listPath(store.listDirection));

	// Navigating (or leaving a page through any route) closes the sheet and the account menu.
	$effect(() => {
		void pathname;
		moreOpen = false;
		accountOpen = false;
	});

	const editorLabel = $derived.by(() => {
		const editor = store.editor;
		const label = editor.isEditing ? t('editor.title_edit', { number: editor.invoice.invoiceNumber }) : t('nav.draft');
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

	function accountLabel(id: number, displayName: string, username: string): string {
		return id === store.user?.id ? t('account.mine') : t('account.shared_item', { name: displayName, username });
	}

	const activeAccountLabel = $derived(
		store.account ? accountLabel(accountId(store.account), store.account.owner.displayName, store.account.owner.username) : ''
	);

	function onwindowclick(event: MouseEvent) {
		if (accountOpen && accountRoot && !accountRoot.contains(event.target as Node)) accountOpen = false;
	}

	function onwindowkeydown(event: KeyboardEvent) {
		if (accountOpen && event.key === 'Escape') accountOpen = false;
	}

	function create() {
		moreOpen = false;
		store.newInvoice();
	}
</script>

<svelte:window onclick={onwindowclick} onkeydown={onwindowkeydown} />

{#snippet themeToggle()}
	{#if theme === 'dark'}
		<button type="button" class="btn btn-icon" title={t('theme.use_light')} aria-label={t('theme.use_light')} onclick={() => store.setTheme('light')}>{icons.sun}</button>
	{:else}
		<button type="button" class="btn btn-icon" title={t('theme.use_dark')} aria-label={t('theme.use_dark')} onclick={() => store.setTheme('dark')}>{icons.moon}</button>
	{/if}
{/snippet}

{#snippet accountControls(withTheme: boolean)}
	{#if store.account && store.user}
		{@const active = store.account}
		<div class="account-controls">
			<label class="muted" for="account-switcher-{withTheme ? 'sheet' : 'menu'}">{t('account.label')}</label>
			<select
				id="account-switcher-{withTheme ? 'sheet' : 'menu'}"
				class="select account-select"
				value={accountId(active)}
				onchange={(event) => {
					const target = event.currentTarget;
					const id = Number(target.value);
					target.value = String(accountId(active));
					store.switchAccount(id);
				}}
			>
				{#each store.accounts as account (accountId(account))}
					<option value={accountId(account)}>{accountLabel(accountId(account), account.owner.displayName, account.owner.username)}</option>
				{/each}
			</select>
			{#if !store.canWrite}
				<span class="badge warning">{icons.readOnly} {t('account.read_only_by', { name: active.owner.displayName })}</span>
			{/if}
			<div class="who">
				<span class="who-name">{icons.user} {store.user.displayName}</span>
				<span class="badge accent">{t(store.isAdmin ? 'role.admin' : 'role.user')}</span>
				{#if withTheme}
					<span class="spacer"></span>
					{@render themeToggle()}
				{/if}
			</div>
			<button type="button" class="btn" onclick={() => store.logout()}>{icons.logout} {t('action.logout')}</button>
		</div>
	{/if}
{/snippet}

<header class="nav nav-desktop" class:has-draft={draft !== null}>
	<div class="nav-inner">
		<span class="brand" title={brandTip}>{icons.brand}</span>
		<strong class="app-name">{t('app.name')}</strong>
		<nav aria-label={t('nav.main_label')}>
			<a href={paths.home} class="tab" class:active={section === 'home'} aria-current={section === 'home' ? 'page' : undefined}>{t('nav.home')}</a>
			<a href={invoicesHref} class="tab" class:active={section === 'invoices' && pathname !== paths.editor} aria-current={section === 'invoices' && pathname !== paths.editor ? 'page' : undefined}>{t('nav.invoices')}</a>
			{#if draft}
				<a href={draft.href} class="tab" class:active={pathname === paths.editor} aria-current={pathname === paths.editor ? 'page' : undefined}>{draft.label}</a>
			{/if}
			<a href={paths.banks} class="tab" class:active={section === 'banks'} aria-current={section === 'banks' ? 'page' : undefined}>{t('nav.banks')}</a>
			<a href={paths.exports} class="tab" class:active={isLinkActive(pathname, paths.exports)} aria-current={isLinkActive(pathname, paths.exports) ? 'page' : undefined}>{t('nav.exports')}</a>
			<NavGroup label={t('nav.catalogs')} items={catalogItems} active={groupActive(catalogItems)} />
			<NavGroup label={t('nav.administration')} items={adminItems} active={groupActive(adminItems)} />
			<a href={paths.settings} class="tab" class:active={isLinkActive(pathname, paths.settings)} aria-current={isLinkActive(pathname, paths.settings) ? 'page' : undefined}>{t('nav.settings')}</a>
		</nav>
		<div class="spacer"></div>
		{#if store.canWrite}
			<button type="button" class="btn btn-primary" title={t('action.create_invoice_tip')} onclick={() => store.newInvoice()}>+ {t('action.create_invoice')}</button>
		{:else if store.account}
			<span class="badge warning" title={t('account.read_only_by', { name: store.account.owner.displayName })}>{icons.readOnly}</span>
		{/if}
		{@render themeToggle()}
		{#if store.account && store.user}
			<div class="account-menu" bind:this={accountRoot}>
				<button type="button" class="btn account-trigger" aria-haspopup="true" aria-expanded={accountOpen} title={t('nav.account_menu')} onclick={() => (accountOpen = !accountOpen)}>
					{icons.user} <span class="trigger-name">{store.user.displayName}</span> ▾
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
		<span class="current-account" class:read-only={!store.canWrite}>
			{#if !store.canWrite}{icons.readOnly}{/if}
			{activeAccountLabel || t('app.name')}
		</span>
	</div>
</header>

<main class:wide={pathname === paths.editor}>
	{@render children()}
</main>

<div class="bottom-nav-host">
	<BottomNav {section} {invoicesHref} canWrite={store.canWrite} {moreOpen} onnew={create} onmore={() => (moreOpen = !moreOpen)} />
</div>

{#if moreOpen}
	<MoreSheet {groups} {pathname} {draft} onclose={() => (moreOpen = false)}>
		{#snippet account()}
			{@render accountControls(true)}
		{/snippet}
	</MoreSheet>
{/if}

<style>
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

	.app-name {
		font-size: var(--font-lg);
		margin-right: var(--space-sm);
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

	main.wide {
		max-width: none;
	}

	/* Tight desktop widths: the header stays on one row. */
	@media (min-width: 900px) and (max-width: 1209px) {
		.app-name,
		.trigger-name {
			display: none;
		}

		.nav-inner {
			padding: 0 12px;
		}

		.tab {
			padding: 8px 9px;
		}
	}

	/* The draft tab adds a ninth item: compact the header a little longer so it stays on one row. */
	@media (min-width: 1210px) and (max-width: 1399px) {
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

		.nav-inner {
			padding: 0 12px;
		}

		.current-account {
			min-width: 0;
			overflow: hidden;
			text-overflow: ellipsis;
			white-space: nowrap;
			font-weight: 600;
		}

		.current-account.read-only {
			color: var(--warning);
		}

		main {
			padding-bottom: calc(var(--bottom-nav-height) + env(safe-area-inset-bottom) + 16px);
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
