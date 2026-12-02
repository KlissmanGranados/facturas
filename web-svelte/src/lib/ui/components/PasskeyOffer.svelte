<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';
	import { app } from '../app.svelte';

	const store = app();
</script>

{#if store.passkeyOffer}
	<aside class="offer" role="status" aria-labelledby="passkey-offer-title" data-testid="passkey-offer">
		<div class="text">
			<strong id="passkey-offer-title">{t('passkeys.offer_title')}</strong>
			<span class="muted">{t('passkeys.offer_text')}</span>
		</div>
		<div class="actions">
			<button type="button" class="btn" data-testid="passkey-offer-later" onclick={() => store.dismissPasskeyOffer()}>{t('passkeys.offer_later')}</button>
			<button type="button" class="btn btn-primary" data-testid="passkey-offer-enable" onclick={() => store.acceptPasskeyOffer()}>{t('passkeys.offer_enable')}</button>
		</div>
	</aside>
{/if}

<style>
	.offer {
		position: fixed;
		right: var(--space-md);
		bottom: var(--space-md);
		z-index: 40;
		display: flex;
		flex-direction: column;
		gap: var(--space-sm);
		width: min(380px, calc(100vw - 2 * var(--space-md)));
		padding: var(--space-md);
		background: var(--surface, var(--bg));
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		box-shadow: 0 8px 24px rgb(0 0 0 / 0.25);
	}

	.text {
		display: flex;
		flex-direction: column;
		gap: 2px;
	}

	.actions {
		display: flex;
		gap: var(--space-sm);
		justify-content: flex-end;
	}

	.actions .btn {
		min-height: 44px;
	}

	@media (max-width: 899px) {
		.offer {
			bottom: calc(var(--bottom-nav-height) + env(safe-area-inset-bottom, 0px) + var(--space-sm));
		}
	}
</style>
