<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';
	import { app, pendingKey } from '../app.svelte';
	import { icons } from '../icons';
	import PasswordChangeForm from './PasswordChangeForm.svelte';

	const store = app();
</script>

<!-- Blocking: nothing else of the app is reachable until the password was changed. -->
<div class="forced" data-testid="forced-password">
	<div class="card">
		<div class="row">
			<span class="brand">{icons.brand}</span>
			<h1>{t('password.forced_title')}</h1>
		</div>
		<p class="muted">{t('password.forced_intro')}</p>
		<PasswordChangeForm id="forced-password-form" />
		<button type="button" class="btn-link is-underlined out" disabled={store.isPending(pendingKey.signOut())} aria-busy={store.isPending(pendingKey.signOut())} onclick={() => store.logout()}>{t('action.logout')}</button>
	</div>
</div>

<style>
	.forced {
		display: flex;
		justify-content: center;
		padding: 48px 16px;
	}

	.card {
		width: 100%;
		max-width: 460px;
		display: flex;
		flex-direction: column;
		gap: var(--space-md);
	}

	h1 {
		font-size: 22px;
	}

	p {
		margin: 0;
	}

	.out {
		align-self: flex-start;
	}

	.brand {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 34px;
		height: 34px;
		border-radius: var(--radius-md);
		background: var(--accent);
		color: var(--on-accent);
		font-weight: 800;
	}
</style>
