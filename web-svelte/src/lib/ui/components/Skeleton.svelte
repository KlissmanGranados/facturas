<script lang="ts">
	import { t } from '#lib/i18n/index.svelte';

	interface Props {
		/** Number of stacked placeholder bars. */
		rows?: number;
		/** CSS width of each bar. */
		width?: string;
		/** CSS height of each bar. */
		height?: string;
		/** Announces the loading state to assistive tech; the default is the generic "Loading". */
		label?: string;
	}

	let { rows = 1, width = '100%', height = '1em', label }: Props = $props();
</script>

<div class="skeleton" role="status" aria-busy="true" aria-label={label ?? t('state.loading')} data-testid="skeleton">
	{#each Array.from({ length: rows }, (_, index) => index) as index (index)}
		<span class="bar" style:width style:height></span>
	{/each}
</div>

<style>
	.skeleton {
		display: flex;
		flex-direction: column;
		gap: var(--space-sm);
		max-width: 100%;
	}

	.bar {
		display: block;
		max-width: 100%;
		border-radius: var(--radius-sm);
		background: linear-gradient(90deg, var(--surface-alt) 25%, var(--border) 50%, var(--surface-alt) 75%);
		background-size: 200% 100%;
		animation: shimmer 1.4s ease-in-out infinite;
	}

	@keyframes shimmer {
		from {
			background-position: 200% 0;
		}
		to {
			background-position: -200% 0;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.bar {
			animation: none;
			background: var(--border);
		}
	}
</style>
