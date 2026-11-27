<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { t } from '#lib/i18n/index.svelte';

	interface Props {
		busy: boolean;
		onsave: () => void;
		onundo: () => void;
		/** Rendered height in px, so the page can reserve the same space. */
		height?: number;
	}

	/** Sticky bar for forms with a manual save; the parent renders it only while there are unsaved changes. */
	let { busy, onsave, onundo, height = $bindable(0) }: Props = $props();
</script>

<div class="save-bar" bind:offsetHeight={height} data-testid="save-bar" role="region" aria-label={t('settings.unsaved')}>
	<span class="text">{t('settings.unsaved')}</span>
	<button type="button" class="btn" disabled={busy} onclick={onundo}>{t('settings.undo')}</button>
	<button type="button" class="btn btn-primary" disabled={busy} onclick={onsave}><Icon name="save" /> {t('settings.save')}</button>
</div>

<style>
	.save-bar {
		position: fixed;
		z-index: 35;
		right: 24px;
		bottom: 24px;
		display: flex;
		align-items: center;
		gap: var(--space-sm);
		padding: 10px 14px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius-lg);
		box-shadow: var(--shadow-lg);
	}

	.text {
		font-size: 13px;
		color: var(--text-muted);
		margin-right: var(--space-sm);
	}

	@media (max-width: 899px) {
		.save-bar {
			left: 0;
			right: 0;
			bottom: calc(var(--bottom-nav-height) + env(safe-area-inset-bottom));
			border-radius: 0;
			border-width: 1px 0 0;
			padding: 8px var(--space-md);
		}

		.text {
			flex: 1;
			margin: 0;
			font-size: 12.5px;
		}
	}
</style>
