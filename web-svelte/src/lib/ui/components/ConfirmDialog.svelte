<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';

	const store = app();

	function onkeydown(event: KeyboardEvent) {
		if (store.confirmRequest && event.key === 'Escape') void store.resolveConfirm(false);
	}
</script>

<svelte:window {onkeydown} />

{#if store.confirmRequest}
	{@const request = store.confirmRequest}
	<div class="backdrop" role="presentation" onclick={(event) => event.target === event.currentTarget && store.resolveConfirm(false)}>
		<div class="dialog" role="alertdialog" aria-modal="true" aria-labelledby="confirm-title" aria-describedby="confirm-message">
			<div class="row">
				<span class="icon">{icons.error}</span>
				<h2 id="confirm-title">{request.title}</h2>
			</div>
			<p id="confirm-message" class="muted">{request.message}</p>
			<div class="actions">
				<button type="button" class="btn" onclick={() => store.resolveConfirm(false)}>{t('action.cancel')}</button>
				<!-- svelte-ignore a11y_autofocus -->
				<button type="button" class="btn btn-danger" autofocus onclick={() => store.resolveConfirm(true)}>{request.confirmLabel}</button>
			</div>
		</div>
	</div>
{/if}

<style>
	.backdrop {
		position: fixed;
		inset: 0;
		z-index: 60;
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
