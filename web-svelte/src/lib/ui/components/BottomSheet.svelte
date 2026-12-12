<script lang="ts">
	import { onMount, type Snippet } from 'svelte';
	import { t } from '#lib/i18n/index.svelte';
	import Icon from './Icon.svelte';
	import { overlays } from '../overlay-browser.svelte';
	import type { OverlayEntry } from '../overlay';
	import { FOCUSABLE_SELECTOR, nextFocusIndex } from './focus';

	interface Props {
		/** Visible heading and accessible name of the dialog. */
		title: string;
		onclose: () => void;
		children: Snippet;
		/** Actions kept visible below the scrolling body (for example "Apply"). */
		footer?: Snippet;
		/** Show a close button in the header. */
		closeButton?: boolean;
	}

	/**
	 * A modal sheet pinned to the bottom of the screen, meant for phones. Escape
	 * and a backdrop click close it, focus stays inside while it is open and goes
	 * back to the element that opened it. Render it only while it is open.
	 */
	let { title, onclose, children, footer, closeButton = false }: Props = $props();

	const titleId = `sheet-title-${Math.random().toString(36).slice(2, 9)}`;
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
		const preferred = sheet?.querySelector<HTMLElement>('[data-autofocus]');
		(preferred ?? focusables().find((el) => !el.closest('header')) ?? sheet)?.focus();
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

<svelte:window {onkeydown} />

<div class="backdrop" role="presentation" onclick={(event) => event.target === event.currentTarget && onclose()}>
	<div class="sheet" role="dialog" aria-modal="true" aria-labelledby={titleId} tabindex="-1" bind:this={sheet}>
		<div class="grabber" aria-hidden="true"></div>
		<header>
			<h2 id={titleId}>{title}</h2>
			{#if closeButton}
				<button type="button" class="btn btn-icon" title={t('action.close')} aria-label={t('action.close')} onclick={onclose}><Icon name="close" /></button>
			{/if}
		</header>
		<div class="body">
			{@render children()}
		</div>
		{#if footer}
			<footer>{@render footer()}</footer>
		{/if}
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
		animation: sheet-up 0.2s ease-out;
	}

	.grabber {
		align-self: center;
		width: 36px;
		height: 4px;
		margin-top: 8px;
		border-radius: 2px;
		background: var(--border);
	}

	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-sm);
		padding: 8px 16px;
	}

	h2 {
		font-size: var(--font-lg);
		overflow-wrap: anywhere;
	}

	.body {
		overflow-y: auto;
		/* Scrolling past its end must not move the page behind. */
		overscroll-behavior: contain;
		padding: 0 12px 12px;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}

	footer {
		padding: 12px 16px;
		border-top: 1px solid var(--border);
		display: flex;
		gap: var(--space-sm);
	}

	footer :global(> *) {
		flex: 1;
	}

	@keyframes sheet-up {
		from {
			transform: translateY(100%);
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.sheet {
			animation: none;
		}
	}
</style>
