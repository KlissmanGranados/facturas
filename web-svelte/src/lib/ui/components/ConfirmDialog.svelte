<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';
	import { icons } from '../icons';
	import Modal from './Modal.svelte';

	const store = app();
</script>

{#if store.confirmRequest}
	{@const request = store.confirmRequest}
	<Modal title={request.title} width={420} role="alertdialog" describedby="confirm-message" zIndex={60} closeButton={false} onclose={() => store.resolveConfirm(false)}>
		{#snippet icon()}<span class="icon">{icons.error}</span>{/snippet}
		<p id="confirm-message" class="muted message">{request.message}</p>
		{#snippet footer()}
			<button type="button" class="btn" onclick={() => store.resolveConfirm(false)}>{t('action.cancel')}</button>
			<button type="button" class="btn btn-danger" data-autofocus onclick={() => store.resolveConfirm(true)}>{request.confirmLabel}</button>
		{/snippet}
	</Modal>
{/if}

<style>
	.message {
		white-space: pre-line;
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
</style>
