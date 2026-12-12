<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { onMount, type Snippet } from 'svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { isLinkActive, type NavGroupDef } from '../nav';
	import { overlays } from '../overlay-browser.svelte';
	import type { OverlayEntry } from '../overlay';
	import { FOCUSABLE_SELECTOR, nextFocusIndex } from './focus';

	interface Props {
		groups: NavGroupDef[];
		pathname: string;
		/** The link to the draft in progress, when there is one. */
		draft?: { href: string; label: string } | null;
		/** The Settings draft has unsaved changes: its entry says so. */
		settingsUnsaved?: boolean;
		onclose: () => void;
		account: Snippet;
	}

	/**
	 * The mobile bottom sheet behind "More": grouped links plus the account controls. Behaves like
	 * `BottomSheet`: Escape closes it (and only it), focus stays inside while it is open and goes back to
	 * the button that opened it.
	 */
	let { groups, pathname, draft = null, settingsUnsaved = false, onclose, account }: Props = $props();

	let sheet: HTMLDivElement | undefined = $state();
	/** Registered with the overlay stack: it owns the order, the Back button and the scroll lock. */
	let entry: OverlayEntry | undefined;

	function focusables(): HTMLElement[] {
		if (!sheet) return [];
		return [...sheet.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)].filter((el) => el.offsetParent !== null || el === document.activeElement);
	}

	onMount(() => {
		entry = overlays.open({ layer: 60, canDismiss: () => true, dismiss: () => onclose() });
		const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
		(focusables().find((el) => !el.closest('header')) ?? sheet)?.focus();
		return () => {
			entry?.release();
			// Do not steal focus from a dialog the chosen action just opened.
			const active = document.activeElement;
			const free = !active || active === document.body || !active.isConnected || sheet?.contains(active);
			if (previous?.isConnected && (free || !document.body.contains(active))) previous.focus();
		};
	});

	function onkeydown(event: KeyboardEvent) {
		if (!entry?.isTop()) return;
		if (event.key === 'Escape') {
			// Nothing else reacts to this Escape (the shell closes its account menu on it).
			event.stopPropagation();
			onclose();
			return;
		}
		if (event.key !== 'Tab' || !sheet) return;
		const items = focusables();
		if (items.length === 0) {
			event.preventDefault();
			sheet.focus();
			return;
		}
		const current = items.indexOf(document.activeElement as HTMLElement);
		const leaving = current < 0 || (event.shiftKey ? current === 0 : current === items.length - 1);
		if (leaving) {
			event.preventDefault();
			items[nextFocusIndex(items.length, current, event.shiftKey)].focus();
		}
	}
</script>

<svelte:window onkeydowncapture={onkeydown} />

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
						<a href={link.href} class:active={isLinkActive(pathname, link.href)} aria-current={isLinkActive(pathname, link.href) ? 'page' : undefined} onclick={onclose}
							>{t(link.labelKey)}{#if settingsUnsaved && link.labelKey === 'nav.settings'}<span class="unsaved-dot" data-testid="settings-unsaved-mark" role="img" title={t('settings.unsaved')} aria-label={t('settings.unsaved')}></span>{/if}</a
						>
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
		/* Scrolling past its end must not move the page behind. */
		overscroll-behavior: contain;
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
		color: var(--text-muted);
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
