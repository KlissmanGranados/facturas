<script lang="ts">
	import Icon from './Icon.svelte';
	import type { IconName } from './icon-paths';
	import type { Snippet } from 'svelte';
	interface Props {
		icon: IconName;
		title: string;
		message?: string;
		/** Optional call to action shown under the text. */
		action?: Snippet;
	}

	let { icon, title, message = '', action }: Props = $props();
</script>

<div class="empty-state">
	<span class="icon" aria-hidden="true"><Icon name={icon} /></span>
	<span class="title">{title}</span>
	{#if message}<span>{message}</span>{/if}
	{#if action}<div class="action">{@render action()}</div>{/if}
</div>

<style>
	.action {
		margin-top: var(--space-sm);
	}
</style>
