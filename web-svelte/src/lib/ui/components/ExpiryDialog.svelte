<script lang="ts">
	import Icon from '#lib/ui/components/Icon.svelte';
	import { t } from '#lib/i18n/index.svelte';
	import { countdownText } from '#lib/application/expiry';
	import { app, pendingKey } from '../app.svelte';
	import Modal from './Modal.svelte';

	const store = app();
</script>

{#if store.expiryRemainingMs !== null && !store.confirmRequest}
	<Modal title={t('session.expiring_title')} width={420} role="alertdialog" describedby="expiry-message" zIndex={70} dismissable={false} onclose={() => {}}>
		{#snippet icon()}<span class="icon"><Icon name="error" /></span>{/snippet}
		<p id="expiry-message" class="muted">{t('session.expiring_message', { time: countdownText(store.expiryRemainingMs) })}</p>
		{#snippet footer()}
			<button type="button" class="btn" disabled={store.isPending(pendingKey.signOut())} aria-busy={store.isPending(pendingKey.signOut())} onclick={() => store.logout()}>{t('action.logout')}</button>
			<button type="button" class="btn btn-primary" data-autofocus disabled={store.expiryBusy} onclick={() => store.keepSession()}>{t('session.keep')}</button>
		{/snippet}
	</Modal>
{/if}

<style>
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
