<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';
	import Skeleton from './Skeleton.svelte';
</script>

<!-- Neutral app frame shown while a stored session resumes: no navigation the user may not be allowed to see. -->
<header class="frame" data-testid="shell-skeleton">
	<span class="brand"></span>
	<span class="name"></span>
</header>
<main class="body" aria-busy="true">
	<Skeleton width="40%" height="1.6em" label={t('state.loading')} />
	{#each [0, 1, 2] as card (card)}
		<div class="card">
			<Skeleton rows={3} height="1em" label={t('state.loading')} />
		</div>
	{/each}
</main>
<div class="bottom"></div>

<style>
	.frame {
		display: flex;
		align-items: center;
		gap: var(--space-sm);
		height: var(--nav-height);
		padding: 0 20px;
		background: var(--nav);
		border-bottom: 1px solid var(--border);
	}

	.brand {
		width: 30px;
		height: 30px;
		border-radius: var(--radius-md);
		background: var(--surface-alt);
	}

	.name {
		width: 110px;
		height: 1em;
		border-radius: var(--radius-sm);
		background: var(--surface-alt);
	}

	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-md, 16px);
		max-width: var(--content-max-width);
		margin: 0 auto;
		padding: 24px 20px 48px;
	}

	.bottom {
		display: none;
	}

	@media (max-width: 899px) {
		.frame {
			padding: 0 12px;
		}

		.bottom {
			display: block;
			position: fixed;
			inset: auto 0 0;
			height: calc(var(--bottom-nav-height) + env(safe-area-inset-bottom));
			background: var(--nav);
			border-top: 1px solid var(--border);
		}

		.body {
			padding-bottom: calc(var(--bottom-nav-height) + env(safe-area-inset-bottom) + 16px);
		}
	}
</style>
