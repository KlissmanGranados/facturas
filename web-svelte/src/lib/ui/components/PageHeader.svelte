<script lang="ts">
	import type { Snippet } from 'svelte';

	interface Props {
		title: string;
		subtitle?: string;
		/** Rendered next to the title (e.g. a status badge). */
		badge?: Snippet;
		actions?: Snippet;
		/** Keeps the header (and its actions) under the top bar while the page scrolls on desktop. */
		sticky?: boolean;
	}

	let { title, subtitle = '', badge, actions, sticky = false }: Props = $props();
</script>

<header class="page-header" class:sticky>
	<div class="titles">
		<div class="row">
			<h1>{title}</h1>
			{@render badge?.()}
		</div>
		{#if subtitle}<p class="subtitle">{subtitle}</p>{/if}
	</div>
	{#if actions}<div class="actions">{@render actions()}</div>{/if}
</header>

<style>
	p {
		margin: 0;
	}

	@media (min-width: 900px) {
		.sticky {
			position: sticky;
			top: var(--nav-height);
			z-index: 15;
			background: var(--bg);
			padding-block: var(--space-sm);
			border-bottom: 1px solid var(--border);
		}
	}

	/* Phones: the title and its actions share a row and the description steps aside, so content starts higher. */
	@media (max-width: 639px) {
		.page-header {
			gap: var(--space-sm);
		}

		.titles {
			flex: 1 1 140px;
			min-width: 0;
		}

		.subtitle {
			display: none;
		}

		.page-header :global(h1) {
			font-size: 20px;
		}
	}
</style>
