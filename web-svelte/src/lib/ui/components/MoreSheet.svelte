<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import type { Snippet } from 'svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { isLinkActive, type NavGroupDef } from '../nav';

	interface Props {
		groups: NavGroupDef[];
		pathname: string;
		/** The link to the draft in progress, when there is one. */
		draft?: { href: string; label: string } | null;
		onclose: () => void;
		account: Snippet;
	}

	/** The mobile bottom sheet behind "More": grouped links plus the account controls. */
	let { groups, pathname, draft = null, onclose, account }: Props = $props();

	let sheet: HTMLDivElement | undefined = $state();

	$effect(() => {
		sheet?.focus();
	});

	function onkeydown(event: KeyboardEvent) {
		if (event.key === 'Escape') onclose();
	}
</script>

<svelte:window {onkeydown} />

<div class="backdrop" role="presentation" onclick={(event) => event.target === event.currentTarget && onclose()}>
	<div class="sheet" role="dialog" aria-modal="true" aria-label={t('nav.more_title')} tabindex="-1" bind:this={sheet}>
		<header>
			<h2>{t('nav.more_title')}</h2>
			<button type="button" class="btn btn-icon" title={t('action.close')} aria-label={t('action.close')} onclick={onclose}><Icon name="close" /></button>
		</header>
		<div class="body">
			{#if draft}
				<section>
					<h3>{t('nav.current_draft')}</h3>
					<a href={draft.href} class:active={isLinkActive(pathname, draft.href)} onclick={onclose}>{draft.label}</a>
				</section>
			{/if}
			{#each groups as group (group.id)}
				<section>
					{#if group.links.length > 1 || group.links[0].labelKey !== group.labelKey}
						<h3>{t(group.labelKey)}</h3>
					{/if}
					{#each group.links as link (link.href)}
						<a href={link.href} class:active={isLinkActive(pathname, link.href)} aria-current={isLinkActive(pathname, link.href) ? 'page' : undefined} onclick={onclose}>{t(link.labelKey)}</a>
					{/each}
				</section>
			{/each}
			<section class="account">
				{@render account()}
			</section>
		</div>
	</div>
</div>

<style>
	.backdrop {
		position: fixed;
		inset: 0;
		z-index: 60;
		display: flex;
		align-items: flex-end;
		background: rgb(0 0 0 / 50%);
	}

	.sheet {
		width: 100%;
		max-height: 85vh;
		max-height: 85dvh;
		display: flex;
		flex-direction: column;
		background: var(--surface);
		border-radius: var(--radius-lg) var(--radius-lg) 0 0;
		box-shadow: var(--shadow-lg);
		padding-bottom: env(safe-area-inset-bottom);
		outline: none;
	}

	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 8px 8px 8px 16px;
		border-bottom: 1px solid var(--border);
	}

	h2 {
		font-size: var(--font-lg);
	}

	.body {
		overflow-y: auto;
		padding: 8px 12px 16px;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}

	section {
		display: flex;
		flex-direction: column;
	}

	h3 {
		font-size: var(--font-xs);
		text-transform: uppercase;
		color: var(--text-faint);
		padding: 8px 8px 2px;
	}

	a {
		display: flex;
		align-items: center;
		min-height: 44px;
		padding: 0 8px;
		border-radius: var(--radius-sm);
		color: var(--text);
		font-weight: 600;
		text-decoration: none;
	}

	a:hover {
		background: var(--surface-alt);
	}

	a.active {
		color: var(--accent-hover);
		background: var(--accent-soft);
	}

	.account {
		gap: var(--space-sm);
		padding: 12px 8px 0;
		border-top: 1px solid var(--border);
	}
</style>
