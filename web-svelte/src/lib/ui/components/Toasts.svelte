<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { overlayState } from '../overlay-browser.svelte';

	const store = app();
</script>

<div class="toasts" class:over-overlay={overlayState.open} aria-live="polite">
	{#each store.toasts as toast (toast.id)}
		<div class="toast" class:error={toast.error} role={toast.error ? 'alert' : 'status'}>
			<span class="icon"><Icon name={toast.error ? 'error' : 'ok'} /></span>
			<span class="text">
				{toast.text}
				{#if toast.link}
					<a href={toast.link.href} onclick={() => store.dismissToast(toast.id)}>{toast.link.label}</a>
				{/if}
			</span>
			<button type="button" class="btn btn-icon" title={t('toast.close_tip')} aria-label={t('toast.close_tip')} onclick={() => store.dismissToast(toast.id)}><Icon name="close" /></button>
		</div>
	{/each}
</div>

<style>
	.toasts {
		position: fixed;
		right: 20px;
		bottom: 20px;
		z-index: 70;
		display: flex;
		flex-direction: column;
		gap: var(--space-sm);
		max-width: min(420px, calc(100vw - 40px));
	}

	/* Phones and tablets: above the bottom nav (Shell sets --toast-bottom-nav), or above the editor's action bar (EditorView sets --toast-bottom). */
	@media (max-width: 899px) {
		.toasts {
			right: var(--space-md);
			left: var(--space-md);
			bottom: var(--toast-bottom, var(--toast-bottom-nav, calc(var(--bottom-nav-height) + env(safe-area-inset-bottom, 0px) + var(--space-sm))));
			max-width: none;
		}
	}

	/*
	 * While an overlay is open the bottom belongs to its action buttons (a phone dialog pins its footer there, a
	 * sheet its last rows), so toasts move to the top edge on every viewport and never cover them.
	 */
	.toasts.over-overlay {
		top: calc(var(--space-sm) + env(safe-area-inset-top, 0px));
		bottom: auto;
	}

	.toast {
		display: flex;
		align-items: flex-start;
		gap: var(--space-sm);
		padding: 10px 8px 10px 14px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-left: 4px solid var(--success);
		border-radius: var(--radius-md);
		box-shadow: 0 4px 16px rgb(0 0 0 / 24%);
	}

	.toast.error {
		border-left-color: var(--danger);
	}

	.icon {
		font-size: 16px;
		color: var(--success);
		line-height: 1.4;
	}

	.toast.error .icon {
		color: var(--danger);
	}

	.text {
		flex: 1;
		overflow-wrap: anywhere;
		padding-top: 2px;
	}

	.text a {
		margin-left: 6px;
		font-weight: 600;
	}
</style>
