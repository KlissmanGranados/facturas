<script lang="ts">
	import { page } from '$app/state';
	import type { Snippet } from 'svelte';
	import { accountId } from '#lib/domain';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import { editorPath, paths } from '../paths';
	import NavGroup, { type GroupItem } from './NavGroup.svelte';

	let { children }: { children: Snippet } = $props();
	const store = app();

	const editorLabel = $derived.by(() => {
		const editor = store.editor;
		const label = editor.isEditing ? t('editor.title_edit', { number: editor.invoice.invoiceNumber }) : t('nav.draft');
		return editor.isDirty ? `${label} ${icons.dirty}` : label;
	});

	const showEditorTab = $derived(
		store.canWrite && (page.url.pathname === paths.editor || store.editor.isDirty || store.editor.isEditing)
	);

	/** One top-bar item: a link, or a group menu (Cobrar / Pagar). */
	type Entry = { href: string; label: string } | { group: true; label: string; items: GroupItem[]; active: boolean };

	function group(label: string, list: string, create: string, direction: 'issued' | 'received', listLabel: string): Entry {
		const items: GroupItem[] = [{ label: listLabel, href: list }];
		if (store.canWrite) items.push({ label: create, onpick: () => store.newInvoice(direction) });
		const editing = page.url.pathname === paths.editor && store.editor.invoice.direction === direction;
		return { group: true, label, items, active: isActive(list) || editing };
	}

	const entries = $derived.by(() => {
		const list: Entry[] = [
			{ href: paths.home, label: t('nav.home') },
			group(t('nav.receivables'), paths.invoices, t('action.create_invoice'), 'issued', t('nav.invoices')),
			group(t('nav.payables'), paths.payables, t('nav.record_invoice'), 'received', t('nav.received_invoices')),
			{ href: paths.exports, label: t('nav.exports') },
			{ href: paths.clients, label: t('nav.clients') },
			{ href: paths.taxes, label: t('nav.taxes') },
			{ href: paths.withholdings, label: t('nav.withholdings') },
			{ href: paths.banks, label: t('nav.banks') },
			{ href: paths.sharing, label: t('nav.sharing') }
		];
		if (store.isAdmin) {
			list.push({ href: paths.users, label: t('nav.users') });
			list.push({ href: paths.backups, label: t('nav.backups') });
		}
		list.push({ href: paths.settings, label: t('nav.settings') });
		if (showEditorTab) list.splice(3, 0, { href: editorPath(store.editor.invoice.direction), label: editorLabel });
		return list;
	});

	const brandTip = $derived(
		store.settings.issuerName.trim() ? `${t('app.name')} · ${store.settings.issuerName}` : t('app.name')
	);

	const theme = $derived(store.ownSettings.theme);

	function accountLabel(id: number, displayName: string, username: string): string {
		return id === store.user?.id ? t('account.mine') : t('account.shared_item', { name: displayName, username });
	}

	function isActive(href: string): boolean {
		const path = href.split('?')[0];
		return path === paths.home ? page.url.pathname === path : page.url.pathname.startsWith(path);
	}
</script>

<header class="nav">
	<div class="nav-inner">
		<span class="brand" title={brandTip}>{icons.brand}</span>
		<strong class="app-name">{t('app.name')}</strong>
		<nav aria-label={t('app.name')}>
			{#each entries as entry (entry.label)}
				{#if 'group' in entry}
					<NavGroup label={entry.label} items={entry.items} active={entry.active} />
				{:else}
					<a href={entry.href} class="tab" class:active={isActive(entry.href)} aria-current={isActive(entry.href) ? 'page' : undefined}>{entry.label}</a>
				{/if}
			{/each}
		</nav>
		<div class="spacer"></div>
		{#if store.canWrite}
			<button type="button" class="btn btn-primary" title={t('action.create_invoice_tip')} onclick={() => store.newInvoice()}>{t('action.create_invoice')}</button>
		{/if}
		{#if theme === 'dark'}
			<button type="button" class="btn btn-icon" title={t('theme.use_light')} aria-label={t('theme.use_light')} onclick={() => store.setTheme('light')}>{icons.sun}</button>
		{:else}
			<button type="button" class="btn btn-icon" title={t('theme.use_dark')} aria-label={t('theme.use_dark')} onclick={() => store.setTheme('dark')}>{icons.moon}</button>
		{/if}
	</div>
</header>

{#if store.account && store.user}
	{@const active = store.account}
	<div class="account-bar" class:read-only={!store.canWrite}>
		<div class="nav-inner">
			<label class="muted" for="account-switcher">{t('account.label')}</label>
			<select
				id="account-switcher"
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
			<div class="spacer"></div>
			<span>{icons.user} {store.user.displayName}</span>
			<span class="badge accent">{t(store.isAdmin ? 'role.admin' : 'role.user')}</span>
			<button type="button" class="btn" onclick={() => store.logout()}>{icons.logout} {t('action.logout')}</button>
		</div>
	</div>
{/if}

<main class:wide={page.url.pathname === paths.editor}>
	{@render children()}
</main>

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
		min-height: var(--nav-height);
		padding: 0 20px;
		flex-wrap: wrap;
	}

	.brand {
		display: inline-flex;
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
		font-size: 16px;
		margin-right: var(--space-sm);
	}

	nav {
		display: flex;
		gap: 2px;
		flex-wrap: wrap;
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

	.account-bar {
		background: var(--surface-alt);
		border-bottom: 1px solid var(--border);
	}

	.account-bar.read-only {
		background: var(--warning-soft);
	}

	.account-bar .nav-inner {
		min-height: var(--account-bar-height);
		padding-top: 4px;
		padding-bottom: 4px;
	}

	.account-select {
		width: 260px;
		min-height: 30px;
		padding: 2px 8px;
	}

	main {
		max-width: var(--content-max-width);
		margin: 0 auto;
		padding: 24px 20px 48px;
	}

	main.wide {
		max-width: none;
	}
</style>
