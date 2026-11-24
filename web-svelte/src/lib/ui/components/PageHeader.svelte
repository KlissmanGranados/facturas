<script lang="ts">
	import type { Snippet } from 'svelte';

	interface Props {
		title: string;
		subtitle?: string;
		/** Rendered next to the title (e.g. a status badge). */
		badge?: Snippet;
		actions?: Snippet;
	}

	let { title, subtitle = '', badge, actions }: Props = $props();
</script>

<header class="page-header">
	<div>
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
</style>
