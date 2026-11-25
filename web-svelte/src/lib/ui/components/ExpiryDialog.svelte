<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';
	import { countdownText } from '#lib/application/expiry';
	import { app } from '../app.svelte';
	import { icons } from '../icons';

	const store = app();
</script>

{#if store.expiryRemainingMs !== null && !store.confirmRequest}
	<div class="backdrop" role="presentation">
		<div class="dialog" role="alertdialog" aria-modal="true" aria-labelledby="expiry-title" aria-describedby="expiry-message">
			<div class="row">
				<span class="icon">{icons.error}</span>
				<h2 id="expiry-title">{t('session.expiring_title')}</h2>
			</div>
			<p id="expiry-message" class="muted">{t('session.expiring_message', { time: countdownText(store.expiryRemainingMs) })}</p>
			<div class="actions">
				<button type="button" class="btn" onclick={() => store.logout()}>{t('action.logout')}</button>
				<!-- svelte-ignore a11y_autofocus -->
				<button type="button" class="btn btn-primary" autofocus disabled={store.expiryBusy} onclick={() => store.keepSession()}>{t('session.keep')}</button>
			</div>
		</div>
	</div>
{/if}

<style>
	.backdrop {
		position: fixed;
		inset: 0;
		z-index: 70;
		background: rgb(0 0 0 / 45%);
		display: flex;
		align-items: center;
		justify-content: center;
		padding: 16px;
	}

	.dialog {
		width: 100%;
		max-width: 420px;
		background: var(--surface);
		border: 1px solid var(--border);
		border-radius: var(--radius-lg);
		box-shadow: var(--shadow-lg);
		padding: 20px;
	}

	.icon {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 34px;
		height: 34px;
		border-radius: var(--radius-md);
		background: var(--danger-soft);
		color: var(--danger);
		font-size: 18px;
	}

	h2 {
		font-size: 18px;
	}

	.actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-sm);
		margin-top: var(--space-md);
	}
</style>
