<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { paths } from '../paths';
	import { adminBottomLinks, isLinkActive, type BottomNavItem } from '../nav';

	interface Props {
		item: BottomNavItem;
		invoicesHref: string;
		canWrite: boolean;
		/** The Administration context: system shortcuts instead of the business ones. */
		admin?: boolean;
		pathname?: string;
		moreOpen: boolean;
		/** The «more» sheet holds an entry with unsaved changes (Settings): the button that opens it says so. */
		moreMarked?: boolean;
		onnew: () => void;
		onmore: () => void;
	}

	/** The mobile (<900px) bottom bar: Home, Invoices, + New, Banks, More. */
	let { item, invoicesHref, canWrite, admin = false, pathname = '', moreOpen, moreMarked = false, onnew, onmore }: Props = $props();
	const adminIcons = { 'nav.users': 'people', 'nav.backups': 'save', 'nav.system_mail': 'share' } as const;
</script>

<nav class="bottom-nav" aria-label={t('nav.main_label')}>
	{#if admin}
		{#each adminBottomLinks() as link (link.href)}
			{@const current = isLinkActive(pathname, link.href)}
			<a href={link.href} class:active={current && !moreOpen} aria-current={current ? 'page' : undefined}>
				<span class="glyph" aria-hidden="true"><Icon name={adminIcons[link.labelKey as keyof typeof adminIcons]} /></span>
				<span class="label">{t(link.labelKey)}</span>
			</a>
		{/each}
	{:else}
	<a href={paths.home} class:active={item === 'home' && !moreOpen} aria-current={item === 'home' ? 'page' : undefined}>
		<span class="glyph" aria-hidden="true"><Icon name="home" /></span>
		<span class="label">{t('nav.home')}</span>
	</a>
	<a href={invoicesHref} class:active={item === 'invoices' && !moreOpen} aria-current={item === 'invoices' ? 'page' : undefined}>
		<span class="glyph" aria-hidden="true"><Icon name="invoices" /></span>
		<span class="label">{t('nav.invoices')}</span>
	</a>
	{#if canWrite}
		<button type="button" class="create" class:active={item === 'new' && !moreOpen} aria-current={item === 'new' ? 'page' : undefined} title={t('action.create_invoice_tip')} onclick={onnew}>
			<span class="glyph" aria-hidden="true"><Icon name="add" /></span>
			<span class="label">{t('nav.new')}</span>
		</button>
	{/if}
	<a href={paths.banks} class:active={item === 'banks' && !moreOpen} aria-current={item === 'banks' ? 'page' : undefined}>
		<span class="glyph" aria-hidden="true"><Icon name="bank" /></span>
		<span class="label">{t('nav.banks')}</span>
	</a>
	{/if}
	<button type="button" class:active={item === 'more' || moreOpen} aria-haspopup="dialog" aria-expanded={moreOpen} onclick={onmore}>
		<span class="glyph" aria-hidden="true"><Icon name="menu" /></span>
		<span class="label">{t('nav.more')}</span>
		{#if moreMarked}<span class="unsaved-dot mark" data-testid="more-unsaved-mark" role="img" title={t('settings.unsaved')} aria-label={t('settings.unsaved')}></span>{/if}
	</button>
</nav>

<style>
	.bottom-nav {
		position: fixed;
		left: 0;
		right: 0;
		bottom: 0;
		z-index: 40;
		display: flex;
		background: var(--nav);
		border-top: 1px solid var(--border);
		padding-bottom: env(safe-area-inset-bottom);
		padding-left: env(safe-area-inset-left);
		padding-right: env(safe-area-inset-right);
	}

	a,
	button {
		position: relative;
		flex: 1;
		min-width: 0;
		min-height: 56px;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 2px;
		padding: 4px 2px;
		border: 0;
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: 12px;
		font-weight: 600;
		text-decoration: none;
		cursor: pointer;
	}

	.glyph {
		font-size: 20px;
		line-height: 1;
	}

	/* The mark sits over the corner of the button, so its height does not change. */
	button .mark {
		position: absolute;
		top: 8px;
		left: calc(50% + 10px);
		margin: 0;
	}

	.label {
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.active {
		color: var(--accent-hover);
	}

	.active .glyph {
		background: var(--accent-soft);
		border-radius: 999px;
		padding: 2px 14px;
	}

	.create .glyph {
		background: var(--accent);
		color: var(--on-accent);
		border-radius: 999px;
		padding: 4px 14px;
		font-size: 16px;
	}

	.create {
		color: var(--text);
	}

	a:focus-visible,
	button:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: -3px;
	}
</style>
