<script lang="ts">
	import type { Snippet } from 'svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { icons } from '../icons';

	interface Props {
		title: string;
		/** Dialog width in pixels. */
		width?: number;
		onclose: () => void;
		children: Snippet;
		footer?: Snippet;
		header?: Snippet;
	}

	let { title, width = 520, onclose, children, footer, header }: Props = $props();

	function onkeydown(event: KeyboardEvent) {
		if (event.key === 'Escape') onclose();
	}
</script>

<svelte:window {onkeydown} />

<div class="backdrop" role="presentation" onclick={(event) => event.target === event.currentTarget && onclose()}>
	<div class="dialog" role="dialog" aria-modal="true" aria-label={title} style:max-width="{width}px">
		<header>
			<h2>{title}</h2>
			{@render header?.()}
			<button type="button" class="btn btn-icon" title={t('action.close')} aria-label={t('action.close')} onclick={onclose}>{icons.close}</button>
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
		z-index: 50;
		background: rgb(0 0 0 / 45%);
		display: flex;
		align-items: flex-start;
		justify-content: center;
		padding: 40px 16px;
		overflow-y: auto;
	}

	.dialog {
		width: 100%;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius-lg);
		box-shadow: var(--shadow-lg);
		display: flex;
		flex-direction: column;
	}

	header {
		display: flex;
		align-items: center;
		gap: var(--space-sm);
		padding: 16px 20px 8px;
	}

	h2 {
		font-size: 18px;
		font-weight: 700;
		flex: 1;
	}

	.body {
		padding: 8px 20px 16px;
	}

	footer {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-sm);
		padding: 12px 20px 16px;
		border-top: 1px solid var(--border);
	}
</style>
