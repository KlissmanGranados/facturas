<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { onMount, type Snippet } from 'svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { overlays } from '../overlay-browser.svelte';
	import type { OverlayEntry } from '../overlay';
	import { FOCUSABLE_SELECTOR, nextFocusIndex } from './focus';

	interface Props {
		title: string;
		/** Dialog width in pixels, or any CSS length (full screen below 640px). */
		width?: number | string;
		onclose: () => void;
		children: Snippet;
		/** Actions kept visible below the scrolling body. */
		footer?: Snippet;
		header?: Snippet;
		/** Leading visual of the title row. */
		icon?: Snippet;
		/** `alertdialog` for confirmations that need an answer. */
		role?: 'dialog' | 'alertdialog';
		/** When false Escape and a backdrop click do not close it. */
		dismissable?: boolean;
		/** Close button in the header; defaults to `dismissable`. */
		closeButton?: boolean;
		/** Id of the element describing the dialog. */
		describedby?: string;
		zIndex?: number;
	}

	let { title, width = 520, onclose, children, footer, header, icon, role = 'dialog', dismissable = true, closeButton, describedby, zIndex = 50 }: Props = $props();

	/** Registered with the overlay stack: it owns the order, the Back button and the scroll lock. */
	let entry: OverlayEntry | undefined;
	let dialog: HTMLDivElement | undefined = $state();

	function focusables(): HTMLElement[] {
		if (!dialog) return [];
		return [...dialog.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)].filter((el) => el.offsetParent !== null || el === document.activeElement);
	}

	onMount(() => {
		entry = overlays.open({ layer: zIndex, canDismiss: () => dismissable, dismiss: () => onclose() });
		const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
		const preferred = dialog?.querySelector<HTMLElement>('[data-autofocus]');
		const target = preferred ?? focusables().find((el) => !el.closest('header')) ?? focusables()[0] ?? dialog;
		target?.focus();
		return () => {
			entry?.release();
			if (previous?.isConnected) previous.focus();
		};
	});

	function onkeydown(event: KeyboardEvent) {
		if (!entry?.isTop()) return;
		if (event.key === 'Escape') {
			if (dismissable) onclose();
			return;
		}
		if (event.key !== 'Tab' || !dialog) return;
		const items = focusables();
		if (items.length === 0) {
			event.preventDefault();
			dialog.focus();
			return;
		}
		const next = nextFocusIndex(items.length, items.indexOf(document.activeElement as HTMLElement), event.shiftKey);
		// Let the browser move focus unless it would leave the dialog.
		const current = items.indexOf(document.activeElement as HTMLElement);
		const leaving = current < 0 || (event.shiftKey ? current === 0 : current === items.length - 1);
		if (leaving) {
			event.preventDefault();
			items[next].focus();
		}
	}
</script>

<svelte:window {onkeydown} />

<div class="backdrop" role="presentation" style:z-index={zIndex} onclick={(event) => dismissable && event.target === event.currentTarget && onclose()}>
	<div class="dialog" bind:this={dialog} tabindex="-1" {role} aria-modal="true" aria-label={title} aria-describedby={describedby} style:--dialog-width={typeof width === 'number' ? `${width}px` : width}>
		<header>
			{@render icon?.()}
			<h2>{title}</h2>
			{@render header?.()}
			{#if closeButton ?? dismissable}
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
		background: rgb(0 0 0 / 45%);
		display: flex;
		align-items: flex-start;
		justify-content: center;
		padding: 40px 16px;
	}

	.dialog {
		width: 100%;
		max-width: var(--dialog-width);
		max-height: calc(100dvh - 80px);
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius-lg);
		box-shadow: var(--shadow-lg);
		display: flex;
		flex-direction: column;
		outline: none;
	}

	header {
		flex: none;
		display: flex;
		align-items: center;
		gap: var(--space-sm);
		padding: 16px 20px 8px;
	}

	h2 {
		font-size: 18px;
		font-weight: 700;
		flex: 1;
		min-width: 0;
	}

	.body {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		/* Scrolling past its end must not move the page behind. */
		overscroll-behavior: contain;
		padding: 8px 20px 16px;
	}

	footer {
		flex: none;
		display: flex;
		justify-content: flex-end;
		gap: var(--space-sm);
		padding: 12px 20px 16px;
		border-top: 1px solid var(--border);
	}

	@media (max-width: 639px) {
		.backdrop {
			padding: 0;
			align-items: stretch;
		}

		.dialog {
			max-width: none;
			max-height: none;
			height: 100dvh;
			border: 0;
			border-radius: 0;
		}

		footer {
			padding-bottom: calc(16px + env(safe-area-inset-bottom));
		}
	}
</style>
